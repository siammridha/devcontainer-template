use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use arborium::advanced::{CompiledGrammar, GrammarConfig};
use arborium::{GrammarStore, Highlighter};

const PLAIN_ABOVE_BYTES: usize = 2 * 1024 * 1024;
// VS Code's editor.maxTokenizationLineLength.
const PLAIN_ABOVE_LINE: usize = 20_000;

/// A run of one style in a line; `color` is `None` for the default ink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub color: Option<u32>,
    pub bold: bool,
    pub italic: bool,
}

const KEYWORD: u32 = 0xd38cf0;
const STRING: u32 = 0xa5d68a;
const NUMBER: u32 = 0xf5a35a;
const NAME: u32 = 0x7cb4ff;
const TYPE: u32 = 0xe8c46a;
const DIM: u32 = 0x7a7a82;

/// Capture names → (color, bold, italic); a capture takes the longest dot-prefix listed here, as in Zed.
const THEME: &[(&str, Option<u32>, bool, bool)] = &[
    ("none", None, false, false),
    ("keyword", Some(KEYWORD), false, false),
    ("punctuation.special", Some(KEYWORD), false, false),
    ("string", Some(STRING), false, false),
    ("text.literal", Some(STRING), false, false),
    ("number", Some(NUMBER), false, false),
    ("boolean", Some(NUMBER), false, false),
    ("constant", Some(NUMBER), false, false),
    ("function", Some(NAME), false, false),
    ("property", Some(NAME), false, false),
    ("string.special.key", Some(NAME), false, false),
    ("tag", Some(NAME), false, false),
    ("text.uri", Some(NAME), false, false),
    ("text.reference", Some(NAME), false, false),
    ("type", Some(TYPE), false, false),
    ("constructor", Some(TYPE), false, false),
    ("attribute", Some(TYPE), false, false),
    ("comment", Some(DIM), false, true),
    ("text.quote", Some(DIM), false, false),
    ("text.title", Some(NAME), true, false),
    ("text.strong", None, true, false),
    ("text.emphasis", None, false, true),
];

const INK: u8 = 0;

fn style(capture: &str) -> Option<u8> {
    THEME
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            capture
                .strip_prefix(t.0)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .max_by_key(|(_, t)| t.0.len())
        .map(|(i, _)| i as u8)
}

fn language(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "rs" => "rust",
        "toml" => "toml",
        "json" | "jsonc" => "json",
        "md" | "markdown" => "markdown",
        "html" | "htm" => "html",
        "css" => "css",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "sh" | "bash" | "zsh" => "bash",
        "yml" | "yaml" => "yaml",
        "py" => "python",
        "dockerfile" | "containerfile" => "dockerfile",
        _ => return None,
    })
}

fn language_of(name: &str, text: &str) -> Option<&'static str> {
    let base = name.rsplit('/').next().unwrap_or(name);
    let by_name = match base {
        "Dockerfile" | "Containerfile" => Some("dockerfile"),
        ".bashrc" | ".bash_profile" | ".profile" | ".zshrc" => Some("bash"),
        "Cargo.lock" => Some("toml"),
        _ => None,
    };
    let by_extension = || language(base.rsplit_once('.')?.1);
    let by_first_line = || {
        let first = text.lines().next()?.strip_prefix("#!")?;
        if first.contains("python") {
            Some("python")
        } else if ["bash", "/sh", " sh", "zsh"]
            .iter()
            .any(|s| first.contains(s))
        {
            Some("bash")
        } else {
            None
        }
    };
    by_name.or_else(by_extension).or_else(by_first_line)
}

/// arborium's Markdown has no inline part, so ours adds it (bold, italic, code, links).
fn markdown_grammars(store: &GrammarStore) {
    let grammars = [
        (
            "markdown",
            GrammarConfig {
                language: arborium::lang_markdown::language().into(),
                highlights_query: include_str!("../queries/markdown-highlights.scm"),
                injections_query: include_str!("../queries/markdown-injections.scm"),
                locals_query: "",
            },
        ),
        (
            "markdown_inline",
            GrammarConfig {
                language: tree_sitter_md::INLINE_LANGUAGE.into(),
                highlights_query: include_str!("../queries/markdown-inline-highlights.scm"),
                injections_query: "",
                locals_query: "",
            },
        ),
    ];
    for (name, config) in grammars {
        if let Ok(grammar) = CompiledGrammar::new(config) {
            store.insert(name, Arc::new(grammar));
        }
    }
}

