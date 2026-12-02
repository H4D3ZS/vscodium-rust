//! Built-in file associations and language-server families.

use std::path::Path;

/// The document language ID sent to the language server and extension host.
pub fn language_for_path(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let lower = name.to_ascii_lowercase();
    let lang = match (name, lower.as_str()) {
        (_, "dockerfile" | "containerfile") => "dockerfile",
        (_, "makefile" | "gnumakefile") => "makefile",
        (_, ".bashrc" | ".bash_profile" | ".profile" | ".zshrc" | ".zprofile") => "bash",
        (_, ".babelrc" | ".eslintrc" | "devcontainer.json" | ".devcontainer.json") => "jsonc",
        _ if lower.ends_with(".json")
            && (lower.starts_with("tsconfig")
                || lower.starts_with("jsconfig")
                || path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|dir| dir == ".vscode")) =>
        {
            "jsonc"
        }
        _ if name.ends_with(".C") || name.ends_with(".H") => "cpp",
        _ => match lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("") {
            "rs" => "rust",
            "ts" | "mts" | "cts" => "typescript",
            "tsx" => "typescriptreact",
            "js" | "mjs" | "cjs" => "javascript",
            "jsx" => "javascriptreact",
            "py" | "pyi" | "pyw" => "python",
            "json" => "json",
            "jsonc" | "json5" | "code-workspace" => "jsonc",
            "yaml" | "yml" => "yaml",
            "toml" => "toml",
            "md" | "markdown" => "markdown",
            "html" | "htm" => "html",
            "css" => "css",
            "scss" => "scss",
            "less" => "less",
            "sh" | "bash" | "zsh" => "bash",
            "c" | "h" => "c",
            "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => "cpp",
            "m" => "objective-c",
            "mm" => "objective-cpp",
            "go" => "go",
            "zig" | "zon" => "zig",
            "lua" => "lua",
            "swift" => "swift",
            "java" => "java",
            "cs" => "csharp",
            "kt" | "kts" => "kotlin",
            "php" => "php",
            "rb" => "ruby",
            "dart" => "dart",
            "sql" => "sql",
            "xml" | "svg" => "xml",
            _ => {
                return crate::lsp::ext_servers::language_for_filename(&lower)
                    .unwrap_or_else(|| "plaintext".into());
            }
        },
    };
    lang.into()
}

/// Keep the editor's built-in syntax rules for languages that share a lexer.
pub(crate) fn syntax_language(language: &str) -> &str {
    match language {
        "typescriptreact" => "typescript",
        "javascriptreact" => "javascript",
        "less" => "css",
        _ => language,
    }
}

pub(crate) fn supports_block_comment(language: &str) -> bool {
    matches!(
        language,
        "rust"
            | "typescript"
            | "javascript"
            | "css"
            | "scss"
            | "jsonc"
            | "c"
            | "cpp"
            | "objective-c"
            | "objective-cpp"
            | "go"
            | "zig"
            | "java"
            | "csharp"
            | "swift"
            | "kotlin"
            | "php"
            | "dart"
    )
}

pub(crate) fn server_family(language: &str) -> &str {
    match language {
        "rs" => "rust",
        "py" => "python",
        "ts" | "js" | "typescriptreact" | "javascript" | "javascriptreact" => "typescript",
        "c" | "objective-c" | "objective-cpp" => "cpp",
        "jsonc" => "json",
        "scss" | "less" => "css",
        _ => language,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_dialects_and_recognizes_source_and_config_files() {
        for (name, language) in [
            ("src/main.rs", "rust"),
            ("src/App.TSX", "typescriptreact"),
            ("component.jsx", "javascriptreact"),
            ("build.mjs", "javascript"),
            ("tsconfig.json", "jsonc"),
            ("Cargo.toml", "toml"),
            ("app.less", "less"),
            ("app.scss", "scss"),
            ("main.c", "c"),
            ("main.C", "cpp"),
            ("view.mm", "objective-cpp"),
            ("main.go", "go"),
            ("main.zig", "zig"),
            ("init.lua", "lua"),
            ("routes.php", "php"),
            (".bashrc", "bash"),
            ("unknown", "plaintext"),
        ] {
            assert_eq!(language_for_path(Path::new(name)), language, "{name}");
        }
    }
}
