//! Live web grounding for `@Web` / `@Perplexity` / `@Wiki` / `@Search` mentions.

use super::*;

/// (title, domain, url, snippet)
type Citation = (String, String, String, String);

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

/// Wikipedia OpenSearch: up to 3 articles with a non-empty title, snippet and URL.
fn wikipedia_citations(client: &reqwest::blocking::Client, query_term: &str) -> Vec<Citation> {
    let url = format!(
        "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=3&namespace=0&format=json",
        urlencoding::encode(query_term)
    );
    let Ok(resp) = client.get(&url).send() else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(json_val) = resp.json::<serde_json::Value>() else {
        return Vec::new();
    };
    let (Some(titles), Some(snippets), Some(urls)) = (
        json_val.get(1).and_then(|v| v.as_array()),
        json_val.get(2).and_then(|v| v.as_array()),
        json_val.get(3).and_then(|v| v.as_array()),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, t) in titles.iter().enumerate() {
        let title = t.as_str().unwrap_or("");
        let snippet = snippets.get(i).and_then(|s| s.as_str()).unwrap_or("");
        let url = urls.get(i).and_then(|u| u.as_str()).unwrap_or("");
        if !url.is_empty() && !title.is_empty() && !snippet.is_empty() {
            out.push((
                format!("{} (Wikipedia Encyclopedia)", title),
                "en.wikipedia.org".to_string(),
                url.to_string(),
                snippet.to_string(),
            ));
        }
    }
    out
}

/// DuckDuckGo wraps result links as `...uddg=<encoded target>&...`.
fn unwrap_ddg_href(raw_href: &str) -> String {
    match raw_href.find("uddg=") {
        Some(pos) => {
            let sub = &raw_href[pos + 5..];
            let end = sub.find('&').unwrap_or(sub.len());
            urlencoding::decode(&sub[..end])
                .unwrap_or_else(|_| raw_href.into())
                .to_string()
        }
        None => raw_href.to_string(),
    }
}

/// DuckDuckGo HTML search: up to 4 new results not already in `have`.
fn duckduckgo_citations(
    client: &reqwest::blocking::Client,
    query_term: &str,
    have: &[Citation],
) -> Vec<Citation> {
    let url = format!(
        "https://html.duckduckgo.com/html/?q={}",
        urlencoding::encode(query_term)
    );
    let Ok(resp) = client.get(&url).send() else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(html) = resp.text() else {
        return Vec::new();
    };
    let Ok(regex) = regex::Regex::new(
        r#"(?s)<a\s+class="result__url"[^>]*href="([^"]+)"[^>]*>(.*?)</a>.*?<a\s+class="result__snippet"[^>]*>(.*?)</a>"#,
    ) else {
        return Vec::new();
    };
    // Compile the HTML-tag stripper once, not per result row.
    let tag_re = regex::Regex::new(r"<[^>]*>").unwrap();
    let mut out: Vec<Citation> = Vec::new();
    for cap in regex.captures_iter(&html).take(4) {
        let group = |i: usize| cap.get(i).map(|m| m.as_str()).unwrap_or("");
        let clean_url = unwrap_ddg_href(group(1));
        let clean_title = tag_re.replace_all(group(2), "").trim().to_string();
        let clean_snippet = tag_re.replace_all(group(3), "").trim().to_string();
        let domain = clean_url
            .strip_prefix("https://")
            .or_else(|| clean_url.strip_prefix("http://"))
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("web")
            .to_string();
        let seen = have.iter().chain(out.iter()).any(|c| c.2 == clean_url);
        if !clean_url.is_empty() && (!clean_title.is_empty() || !clean_snippet.is_empty()) && !seen
        {
            out.push((clean_title, domain, clean_url, clean_snippet));
        }
    }
    out
}

fn grounding_block(query_term: &str, citations: &[Citation]) -> String {
    let mut block = format!(
        "\n\n[Perplexity Grounding Engine: Live Web & Encyclopedia Citations for \"{}\"]\n",
        query_term
    );
    for (idx, (title, domain, url, snippet)) in citations.iter().enumerate() {
        block.push_str(&format!(
            "[{}] **{}** ({})\nURL: {}\nSummary: {}\n\n",
            idx + 1,
            title,
            domain,
            url,
            snippet
        ));
    }
    block.push_str(
        "[Grounding Directive: Cite statements using [1], [2] referencing the verified sources above. Maintain absolute factual rigor.]\n"
    );
    block
}

impl HadesNativeState {
    /// Synchronously performs high-speed live web & encyclopedia research
    /// using Wikipedia OpenSearch API and DuckDuckGo Instant HTML search with a strict timeout.
    pub fn sync_perplexity_research(query: &str) -> Option<(String, String)> {
        let clean_query = query
            .replace("@Web", " ")
            .replace("@Perplexity", " ")
            .replace("@Wiki", " ")
            .replace("@Search", " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let query_term = clean_query.trim();
        if query_term.is_empty() {
            return None;
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(3500))
            .user_agent(BROWSER_UA)
            .danger_accept_invalid_certs(true)
            .build()
            .ok()?;

        let mut citations = wikipedia_citations(&client, query_term);
        let web = duckduckgo_citations(&client, query_term, &citations);
        citations.extend(web);
        if citations.is_empty() {
            return None;
        }
        let badge_name = if query_term.len() > 28 {
            format!("{}...", query_term.chars().take(28).collect::<String>())
        } else {
            query_term.to_string()
        };
        Some((badge_name, grounding_block(query_term, &citations)))
    }
}
