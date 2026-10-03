// Pure Rust Syntax Tokenizer for Monaco Editor Engine.
// Provides fast token classification for Rust, TypeScript, Python, JSON, TOML, Markdown, and Shell.
// Stateful: multi-line constructs (block comments, raw strings, template literals,
// triple-quoted strings, markdown fences) are carried across lines via `LexerState`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenType {
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Operator,
    Macro,
    Punctuation,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenSpan {
    pub token_type: TokenType,
    pub text: String,
    pub start_col: usize,
    pub end_col: usize,
}

/// Lexer state carried from one line to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexerState {
    Normal,
    /// Inside a `/* ... */` block comment.
    BlockComment,
    /// Inside a Rust raw string `r#"..."#`; holds the number of `#` characters.
    RawString(u8),
    /// Inside a TS/JS template literal (backtick).
    Template,
    /// Inside a Python/TOML triple-quoted string.
    TripleString { quote: char },
    /// Inside a Markdown code fence; holds the declared language as an index
    /// into [`FENCE_LANGS`], or `u8::MAX` for unknown/plain content.
    MarkdownFence(u8),
}

/// Languages recognized for Markdown fence content coloring.
const FENCE_LANGS: [&str; 12] = [
    "rust",
    "typescript",
    "javascript",
    "python",
    "toml",
    "bash",
    "json",
    "css",
    "scss",
    "html",
    "yaml",
    "sql",
];

fn fence_lang_index(tag: &str) -> u8 {
    let lower = tag.trim().to_lowercase();
    FENCE_LANGS
        .iter()
        .position(|l| lower == *l)
        .map(|i| i as u8)
        .unwrap_or(u8::MAX)
}

pub struct Tokenizer;

fn make_span(token_type: TokenType, text: &str, start_col: usize, end_col: usize) -> TokenSpan {
    TokenSpan {
        token_type,
        text: text.to_string(),
        start_col,
        end_col,
    }
}

fn supports_block_comment(language: &str) -> bool {
    matches!(language, "rust" | "typescript" | "javascript" | "css" | "scss")
}

fn line_comment_language(language: &str) -> bool {
    matches!(language, "python" | "toml" | "bash")
}

