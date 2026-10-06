//! Web fetch, deep browsing, and Perplexity-style multi-source research & fact-confirmation tools.
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use super::registry::AiTools;
use super::websearch::{Crawl4AI, CrawlOptions};

impl AiTools {
    pub(crate) async fn web_fetch_tool(&self, args: Value) -> Result<Value> {
        let url = args.get("url").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing url"))?;
        
        let crawler = Crawl4AI::new()?;
        let options = CrawlOptions {
            extract_metadata: true,
            fit_markdown: false,
            ..Default::default()
        };

        match crawler.crawl(url, options).await {
            Ok(res) if res.success => {
                Ok(json!({
                    "status": "success",
                    "url": res.url,
                    "title": res.title,
                    "content_length": res.markdown.len(),
                    "content": res.markdown.chars().take(12000).collect::<String>(),
                    "metadata": res.metadata,
                }))
            }
            _ => {
                // Fallback to direct reqwest if crawler meets exotic headers
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(20))
                    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
                    .danger_accept_invalid_certs(true)
                    .build().map_err(|e| anyhow!("Client build: {e}"))?;
                let resp = client.get(url).send().await.map_err(|e| anyhow!("Fetch: {e}"))?;
                let status = resp.status().as_u16();
                let body = resp.text().await.map_err(|e| anyhow!("Read: {e}"))?;
                let clean = regex::Regex::new(r"<[^>]*>").unwrap().replace_all(&body, " ").to_string();
                let snippet: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
                Ok(json!({
                    "status": "success",
                    "http_status": status,
                    "content_length": snippet.len(),
                    "content": snippet.chars().take(10000).collect::<String>()
                }))
            }
        }
    }

    /// Core Perplexity Multi-Source Research Engine:
    /// 1. DuckDuckGo Instant HTML search with URL unmasking
    /// 2. Wikipedia Encyclopedia OpenSearch & REST summary API
    /// 3. Optional deep page crawling via Crawl4AI for primary sources
    /// 4. Structured citation synthesis ([1], [2], [3]) with domain badges
    pub(crate) async fn perplexity_research(&self, query: &str, max_results: usize, deep_read: bool) -> Result<Value> {
        let trimmed_query = query.trim();
        if trimmed_query.is_empty() {
            return Err(anyhow!("Research query cannot be empty"));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(12))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|e| anyhow!("HTTP client build failed: {e}"))?;

        let mut citations = Vec::new();

        // 1. Wikipedia Encyclopedia Grounding (Highest factual authority for declarative knowledge)
        let wiki_search_url = format!(
            "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=3&namespace=0&format=json",
            urlencoding::encode(trimmed_query)
        );

        if let Ok(resp) = client.get(&wiki_search_url).send().await {
            if resp.status().is_success() {
                if let Ok(json_val) = resp.json::<Value>().await {
                    if let (Some(titles), Some(snippets), Some(urls)) = (
                        json_val.get(1).and_then(|v| v.as_array()),
                        json_val.get(2).and_then(|v| v.as_array()),
                        json_val.get(3).and_then(|v| v.as_array()),
                    ) {
                        for (i, t) in titles.iter().enumerate() {
                            let title_str = t.as_str().unwrap_or("");
                            let snippet_str = snippets.get(i).and_then(|s| s.as_str()).unwrap_or("");
                            let url_str = urls.get(i).and_then(|u| u.as_str()).unwrap_or("");

                            if !url_str.is_empty() && !title_str.is_empty() {
                                // Try fetching rich lead extract from Wikipedia REST API if available
                                let mut detailed_extract = snippet_str.to_string();
                                let rest_url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{}", urlencoding::encode(title_str));
                                if let Ok(rest_resp) = client.get(&rest_url).send().await {
                                    if rest_resp.status().is_success() {
                                        if let Ok(rest_json) = rest_resp.json::<Value>().await {
                                            if let Some(ext) = rest_json.get("extract").and_then(|e| e.as_str()) {
                                                if !ext.is_empty() {
                                                    detailed_extract = ext.to_string();
                                                }
                                            }
                                        }
                                    }
                                }

                                let idx = citations.len() + 1;
                                citations.push(json!({
                                    "index": idx,
                                    "source": "Wikipedia Encyclopedia",
                                    "domain": "en.wikipedia.org",
                                    "title": format!("{} (Encyclopedia)", title_str),
                                    "url": url_str,
                                    "snippet": detailed_extract,
                                    "verified": true,
                                }));
                            }
                        }
                    }
                }
            }
        }

        // 2. DuckDuckGo HTML Instant Search (Zero external browser daemon required)
        let ddg_url = format!("https://html.duckduckgo.com/html/?q={}", urlencoding::encode(trimmed_query));
        if let Ok(resp) = client.get(&ddg_url).send().await {
            if resp.status().is_success() {
                if let Ok(html) = resp.text().await {
                    let re = regex::Regex::new(r#"(?s)<a\s+class="result__url"[^>]*href="([^"]+)"[^>]*>(.*?)</a>.*?<a\s+class="result__snippet"[^>]*>(.*?)</a>"#);
                    if let Ok(regex) = re {
                        // Compile the HTML-tag stripper once, not per result row.
                        let tag_re = regex::Regex::new(r"<[^>]*>").unwrap();
                        for cap in regex.captures_iter(&html).take(max_results) {
                            let raw_href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                            let title_raw = cap.get(2).map(|m| m.as_str()).unwrap_or("");
                            let snippet_raw = cap.get(3).map(|m| m.as_str()).unwrap_or("");

                            let clean_url = if raw_href.contains("uddg=") {
                                if let Some(pos) = raw_href.find("uddg=") {
                                    let sub = &raw_href[pos + 5..];
                                    let end = sub.find('&').unwrap_or(sub.len());
                                    urlencoding::decode(&sub[..end]).unwrap_or_else(|_| raw_href.into()).to_string()
                                } else {
                                    raw_href.to_string()
                                }
                            } else {
                                raw_href.to_string()
                            };

                            let clean_title = tag_re.replace_all(title_raw, "").trim().to_string();
                            let clean_snippet = tag_re.replace_all(snippet_raw, "").trim().to_string();

                            // Derive domain name
                            let domain = url::Url::parse(&clean_url)
                                .ok()
                                .and_then(|u| u.host_str().map(|h| h.to_string()))
                                .unwrap_or_else(|| "web".to_string());

                            // Avoid duplicate citations
                            let is_duplicate = citations.iter().any(|c| {
                                c.get("url").and_then(|u| u.as_str()) == Some(&clean_url)
                            });

                            if !clean_url.is_empty() && (!clean_title.is_empty() || !clean_snippet.is_empty()) && !is_duplicate {
                                let idx = citations.len() + 1;
                                citations.push(json!({
                                    "index": idx,
                                    "source": "Web",
                                    "domain": domain,
                                    "title": clean_title,
                                    "url": clean_url,
                                    "snippet": clean_snippet,
                                    "verified": false,
                                }));
                            }
                        }
                    }
                }
            }
        }

        // 3. Fallback to stealth browser automation if citations are empty and browser daemon is ready
        if citations.is_empty() && self.browser_state.ensure_started().await.is_ok() {
            {
                let search_url = format!("https://www.google.com/search?q={}", urlencoding::encode(trimmed_query));
                if self.browser_state.cmd("navigate", json!({ "url": search_url }), 30).await.is_ok() {
                    if let Ok(content) = self.browser_state.cmd("content", json!({}), 15).await {
                        let html = content.get("html").and_then(|v| v.as_str()).unwrap_or("");
                        if let Ok(re) = regex::Regex::new(r#"<a\s+[^>]*?href="(https?://[^"]*)"[^>]*>(.*?)</a>"#) {
                            // Compile the HTML-tag stripper once, not per match.
                            let tag_re = regex::Regex::new(r"<[^>]*>").unwrap();
                            for cap in re.captures_iter(html) {
                                if citations.len() >= max_results { break; }
                                let href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                                let text = cap.get(2).map(|m| tag_re.replace_all(m.as_str(), "").to_string()).unwrap_or_default();
                                if !href.is_empty() && !text.is_empty() && !href.contains("google.com") {
                                    let domain = url::Url::parse(href).ok().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_else(|| "web".to_string());
                                    let idx = citations.len() + 1;
                                    citations.push(json!({
                                        "index": idx,
                                        "source": "Browser",
                                        "domain": domain,
                                        "title": text.chars().take(200).collect::<String>(),
                                        "url": href,
                                        "snippet": "",
                                        "verified": false,
                                    }));
                                }
                            }
                        }
                    }
                }
            }
        }

        // 4. Deep Page Crawling (Extract deep full-page evidence for the top 1-2 web citations)
        if deep_read && !citations.is_empty() {
            if let Ok(crawler) = Crawl4AI::new() {
                for c in citations.iter_mut().take(2) {
                    if let Some(u) = c.get("url").and_then(|v| v.as_str()) {
                        if !u.contains("wikipedia.org") {
                            let opts = CrawlOptions {
                                fit_markdown: true,
                                fit_query: trimmed_query.to_string(),
                                extract_metadata: false,
                                ..Default::default()
                            };
                            if let Ok(res) = crawler.crawl(u, opts).await {
                                if res.success && !res.fit_markdown.is_empty() {
                                    let excerpt: String = res.fit_markdown.chars().take(1200).collect();
                                    if let Some(obj) = c.as_object_mut() {
                                        obj.insert("deep_content".to_string(), json!(excerpt));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 5. Construct Perplexity-Style Grounded Context Block
        let mut grounded_text = format!("### Verified Research Dossier for: \"{}\"\n\n", trimmed_query);
        for c in &citations {
            let idx = c.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
            let domain = c.get("domain").and_then(|v| v.as_str()).unwrap_or("web");
            let title = c.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let url = c.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let snippet = c.get("snippet").and_then(|v| v.as_str()).unwrap_or("");
            let deep_content = c.get("deep_content").and_then(|v| v.as_str());

            grounded_text.push_str(&format!("[{}] **{}** ({})\nURL: {}\nSummary: {}\n", idx, title, domain, url, snippet));
            if let Some(deep) = deep_content {
                grounded_text.push_str(&format!("Key Extract: {}\n", deep));
            }
            grounded_text.push('\n');
        }

        Ok(json!({
            "status": "success",
            "query": trimmed_query,
            "citations_count": citations.len(),
            "citations": citations,
            "grounded_context": grounded_text
        }))
    }

    /// Fast web search tool with Perplexity citations.
    pub(crate) async fn web_search_tool(&self, args: Value) -> Result<Value> {
        let query = args.get("query").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing query"))?;
        let max_results = args.get("max_results").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
        self.perplexity_research(query, max_results, false).await
    }

    /// Full Perplexity Q&A tool with deep crawl and citation synthesis.
    pub(crate) async fn perplexity_ask_tool(&self, args: Value) -> Result<Value> {
        let query = args.get("query").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing query"))?;
        let max_results = args.get("max_results").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
        let mut res = self.perplexity_research(query, max_results, true).await?;
        if let Some(obj) = res.as_object_mut() {
            let count = obj.get("citations_count").and_then(|v| v.as_u64()).unwrap_or(0);
            obj.insert(
                "research_summary".to_string(),
                json!(format!("Grounded research across {} live encyclopedia and web sources. Ready for synthesis with citations [1], [2].", count)),
            );
        }
        Ok(res)
    }

    /// Multi-step Perplexity reasoning tool across live sources.
    pub(crate) async fn perplexity_reason_tool(&self, args: Value) -> Result<Value> {
        let query = args.get("query").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing query"))?;
        let max_results = args.get("max_results").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
        let mut res = self.perplexity_research(query, max_results, true).await?;
        if let Some(obj) = res.as_object_mut() {
            let existing_context = obj.get("grounded_context").and_then(|v| v.as_str()).unwrap_or("");
            let reasoned_context = format!(
                "### Step-by-Step Reasoned Evidence for: \"{}\"\n\n{}\n\n[Reasoning Directives]\n1. Corroborate claims across at least 2 independent citations.\n2. Explicitly note conflicting reports or unverified assertions.\n3. Conclude with verifiable, cited takeaways [1], [2].\n",
                query, existing_context
            );
            obj.insert("grounded_context".to_string(), json!(reasoned_context));
        }
        Ok(res)
    }

    /// Perplexity-style Fact Confirmation and Verification Engine:
    /// Queries multi-source live knowledge and checks claim validity, consensus, and contradiction.
    pub(crate) async fn verify_claim_tool(&self, args: Value) -> Result<Value> {
        let claim = args.get("claim").and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing claim"))?;

        // 1. Research live web and encyclopedia sources for the claim
        let research = self.perplexity_research(claim, 5, true).await?;
        let citations = research.get("citations").and_then(|v| v.as_array()).cloned().unwrap_or_default();

        // 2. Analyze source consensus against claim
        let claim_lower = claim.to_lowercase();
        let claim_keywords: Vec<&str> = claim_lower
            .split_whitespace()
            .filter(|w| w.len() > 3 && !["with", "that", "this", "from", "have", "were", "been"].contains(w))
            .collect();

        let negation_words = ["false", "untrue", "debunked", "myth", "deprecated", "removed", "not true", "disproven", "refuted", "does not", "cannot"];

        let mut corroboration_count = 0;
        let mut contradiction_count = 0;
        let mut evidence_snippets = Vec::new();

        for c in &citations {
            let snippet = c.get("snippet").and_then(|v| v.as_str()).unwrap_or("");
            let deep = c.get("deep_content").and_then(|v| v.as_str()).unwrap_or("");
            let combined = format!("{} {}", snippet, deep).to_lowercase();

            let matched_keywords = claim_keywords.iter().filter(|kw| combined.contains(**kw)).count();
            let has_negation = negation_words.iter().any(|neg| combined.contains(neg));

            if matched_keywords >= claim_keywords.len().max(2) / 2 {
                if has_negation {
                    contradiction_count += 1;
                } else {
                    corroboration_count += 1;
                }
                let idx = c.get("index").and_then(|v| v.as_u64()).unwrap_or(0);
                let title = c.get("title").and_then(|v| v.as_str()).unwrap_or("");
                evidence_snippets.push(format!("[{}] {}: {}", idx, title, snippet));
            }
        }

        // Also cross-reference local memory store if available
        let local_mem = self.memory_store.verify_claim(claim).await;

        let verdict = if contradiction_count > 0 && contradiction_count >= corroboration_count {
            "REFUTED"
        } else if corroboration_count >= 2 || (corroboration_count >= 1 && citations.iter().any(|c| c.get("source").and_then(|s| s.as_str()) == Some("Wikipedia Encyclopedia"))) {
            "CONFIRMED"
        } else {
            "PLAUSIBLE / INCONCLUSIVE"
        };

        let consensus = format!(
            "Verdict: {}. Cross-checked across {} sources ({} corroborating, {} contradicting). Local memory: {}.",
            verdict, citations.len(), corroboration_count, contradiction_count, local_mem
        );

        Ok(json!({
            "status": "success",
            "claim": claim,
            "verdict": verdict,
            "consensus": consensus,
            "corroboration_count": corroboration_count,
            "contradiction_count": contradiction_count,
            "evidence": evidence_snippets,
            "citations": citations,
            "grounded_context": research.get("grounded_context").cloned().unwrap_or(json!(""))
        }))
    }
}