fn plain(text: &str) -> Vec<Vec<Span>> {
    vec![Vec::new(); text.lines().count()]
}

fn fence_language(fence: &str) -> Option<&'static str> {
    match fence.to_ascii_lowercase().as_str() {
        "rust" => Some("rust"),
        "python" => Some("python"),
        "javascript" => Some("javascript"),
        "typescript" => Some("typescript"),
        "shell" | "console" => Some("bash"),
        other => language(other),
    }
}

/// One list of spans per line of `text`; byte ranges exclude the line ending.
pub fn highlight(name: &str, text: &str) -> Vec<Vec<Span>> {
    spans(language_of(name, text), text)
}

pub fn highlight_fence(fence: &str, text: &str) -> Vec<Vec<Span>> {
    spans(fence_language(fence), text)
}

fn spans(lang: Option<&'static str>, text: &str) -> Vec<Vec<Span>> {
    if text.len() > PLAIN_ABOVE_BYTES {
        return plain(text);
    }
    let Some(lang) = lang else {
        return plain(text);
    };
    // Made per call and dropped on return: compiled grammars are not kept between files.
    let store = GrammarStore::new();
    if lang == "markdown" {
        markdown_grammars(&store);
    }
    let Ok(mut found) = Highlighter::with_store(Arc::new(store)).highlight_spans(lang, text) else {
        return plain(text);
    };
    // Wider spans first so nested ones paint over them; on the same range the earlier pattern wins, as in tree-sitter-highlight.
    found.sort_by_key(|s| (Reverse(s.end - s.start), Reverse(s.pattern_index)));
    let mut paint = vec![INK; text.len()];
    for span in found {
        let Some(style) = style(&span.capture) else {
            continue;
        };
        if let Some(bytes) = paint.get_mut(span.start as usize..span.end as usize) {
            bytes.fill(style);
        }
    }

    let mut out = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        let len = line.trim_end_matches(['\n', '\r']).len();
        at += line.len();
        let mut spans: Vec<Span> = Vec::new();
        if len <= PLAIN_ABOVE_LINE {
            let mut i = 0;
            while i < len {
                let s = paint[start + i];
                let run = paint[start + i..start + len]
                    .iter()
                    .take_while(|&&p| p == s)
                    .count();
                let (_, color, bold, italic) = THEME[s as usize];
                if color.is_some() || bold || italic {
                    spans.push(Span {
                        range: i..i + run,
                        color,
                        bold,
                        italic,
                    });
                }
                i += run;
            }
        }
        out.push(spans);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled<'a>(text: &'a str, line: &'a [Span]) -> Vec<(&'a str, Option<u32>, bool, bool)> {
        line.iter()
            .map(|s| (&text[s.range.clone()], s.color, s.bold, s.italic))
            .collect()
    }

    #[test]
    fn rust_keywords_functions_and_comments() {
        let text = "fn main() {} // hi\n";
        let lines = highlight("main.rs", text);
        assert_eq!(
            styled(text, &lines[0]),
            [
                ("fn", Some(0xd38cf0), false, false),
                ("main", Some(0x7cb4ff), false, false),
                ("// hi", Some(0x7a7a82), false, true),
            ]
        );
    }

    #[test]
    fn toml_keys_strings_and_numbers() {
        let text = "[tasks.dev]\ncmd = \"npm run dev\"\nn = 3";
        let lines = highlight("tasks.toml", text);
        assert_eq!(lines.len(), 3);
        let line = "cmd = \"npm run dev\"";
        assert_eq!(
            styled(line, &lines[1]),
            [
                ("cmd", Some(0x7cb4ff), false, false),
                ("\"npm run dev\"", Some(0xa5d68a), false, false),
            ]
        );
        assert_eq!(
            styled("n = 3", &lines[2])[1],
            ("3", Some(0xf5a35a), false, false)
        );
    }

    #[test]
    fn markdown_headings_are_bold_and_json_keys_are_keys() {
        let lines = highlight("README.md", "# Title\n");
        assert_eq!(
            styled("# Title", &lines[0]),
            [("# Title", Some(0x7cb4ff), true, false)]
        );
        let json = "{\"a\": \"b\"}";
        let lines = highlight("x.JSON", json);
        let spans = styled(json, &lines[0]);
        assert_eq!(spans[0], ("\"a\"", Some(0x7cb4ff), false, false));
        assert_eq!(spans[1], ("\"b\"", Some(0xa5d68a), false, false));
    }

    #[test]
    fn names_and_first_lines_pick_the_language() {
        let script = "#!/bin/bash\necho \"hi\"\n";
        assert!(
            highlight("run", script)[1]
                .iter()
                .any(|s| s.color == Some(0xa5d68a))
        );
        let docker = "FROM debian\n";
        assert!(!highlight("Dockerfile", docker)[0].is_empty());
    }

    #[test]
    fn fence_names_pick_the_language_their_extension_does() {
        let fences = [
            ("rust", "a.rs", "fn main() {} // hi\n"),
            ("Python", "a.py", "x = \"hi\"  # hi\n"),
            ("javascript", "a.js", "const x = \"hi\";\n"),
            ("typescript", "a.ts", "const x: number = 1;\n"),
            ("shell", "a.sh", "echo \"hi\"\n"),
            ("console", "a.sh", "echo \"hi\"\n"),
            ("rs", "a.rs", "fn main() {}\n"),
        ];
        for (fence, file, text) in fences {
            let spans = highlight_fence(fence, text);
            assert!(!spans[0].is_empty(), "{fence}");
            assert_eq!(spans, highlight(file, text), "{fence}");
        }
        assert_eq!(highlight_fence("zzz", "a\n"), [vec![]]);
    }

    #[test]
    fn unknown_files_come_back_plain() {
        assert_eq!(highlight("notes.zzz", "a\nb\n"), [vec![], vec![]]);
    }

    #[test]
    fn only_a_very_long_line_comes_back_plain() {
        let text = format!(
            "fn a() {{}}\nlet x = \"{}\";\nfn b() {{}}\n",
            "a".repeat(PLAIN_ABOVE_LINE)
        );
        let lines = highlight("a.rs", &text);
        assert_eq!(lines.len(), 3);
        assert!(!lines[0].is_empty());
        assert!(lines[1].is_empty());
        assert!(!lines[2].is_empty());
    }

    #[test]
    fn html_tags_and_attributes_and_markdown_markup_get_colors() {
        let html = "<a href=\"x\">hi</a>";
        let lines = highlight("index.html", html);
        let spans = styled(html, &lines[0]);
        assert!(spans.contains(&("a", Some(0x7cb4ff), false, false)));
        assert!(spans.contains(&("href", Some(0xe8c46a), false, false)));
        let md = "Some **bold**, *slant*, `code` and [link](u).\n- item\n\n> quote\n";
        let lines = highlight("notes.md", md);
        let line: Vec<&str> = md.lines().collect();
        let first = styled(line[0], &lines[0]);
        assert!(first.iter().any(|s| s.0.contains("bold") && s.2));
        assert!(first.iter().any(|s| s.0.contains("slant") && s.3));
        assert!(
            first
                .iter()
                .any(|s| s.0.contains("code") && s.1 == Some(0xa5d68a))
        );
        assert!(
            first
                .iter()
                .any(|s| s.0.contains("link") && s.1 == Some(0x7cb4ff))
        );
        assert!(styled(line[1], &lines[1]).iter().any(|s| s.0.trim() == "-"));
        assert!(
            styled(line[3], &lines[3])
                .iter()
                .any(|s| s.0.contains("quote"))
        );
    }

    #[test]
    fn javascript_inside_an_html_script_gets_colors() {
        let html = "<script>\nconst n = 42;\n</script>\n";
        let lines = highlight("page.html", html);
        let spans = styled("const n = 42;", &lines[1]);
        assert!(spans.contains(&("const", Some(0xd38cf0), false, false)));
        assert!(spans.contains(&("42", Some(0xf5a35a), false, false)));
    }
}
