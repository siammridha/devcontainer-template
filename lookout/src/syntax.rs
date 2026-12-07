use std::ops::Range;
use std::str::FromStr;
use std::sync::OnceLock;

use syntect::easy::HighlightLines;
use syntect::highlighting::{
    Color, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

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

const RULES: &[(&str, Option<u32>, FontStyle)] = &[
    (
        "keyword - keyword.operator, storage, constant.language, \
         punctuation.definition.list_item, punctuation.definition.list",
        Some(0xd38cf0),
        FontStyle::empty(),
    ),
    (
        "string, markup.inline.raw, markup.raw",
        Some(0xa5d68a),
        FontStyle::empty(),
    ),
    ("constant.numeric", Some(0xf5a35a), FontStyle::empty()),
    (
        "entity.name.function, support.function, variable.function, meta.mapping.key string, \
         entity.name.tag, entity.name.table, meta.object-literal.key, \
         markup.underline.link, string.other.link, meta.link.inline.description, \
         meta.link.reference.description",
        Some(0x7cb4ff),
        FontStyle::empty(),
    ),
    (
        "entity.name.type, entity.name.class, support.type, support.class, \
         entity.other.attribute-name",
        Some(0xe8c46a),
        FontStyle::empty(),
    ),
    ("comment", Some(0x7a7a82), FontStyle::ITALIC),
    ("markup.quote", Some(0x7a7a82), FontStyle::empty()),
    ("markup.heading", Some(0x7cb4ff), FontStyle::BOLD),
    ("markup.bold", None, FontStyle::BOLD),
    ("markup.italic", None, FontStyle::ITALIC),
];

fn rgb(c: u32) -> Color {
    Color {
        r: (c >> 16) as u8,
        g: (c >> 8) as u8,
        b: c as u8,
        a: 0xff,
    }
}

const INK_MARK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0,
};

fn theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| Theme {
        settings: ThemeSettings {
            foreground: Some(INK_MARK),
            ..ThemeSettings::default()
        },
        scopes: RULES
            .iter()
            .map(|&(scope, color, font_style)| ThemeItem {
                scope: ScopeSelectors::from_str(scope).expect("theme selector"),
                style: StyleModifier {
                    foreground: color.map(rgb),
                    background: None,
                    font_style: Some(font_style),
                },
            })
            .collect(),
        ..Theme::default()
    })
}

// syntect keeps each language's rules packed until a file of that language is highlighted.
fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

fn find<'a>(set: &'a SyntaxSet, name: &str, text: &str) -> Option<&'a SyntaxReference> {
    let extension = || {
        let (_, ext) = name.rsplit_once('.')?;
        set.find_syntax_by_extension(ext)
            .or_else(|| set.find_syntax_by_extension(&ext.to_lowercase()))
    };
    set.find_syntax_by_extension(name)
        .or_else(extension)
        .or_else(|| set.find_syntax_by_first_line(text.lines().next()?))
}

fn plain(text: &str) -> Vec<Vec<Span>> {
    vec![Vec::new(); text.lines().count()]
}

/// One list of spans per line of `text`; byte ranges exclude the line ending.
pub fn highlight(name: &str, text: &str) -> Vec<Vec<Span>> {
    if text.len() > PLAIN_ABOVE_BYTES {
        return plain(text);
    }
    let set = syntaxes();
    let Some(syntax) = find(set, name, text) else {
        return plain(text);
    };
    let mut lines = HighlightLines::new(syntax, theme());
    let mut out = Vec::new();
    for line in LinesWithEndings::from(text) {
        if line.len() > PLAIN_ABOVE_LINE {
            out.push(Vec::new());
            continue;
        }
        let Ok(regions) = lines.highlight_line(line, set) else {
            out.resize(text.lines().count(), Vec::new());
            break;
        };
        let end = line.trim_end_matches(['\n', '\r']).len();
        let mut spans: Vec<Span> = Vec::new();
        let mut at = 0;
        for (style, piece) in regions {
            let range = at..(at + piece.len()).min(end);
            at += piece.len();
            let ink = style.foreground == INK_MARK;
            if range.is_empty() || (ink && style.font_style.is_empty()) {
                continue;
            }
            let c = style.foreground;
            let span = Span {
                range,
                color: (!ink).then(|| u32::from_be_bytes([0, c.r, c.g, c.b])),
                bold: style.font_style.contains(FontStyle::BOLD),
                italic: style.font_style.contains(FontStyle::ITALIC),
            };
            match spans.last_mut() {
                Some(last)
                    if last.range.end == span.range.start
                        && (last.color, last.bold, last.italic)
                            == (span.color, span.bold, span.italic) =>
                {
                    last.range.end = span.range.end;
                }
                _ => spans.push(span),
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
        assert!(styled(line[1], &lines[1]).iter().any(|s| s.0 == "-"));
        assert!(
            styled(line[3], &lines[3])
                .iter()
                .any(|s| s.0.contains("quote"))
        );
    }
}