/// Find the start of `needle` in `hay` at or after `from`; returns byte offset or None.
fn find_seq(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let bytes = hay.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let mut i = from;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Find an unescaped closing backtick at or after `from`; returns byte offset or None.
fn find_unescaped_backtick(hay: &str, from: usize) -> Option<usize> {
    let bytes = hay.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Find the closing delimiter of a Rust raw string (`"` followed by `hashes` `#` chars).
fn find_raw_closing(hay: &str, hashes: u8, from: usize) -> Option<usize> {
    let bytes = hay.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut j = i + 1;
            let mut seen = 0u8;
            while j < bytes.len() && bytes[j] == b'#' && seen < hashes {
                seen += 1;
                j += 1;
            }
            if seen == hashes {
                return Some(i);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

impl Tokenizer {
    /// Stateless convenience wrapper: tokenize a single line assuming no
    /// multi-line construct is already open.
    pub fn tokenize_line(line: &str, language: &str) -> Vec<TokenSpan> {
        Tokenizer::tokenize_line_with_state(line, language, LexerState::Normal).0
    }

    /// Tokenize `line` continuing from `state`, returning the spans and the
    /// state that the NEXT line must start from.
    pub fn tokenize_line_with_state(
        line: &str,
        language: &str,
        state: LexerState,
    ) -> (Vec<TokenSpan>, LexerState) {
        if line.is_empty() {
            return (Vec::new(), state);
        }

        // Performance guard (VS Code editor.maxTokenizationLineLength):
        // treat huge lines or plaintext as a single Plain span; carry state through.
        if language == "plaintext" || line.len() > 20_000 {
            return (
                vec![make_span(TokenType::Plain, line, 0, line.chars().count())],
                state,
            );
        }

        let mut spans: Vec<TokenSpan> = Vec::new();
        let mut rest_start = 0usize;

        // Resolve the incoming multi-line construct first.
        let (mut next_state, done) = match state {
            LexerState::Normal => (LexerState::Normal, false),
            LexerState::BlockComment => {
                if let Some(end) = find_seq(line, "*/", 0) {
                    let end_col = end + 2;
                    spans.push(make_span(TokenType::Comment, &line[..end_col], 0, end_col));
                    rest_start = end_col;
                    (LexerState::Normal, false)
                } else {
                    spans.push(make_span(TokenType::Comment, line, 0, line.chars().count()));
                    (LexerState::BlockComment, true)
                }
            }
            LexerState::RawString(hashes) => {
                if let Some(end) = find_raw_closing(line, hashes, 0) {
                    let end_col = end + 1 + hashes as usize;
                    spans.push(make_span(TokenType::String, &line[..end_col], 0, end_col));
                    rest_start = end_col;
                    (LexerState::Normal, false)
                } else {
                    spans.push(make_span(TokenType::String, line, 0, line.chars().count()));
                    (LexerState::RawString(hashes), true)
                }
            }
            LexerState::Template => {
                if let Some(end) = find_unescaped_backtick(line, 0) {
                    let end_col = end + 1;
                    spans.push(make_span(TokenType::String, &line[..end_col], 0, end_col));
                    rest_start = end_col;
                    (LexerState::Normal, false)
                } else {
                    spans.push(make_span(TokenType::String, line, 0, line.chars().count()));
                    (LexerState::Template, true)
                }
            }
            LexerState::TripleString { quote } => {
                let d = [quote, quote, quote].iter().collect::<String>();
                if let Some(end) = line.find(&d) {
                    let end_col = end + 3;
                    spans.push(make_span(TokenType::String, &line[..end_col], 0, end_col));
                    rest_start = end_col;
                    (LexerState::Normal, false)
                } else {
                    spans.push(make_span(TokenType::String, line, 0, line.chars().count()));
                    (LexerState::TripleString { quote }, true)
                }
            }
            LexerState::MarkdownFence(lang_idx) => {
                let t = line.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    let indent = line.len() - t.len();
                    let c_indent = line[..indent].chars().count();
                    spans.push(make_span(TokenType::Plain, &line[..indent], 0, c_indent));
                    spans.push(make_span(
                        TokenType::Comment,
                        t,
                        c_indent,
                        line.chars().count(),
                    ));
                    rest_start = line.len();
                    (LexerState::Normal, false)
                } else if lang_idx != u8::MAX {
                    let fence_lang = FENCE_LANGS[lang_idx as usize];
                    spans.extend(Tokenizer::tokenize_line(line, fence_lang));
                    (LexerState::MarkdownFence(lang_idx), true)
                } else {
                    spans.push(make_span(TokenType::String, line, 0, line.chars().count()));
                    (LexerState::MarkdownFence(lang_idx), true)
                }
            }
        };
        if done {
            return (spans, next_state);
        }

        // Normal scan of the remainder of the line. `rest_start` is a byte offset;
        // span columns are char-based.
        let c_rest = line[..rest_start].chars().count();
        let trimmed = line[rest_start..].trim_start();
        let b_indent = rest_start + (line[rest_start..].len() - trimmed.len());
        let c_indent = line[..b_indent].chars().count();

        if b_indent > rest_start {
            spans.push(make_span(
                TokenType::Plain,
                &line[rest_start..b_indent],
                c_rest,
                c_indent,
            ));
        }

        // Markdown fence opener
        if language == "markdown"
            && (trimmed.starts_with("```") || trimmed.starts_with("~~~"))
        {
            let tag = trimmed
                .trim_start_matches('`')
                .trim_start_matches('~')
                .trim();
            let idx = fence_lang_index(tag);
            spans.push(make_span(
                TokenType::Comment,
                trimmed,
                c_indent,
                c_indent + trimmed.chars().count(),
            ));
            return (spans, LexerState::MarkdownFence(idx));
        }

        // Line-comment detection
        if trimmed.starts_with("//")
            || (line_comment_language(language) && trimmed.starts_with('#'))
        {
            spans.push(make_span(
                TokenType::Comment,
                trimmed,
                c_indent,
                c_indent + trimmed.chars().count(),
            ));
            return (spans, next_state);
        }

        let chars: Vec<char> = line[b_indent..].chars().collect();
        let mut idx = 0;
        let base_col = c_indent;

        while idx < chars.len() {
            let c = chars[idx];

            // Whitespace
            if c.is_whitespace() {
                let start = idx;
                while idx < chars.len() && chars[idx].is_whitespace() {
                    idx += 1;
                }
                let text: String = chars[start..idx].iter().collect();
                spans.push(make_span(
                    TokenType::Plain,
                    &text,
                    base_col + start,
                    base_col + idx,
                ));
                continue;
            }

            // Line comments
            if (c == '/' && idx + 1 < chars.len() && chars[idx + 1] == '/')
                || (line_comment_language(language) && c == '#')
            {
                let text: String = chars[idx..].iter().collect();
                spans.push(make_span(
                    TokenType::Comment,
                    &text,
                    base_col + idx,
                    base_col + chars.len(),
                ));
                break;
            }

            // Block comments (/* ... */)
            if supports_block_comment(language)
                && c == '/'
                && idx + 1 < chars.len()
                && chars[idx + 1] == '*'
            {
                let start = idx;
                let mut j = idx + 2;
                let mut end_idx = None;
                while j + 1 < chars.len() {
                    if chars[j] == '*' && chars[j + 1] == '/' {
                        end_idx = Some(j + 2);
                        break;
                    }
                    j += 1;
                }
                if let Some(e) = end_idx {
                    let text: String = chars[start..e].iter().collect();
                    spans.push(make_span(
                        TokenType::Comment,
                        &text,
                        base_col + start,
                        base_col + e,
                    ));
                    idx = e;
                    continue;
                }
                let text: String = chars[start..].iter().collect();
                spans.push(make_span(
                    TokenType::Comment,
                    &text,
                    base_col + start,
                    base_col + chars.len(),
                ));
                next_state = LexerState::BlockComment;
                break;
            }

            // String literals (incl. triple-quoted and template literals)
            if c == '"' || c == '\'' || c == '`' {
                let quote = c;
                let start = idx;

                // Triple-quoted string (python/toml)
                if (quote == '"' || quote == '\'')
                    && (language == "python" || language == "toml")
                    && idx + 2 < chars.len()
                    && chars[idx + 1] == quote
                    && chars[idx + 2] == quote
                {
                    let mut k = idx + 3;
                    let mut close_idx = None;
                    while k + 2 < chars.len() {
                        if chars[k] == quote && chars[k + 1] == quote && chars[k + 2] == quote {
                            close_idx = Some(k);
                            break;
                        }
                        k += 1;
                    }
                    if let Some(c_idx) = close_idx {
                        let end_idx = c_idx + 3;
                        let text: String = chars[start..end_idx].iter().collect();
                        spans.push(make_span(
                            TokenType::String,
                            &text,
                            base_col + start,
                            base_col + end_idx,
                        ));
                        idx = end_idx;
                    } else {
                        let text: String = chars[start..].iter().collect();
                        spans.push(make_span(
                            TokenType::String,
                            &text,
                            base_col + start,
                            base_col + chars.len(),
                        ));
                        next_state = LexerState::TripleString { quote };
                        break;
                    }
                    continue;
                }

                idx += 1;
                let mut escaped = false;
                while idx < chars.len() {
                    let cur = chars[idx];
                    if escaped {
                        escaped = false;
                    } else if cur == '\\' {
                        escaped = true;
                    } else if cur == quote {
                        idx += 1;
                        break;
                    }
                    idx += 1;
                }
                let text: String = chars[start..idx].iter().collect();
                let closed = idx > 0 && chars.get(idx - 1) == Some(&quote) && !escaped;
                spans.push(make_span(
                    TokenType::String,
                    &text,
                    base_col + start,
                    base_col + idx,
                ));
                if !closed && quote == '`' && (language == "typescript" || language == "javascript")
                {
                    next_state = LexerState::Template;
                    break;
                }
                continue;
            }

            // Numbers
            if c.is_ascii_digit() {
                let start = idx;
                while idx < chars.len()
                    && (chars[idx].is_alphanumeric() || chars[idx] == '.' || chars[idx] == '_')
                {
                    idx += 1;
                }
                let text: String = chars[start..idx].iter().collect();
                spans.push(make_span(
                    TokenType::Number,
                    &text,
                    base_col + start,
                    base_col + idx,
                ));
                continue;
            }

            // Identifiers / Keywords / Types / Raw strings
            if c.is_alphabetic() || c == '_' {
                let start = idx;
                while idx < chars.len() && (chars[idx].is_alphanumeric() || chars[idx] == '_') {
                    idx += 1;
                }
                let word: String = chars[start..idx].iter().collect();

                // Rust raw string opener: r"..." / r#"..."# / br##"..."##
                if language == "rust"
                    && (word == "r" || word == "br")
                    && idx < chars.len()
                    && (chars[idx] == '"' || chars[idx] == '#')
                {
                    let mut hashes = 0u8;
                    let mut j = idx;
                    while j < chars.len() && chars[j] == '#' {
                        hashes += 1;
                        j += 1;
                    }
                    if j < chars.len() && chars[j] == '"' {
                        let mut k = j + 1;
                        let mut close_idx = None;
                        while k < chars.len() {
                            if chars[k] == '"' {
                                let mut m = k + 1;
                                let mut seen = 0u8;
                                while m < chars.len() && chars[m] == '#' && seen < hashes {
                                    seen += 1;
                                    m += 1;
                                }
                                if seen == hashes {
                                    close_idx = Some(k);
                                    break;
                                }
                                k = m;
                            } else {
                                k += 1;
                            }
                        }
                        if let Some(c_idx) = close_idx {
                            let end_idx = c_idx + 1 + hashes as usize;
                            let text: String = chars[start..end_idx].iter().collect();
                            spans.push(make_span(
                                TokenType::String,
                                &text,
                                base_col + start,
                                base_col + end_idx,
                            ));
                            idx = end_idx;
                            continue;
                        }
                        let text: String = chars[start..].iter().collect();
                        spans.push(make_span(
                            TokenType::String,
                            &text,
                            base_col + start,
                            base_col + chars.len(),
                        ));
                        next_state = LexerState::RawString(hashes);
                        break;
                    }
                }

                // Macro check in Rust (e.g. println!)
                let mut word = word;
                let is_macro = if idx < chars.len() && chars[idx] == '!' {
                    idx += 1;
                    word.push('!');
                    true
                } else {
                    false
                };

                let token_type = if is_macro {
                    TokenType::Macro
                } else if Self::is_keyword(&word, language) {
                    TokenType::Keyword
                } else if Self::is_type(&word, language) {
                    TokenType::Type
                } else if idx < chars.len() && chars[idx] == '(' {
                    TokenType::Function
                } else {
                    TokenType::Plain
                };

                spans.push(make_span(
                    token_type,
                    &word,
                    base_col + start,
                    base_col + idx,
                ));
                continue;
            }

            // Operators & Punctuation
            let start = idx;
            let token_type = match c {
                '{' | '}' | '(' | ')' | '[' | ']' | ';' | ',' | '.' => {
                    idx += 1;
                    TokenType::Punctuation
                }
                '+' | '-' | '*' | '/' | '=' | '<' | '>' | '!' | '&' | '|' | '^' | '%' | '?'
                | ':' | '~' => {
                    while idx < chars.len() && "+-*/=<>!&|^%?:~".contains(chars[idx]) {
                        idx += 1;
                    }
                    TokenType::Operator
                }
                _ => {
                    idx += 1;
                    TokenType::Plain
                }
            };

            let text: String = chars[start..idx].iter().collect();
            spans.push(make_span(
                token_type,
                &text,
                base_col + start,
                base_col + idx,
            ));
        }

        (spans, next_state)
    }

    fn is_keyword(word: &str, language: &str) -> bool {
        match language {
            "rust" => matches!(
                word,
                "as" | "async"
                    | "await"
                    | "break"
                    | "const"
                    | "continue"
                    | "crate"
                    | "dyn"
                    | "else"
                    | "enum"
                    | "extern"
                    | "false"
                    | "fn"
                    | "for"
                    | "if"
                    | "impl"
                    | "in"
                    | "let"
                    | "loop"
                    | "match"
                    | "mod"
                    | "move"
                    | "mut"
                    | "pub"
                    | "ref"
                    | "return"
                    | "self"
                    | "static"
                    | "struct"
                    | "super"
                    | "trait"
                    | "true"
                    | "type"
                    | "unsafe"
                    | "use"
                    | "where"
                    | "while"
            ),
            "typescript" | "javascript" => matches!(
                word,
                "async"
                    | "await"
                    | "break"
                    | "case"
                    | "catch"
                    | "class"
                    | "const"
                    | "continue"
                    | "debugger"
                    | "default"
                    | "delete"
                    | "do"
                    | "else"
                    | "export"
                    | "extends"
                    | "false"
                    | "finally"
                    | "for"
                    | "function"
                    | "if"
                    | "import"
                    | "in"
                    | "instanceof"
                    | "let"
                    | "new"
                    | "null"
                    | "return"
                    | "super"
                    | "switch"
                    | "this"
                    | "throw"
                    | "true"
                    | "try"
                    | "typeof"
                    | "var"
                    | "void"
                    | "while"
                    | "with"
                    | "yield"
                    | "interface"
                    | "type"
                    | "enum"
                    | "implements"
            ),
            "python" => matches!(
                word,
                "False"
                    | "None"
                    | "True"
                    | "and"
                    | "as"
                    | "assert"
                    | "async"
                    | "await"
                    | "break"
                    | "class"
                    | "continue"
                    | "def"
                    | "del"
                    | "elif"
                    | "else"
                    | "except"
                    | "finally"
                    | "for"
                    | "from"
                    | "global"
                    | "if"
                    | "import"
                    | "in"
                    | "is"
                    | "lambda"
                    | "nonlocal"
                    | "not"
                    | "or"
                    | "pass"
                    | "raise"
                    | "return"
                    | "try"
                    | "while"
                    | "with"
                    | "yield"
            ),
            _ => false,
        }
    }

    fn is_type(word: &str, language: &str) -> bool {
        match language {
            "rust" => {
                matches!(
                    word,
                    "bool"
                        | "char"
                        | "i8"
                        | "i16"
                        | "i32"
                        | "i64"
                        | "i128"
                        | "isize"
                        | "u8"
                        | "u16"
                        | "u32"
                        | "u64"
                        | "u128"
                        | "usize"
                        | "f32"
                        | "f64"
                        | "str"
                        | "String"
                        | "Option"
                        | "Result"
                        | "Vec"
                        | "Box"
                        | "Rc"
                        | "Arc"
                        | "Mutex"
                        | "RefCell"
                        | "Some"
                        | "None"
                        | "Ok"
                        | "Err"
                        | "Self"
                ) || (word
                    .chars()
                    .next()
                    .map(|c| c.is_uppercase())
                    .unwrap_or(false)
                    && !word.ends_with('!'))
            }
            "typescript" | "javascript" => {
                matches!(
                    word,
                    "string"
                        | "number"
                        | "boolean"
                        | "any"
                        | "void"
                        | "never"
                        | "unknown"
                        | "object"
                        | "Promise"
                        | "Array"
                        | "Map"
                        | "Set"
                        | "Record"
                ) || word
                    .chars()
                    .next()
                    .map(|c| c.is_uppercase())
                    .unwrap_or(false)
            }
            "python" => matches!(
                word,
                "int"
                    | "float"
                    | "str"
                    | "bool"
                    | "list"
                    | "dict"
                    | "set"
                    | "tuple"
                    | "Optional"
                    | "Union"
                    | "Any"
                    | "List"
                    | "Dict"
                    | "Set"
                    | "Tuple"
            ),
            _ => word
                .chars()
                .next()
                .map(|c| c.is_uppercase())
                .unwrap_or(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LexerState, TokenType, Tokenizer};

    fn token_types(spans: &[super::TokenSpan]) -> Vec<TokenType> {
        spans.iter().map(|s| s.token_type).collect()
    }

    #[test]
    fn test_tokenize_rust_line() {
        let spans = Tokenizer::tokenize_line("pub fn test_run() -> bool {", "rust");
        let types = token_types(&spans);
        assert!(types.contains(&TokenType::Keyword)); // pub, fn
        assert!(types.contains(&TokenType::Function)); // test_run
        assert!(types.contains(&TokenType::Type)); // bool
        assert!(types.contains(&TokenType::Operator)); // ->
        assert!(types.contains(&TokenType::Punctuation)); // (, ), {
    }

    #[test]
    fn test_tokenize_comment_and_string() {
        let spans = Tokenizer::tokenize_line("    // this is a comment", "rust");
        assert_eq!(spans[1].token_type, TokenType::Comment);

        let spans_str = Tokenizer::tokenize_line("let x = \"hello world\";", "rust");
        assert!(spans_str.iter().any(|s| s.token_type == TokenType::String));
    }

    #[test]
    fn test_block_comment_spans_lines() {
        let (s1, st1) =
            Tokenizer::tokenize_line_with_state("fn main() { /* start", "rust", LexerState::Normal);
        assert_eq!(st1, LexerState::BlockComment);
        assert!(s1.iter().any(|s| s.token_type == TokenType::Comment));

        let (s2, st2) = Tokenizer::tokenize_line_with_state("   still comment", "rust", st1);
        assert_eq!(st2, LexerState::BlockComment);
        assert_eq!(s2.len(), 1);
        assert_eq!(s2[0].token_type, TokenType::Comment);
        assert_eq!(s2[0].end_col, "   still comment".len());

        let (s3, st3) = Tokenizer::tokenize_line_with_state("   end */ let x = 1;", "rust", st2);
        assert_eq!(st3, LexerState::Normal);
        assert!(s3.iter().any(|s| s.token_type == TokenType::Comment));
        assert!(s3.iter().any(|s| s.token_type == TokenType::Keyword)); // let
    }

    #[test]
    fn test_rust_raw_string_spans_lines() {
        let (s1, st1) =
            Tokenizer::tokenize_line_with_state("let s = r#\"line one", "rust", LexerState::Normal);
        assert_eq!(st1, LexerState::RawString(1));
        assert!(s1.iter().any(|s| s.token_type == TokenType::String));

        let (s2, st2) =
            Tokenizer::tokenize_line_with_state("line two\"#;", "rust", LexerState::RawString(1));
        assert_eq!(st2, LexerState::Normal);
        assert!(s2.iter().any(|s| s.token_type == TokenType::String));
    }

    #[test]
    fn test_python_triple_quote_spans_lines() {
        let (_s1, st1) = Tokenizer::tokenize_line_with_state(
            "doc = \"\"\"This is a",
            "python",
            LexerState::Normal,
        );
        assert_eq!(st1, LexerState::TripleString { quote: '"' });

        let (s2, st2) = Tokenizer::tokenize_line_with_state(
            "multiline docstring\"\"\"",
            "python",
            LexerState::TripleString { quote: '"' },
        );
        assert_eq!(st2, LexerState::Normal);
        assert_eq!(s2.len(), 1);
        assert_eq!(s2[0].token_type, TokenType::String);
    }

    #[test]
    fn test_ts_template_literal_spans_lines() {
        let (_s1, st1) = Tokenizer::tokenize_line_with_state(
            "const msg = `hello",
            "typescript",
            LexerState::Normal,
        );
        assert_eq!(st1, LexerState::Template);

        let (s2, st2) =
            Tokenizer::tokenize_line_with_state("world`;", "typescript", LexerState::Template);
        assert_eq!(st2, LexerState::Normal);
        assert!(s2.iter().any(|s| s.token_type == TokenType::String));
    }

    #[test]
    fn test_markdown_fence_spans_lines() {
        let (_s1, st1) = Tokenizer::tokenize_line_with_state("```rust", "markdown", LexerState::Normal);
        assert_eq!(st1, LexerState::MarkdownFence(0));

        let (s2, st2) = Tokenizer::tokenize_line_with_state("fn main() {}", "markdown", st1);
        assert_eq!(st2, LexerState::MarkdownFence(0));
        assert!(s2.iter().any(|s| s.token_type == TokenType::Keyword));

        let (s3, st3) = Tokenizer::tokenize_line_with_state("```", "markdown", st2);
        assert_eq!(st3, LexerState::Normal);
        assert!(s3.iter().any(|s| s.token_type == TokenType::Comment));
    }

    #[test]
    fn test_markdown_fence_unknown_lang_plain_content() {
        let (_s1, st1) =
            Tokenizer::tokenize_line_with_state("```nonsense", "markdown", LexerState::Normal);
        assert_eq!(st1, LexerState::MarkdownFence(u8::MAX));
        let (s2, st2) =
            Tokenizer::tokenize_line_with_state("any text here", "markdown", st1);
        assert_eq!(st2, LexerState::MarkdownFence(u8::MAX));
        assert!(s2.iter().all(|s| s.token_type == TokenType::String));
    }
}
