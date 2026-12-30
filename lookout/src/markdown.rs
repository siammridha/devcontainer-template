use std::collections::HashMap;

use arborium::tree_sitter::{Node, Parser, Range};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    pub image: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<Run>,
        anchor: String,
    },
    Paragraph {
        runs: Vec<Run>,
        quote: usize,
    },
    Item {
        depth: usize,
        mark: Mark,
        runs: Vec<Run>,
        quote: usize,
    },
    Code {
        lang: Option<String>,
        text: String,
        quote: usize,
    },
    Table {
        header: Vec<Vec<Run>>,
        rows: Vec<Vec<Vec<Run>>>,
    },
    Rule,
    Html(String),
}

pub fn blocks(text: &str) -> Vec<Block> {
    // NSTextView takes a stray `\r` as a paragraph break.
    let text = &text.replace("\r\n", "\n");
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_md::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    if parser
        .set_language(&tree_sitter_md::INLINE_LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let mut refs = HashMap::new();
    collect_refs(text, tree.root_node(), &mut refs);
    let mut doc = Doc {
        src: text,
        parser,
        refs,
        out: Vec::new(),
    };
    doc.block(tree.root_node(), 0, 0);
    doc.out
}

pub fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

fn named(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

fn slice(src: &str, start: usize, end: usize) -> &str {
    src.get(start..end).unwrap_or("")
}

fn label_key(label: &str) -> String {
    let inner = label.strip_prefix('[').unwrap_or(label);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    inner
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn destination(text: &str) -> String {
    let inner = text.strip_prefix('<').unwrap_or(text);
    inner.strip_suffix('>').unwrap_or(inner).to_string()
}

fn collect_refs(src: &str, node: Node, refs: &mut HashMap<String, String>) {
    if node.kind() == "link_reference_definition" {
        let kids = named(node);
        let find = |kind| kids.iter().find(|k| k.kind() == kind);
        if let (Some(label), Some(dest)) = (find("link_label"), find("link_destination")) {
            let key = label_key(slice(src, label.start_byte(), label.end_byte()));
            refs.entry(key)
                .or_insert_with(|| destination(slice(src, dest.start_byte(), dest.end_byte())));
        }
        return;
    }
    for kid in named(node) {
        collect_refs(src, kid, refs);
    }
}

// Named kids are block continuations (`> `, list indents); the inline parse must skip them.
fn pieces(node: Node, end: usize) -> Vec<Range> {
    let mut range = node.range();
    let mut out = Vec::new();
    for kid in named(node) {
        if kid.start_byte() >= end {
            break;
        }
        if kid.start_byte() > range.start_byte {
            out.push(Range {
                end_byte: kid.start_byte(),
                end_point: kid.start_position(),
                ..range
            });
        }
        range.start_byte = kid.end_byte();
        range.start_point = kid.end_position();
    }
    if end < range.end_byte {
        range.end_point.column = range.end_point.column.saturating_sub(range.end_byte - end);
        range.end_byte = end;
    }
    if range.end_byte > range.start_byte {
        out.push(range);
    }
    out
}

fn piece_text(src: &str, pieces: &[Range], start: usize, end: usize) -> String {
    pieces
        .iter()
        .filter(|r| r.start_byte < end && r.end_byte > start)
        .map(|r| slice(src, r.start_byte.max(start), r.end_byte.min(end)))
        .collect()
}

struct Doc<'a> {
    src: &'a str,
    parser: Parser,
    refs: HashMap<String, String>,
    out: Vec<Block>,
}

impl Doc<'_> {
    fn block(&mut self, node: Node, depth: usize, quote: usize) {
        match node.kind() {
            "document" | "section" => {
                for kid in named(node) {
                    self.block(kid, depth, quote);
                }
            }
            "block_quote" => {
                for kid in named(node) {
                    self.block(kid, depth, quote + 1);
                }
            }
            "atx_heading" => {
                let level = named(node)
                    .first()
                    .and_then(|m| m.kind().strip_prefix("atx_h"))
                    .and_then(|k| k.chars().next())
                    .and_then(|c| c.to_digit(10))
                    .unwrap_or(1) as u8;
                let runs = node
                    .child_by_field_name("heading_content")
                    .map(|content| {
                        let end = self.without_closing_hashes(content);
                        self.inline(content, end)
                    })
                    .unwrap_or_default();
                self.heading(level, runs);
            }
            "setext_heading" => {
                let kids = named(node);
                let level = if kids.iter().any(|k| k.kind() == "setext_h2_underline") {
                    2
                } else {
                    1
                };
                let runs = kids
                    .iter()
                    .find(|k| k.kind() == "paragraph")
                    .map(|p| self.paragraph_runs(*p))
                    .unwrap_or_default();
                self.heading(level, runs);
            }
            "paragraph" => {
                let runs = self.paragraph_runs(node);
                self.out.push(Block::Paragraph { runs, quote });
            }
            "list" => self.list(node, depth, quote),
            "fenced_code_block" => {
                let kids = named(node);
                let lang = kids
                    .iter()
                    .find(|k| k.kind() == "info_string")
                    .and_then(|info| named(*info).into_iter().find(|k| k.kind() == "language"))
                    .map(|l| slice(self.src, l.start_byte(), l.end_byte()).to_string());
                let text = kids
                    .iter()
                    .find(|k| k.kind() == "code_fence_content")
                    .map(|c| self.text_without_kids(*c))
                    .unwrap_or_default();
                self.out.push(Block::Code {
                    lang,
                    text: text.trim_end_matches('\n').to_string(),
                    quote,
                });
            }
            "indented_code_block" => {
                let text = self.text_without_kids(node);
                let indent = text.len() - text.trim_start_matches(' ').len();
                self.out.push(Block::Code {
                    lang: None,
                    text: text[indent.min(4)..].trim_end_matches('\n').to_string(),
                    quote,
                });
            }
            "pipe_table" => {
                let mut header = Vec::new();
                let mut rows = Vec::new();
                for row in named(node) {
                    let cells: Vec<Vec<Run>> = named(row)
                        .into_iter()
                        .filter(|c| c.kind() == "pipe_table_cell")
                        .map(|c| self.inline(c, c.end_byte()))
                        .collect();
                    match row.kind() {
                        "pipe_table_header" => header = cells,
                        "pipe_table_row" => rows.push(cells),
                        _ => {}
                    }
                }
                self.out.push(Block::Table { header, rows });
            }
            "thematic_break" => self.out.push(Block::Rule),
            "html_block" => {
                let text = self.text_without_kids(node);
                self.out
                    .push(Block::Html(text.trim_end_matches('\n').to_string()));
            }
            _ => {}
        }
    }

    fn heading(&mut self, level: u8, runs: Vec<Run>) {
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        self.out.push(Block::Heading {
            level,
            anchor: anchor(&text),
            runs,
        });
    }

    fn list(&mut self, node: Node, depth: usize, quote: usize) {
        let mut number = None;
        for item in named(node).into_iter().filter(|k| k.kind() == "list_item") {
            let kids = named(item);
            let marker = kids
                .first()
                .filter(|m| m.kind().starts_with("list_marker_"));
            let ordered = marker
                .is_some_and(|m| matches!(m.kind(), "list_marker_dot" | "list_marker_parenthesis"));
            let next = match (ordered, number) {
                (false, _) => None,
                (true, Some(n)) => Some(n + 1),
                (true, None) => marker.map(|m| {
                    let digits = slice(self.src, m.start_byte(), m.end_byte());
                    digits
                        .trim_matches(|c: char| !c.is_ascii_digit())
                        .parse()
                        .unwrap_or(1)
                }),
            };
            number = next;
            let task = kids.iter().find_map(|k| match k.kind() {
                "task_list_marker_checked" => Some(true),
                "task_list_marker_unchecked" => Some(false),
                _ => None,
            });
            let mark = match (task, next) {
                (Some(done), _) => Mark::Task(done),
                (None, Some(n)) => Mark::Number(n),
                (None, None) => Mark::Bullet,
            };
            let mut body = kids.into_iter().filter(|k| {
                !k.kind().starts_with("list_marker_")
                    && !k.kind().starts_with("task_list_marker_")
                    && k.kind() != "block_continuation"
            });
            let first = body.next();
            let runs = first
                .filter(|f| f.kind() == "paragraph")
                .map(|p| self.paragraph_runs(p))
                .unwrap_or_default();
            self.out.push(Block::Item {
                depth,
                mark,
                runs,
                quote,
            });
            let rest = first
                .filter(|f| f.kind() != "paragraph")
                .into_iter()
                .chain(body);
            for kid in rest.collect::<Vec<_>>() {
                self.block(kid, depth + 1, quote);
            }
        }
    }

    fn paragraph_runs(&mut self, paragraph: Node) -> Vec<Run> {
        named(paragraph)
            .into_iter()
            .find(|k| k.kind() == "inline")
            .map(|i| self.inline(i, i.end_byte()))
            .unwrap_or_default()
    }

    fn without_closing_hashes(&self, content: Node) -> usize {
        let start = content.start_byte();
        let text = slice(self.src, start, content.end_byte()).trim_end();
        let open = text.trim_end_matches('#');
        if open.len() < text.len() && (open.is_empty() || open.ends_with([' ', '\t'])) {
            start + open.len()
        } else {
            start + text.len()
        }
    }

    fn text_without_kids(&self, node: Node) -> String {
        let pieces = pieces(node, node.end_byte());
        piece_text(self.src, &pieces, node.start_byte(), node.end_byte())
    }

    fn inline(&mut self, node: Node, end: usize) -> Vec<Run> {
        let pieces = pieces(node, end);
        if pieces.is_empty() {
            return Vec::new();
        }
        let tree = match self.parser.set_included_ranges(&pieces) {
            Ok(()) => self.parser.parse(self.src, None),
            Err(_) => None,
        };
        let walker = Inline {
            src: self.src,
            pieces: &pieces,
            refs: &self.refs,
        };
        let mut runs = Vec::new();
        match tree {
            Some(tree) => walker.walk(tree.root_node(), &Run::default(), &mut runs),
            None => push(
                &mut runs,
                &Run::default(),
                walker.text(node.start_byte(), end),
            ),
        }
        trim(runs)
    }
}

struct Inline<'a> {
    src: &'a str,
    pieces: &'a [Range],
    refs: &'a HashMap<String, String>,
}

impl Inline<'_> {
    fn text(&self, start: usize, end: usize) -> String {
        piece_text(self.src, self.pieces, start, end)
    }

    fn raw(&self, node: Node) -> String {
        self.text(node.start_byte(), node.end_byte())
    }

    fn walk(&self, node: Node, style: &Run, out: &mut Vec<Run>) {
        let mut at = node.start_byte();
        for kid in named(node) {
            push(out, style, soft_breaks(&self.text(at, kid.start_byte())));
            self.node(kid, style, out);
            at = kid.end_byte();
        }
        push(out, style, soft_breaks(&self.text(at, node.end_byte())));
    }

    fn node(&self, node: Node, style: &Run, out: &mut Vec<Run>) {
        let with = |f: fn(&mut Run)| {
            let mut s = style.clone();
            f(&mut s);
            s
        };
        match node.kind() {
            "emphasis_delimiter" | "code_span_delimiter" | "latex_span_delimiter" => {}
            "emphasis" => self.walk(node, &with(|s| s.italic = true), out),
            "strong_emphasis" => self.walk(node, &with(|s| s.bold = true), out),
            "strikethrough" => self.walk(node, &with(|s| s.strike = true), out),
            "code_span" => {
                let kids = named(node);
                let start = kids.first().map_or(node.start_byte(), |d| d.end_byte());
                let end = match kids.as_slice() {
                    [_, .., last] => last.start_byte(),
                    _ => node.end_byte(),
                };
                let code = self.text(start, end.max(start)).replace('\n', " ");
                let code = match code.strip_prefix(' ').and_then(|c| c.strip_suffix(' ')) {
                    Some(inner) if !inner.trim().is_empty() => inner.to_string(),
                    _ => code,
                };
                push(out, &with(|s| s.code = true), code);
            }
            "inline_link" => {
                let kids = named(node);
                let dest = kids
                    .iter()
                    .find(|k| k.kind() == "link_destination")
                    .map(|d| destination(&self.raw(*d)))
                    .unwrap_or_default();
                self.link_text(&kids, style, dest, out);
            }
            "full_reference_link" | "collapsed_reference_link" | "shortcut_link" => {
                let kids = named(node);
                let label = kids
                    .iter()
                    .find(|k| k.kind() == "link_label")
                    .or_else(|| kids.iter().find(|k| k.kind() == "link_text"))
                    .map(|l| label_key(&self.raw(*l)))
                    .unwrap_or_default();
                match self.refs.get(&label) {
                    Some(dest) => self.link_text(&kids, style, dest.clone(), out),
                    None => push(out, style, soft_breaks(&self.raw(node))),
                }
            }
            "image" => {
                let mut alt = Vec::new();
                if let Some(desc) = named(node)
                    .into_iter()
                    .find(|k| k.kind() == "image_description")
                {
                    self.walk(desc, &Run::default(), &mut alt);
                }
                let alt: String = alt.iter().map(|r| r.text.as_str()).collect();
                push(
                    out,
                    &with(|s| s.image = true),
                    format!("[image: {}]", alt.trim()),
                );
            }
            "uri_autolink" | "email_autolink" => {
                let text = destination(&self.raw(node));
                let link = if node.kind() == "email_autolink" {
                    format!("mailto:{text}")
                } else {
                    text.clone()
                };
                let mut s = style.clone();
                s.link = Some(link);
                push(out, &s, text);
            }
            "backslash_escape" => push(out, style, self.raw(node).chars().skip(1).collect()),
            "entity_reference" | "numeric_character_reference" => {
                push(out, style, entity(&self.raw(node)))
            }
            "hard_line_break" => push(out, style, "\n".into()),
            _ => push(out, style, soft_breaks(&self.raw(node))),
        }
    }

    fn link_text(&self, kids: &[Node], style: &Run, dest: String, out: &mut Vec<Run>) {
        let mut s = style.clone();
        s.link = Some(dest);
        if let Some(text) = kids.iter().find(|k| k.kind() == "link_text") {
            self.walk(*text, &s, out);
        }
    }
}

fn soft_breaks(text: &str) -> String {
    if !text.contains('\n') {
        return text.to_string();
    }
    text.split('\n')
        .enumerate()
        .map(|(i, line)| {
            let line = if i == 0 { line } else { line.trim_start() };
            line.trim_end_matches([' ', '\t'])
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn entity(raw: &str) -> String {
    let name = raw.trim_start_matches('&').trim_end_matches(';');
    let numeric = name
        .strip_prefix('#')
        .and_then(|n| match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => n.parse().ok(),
        });
    let named = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => None,
    };
    numeric
        .and_then(char::from_u32)
        .or(named)
        .map_or_else(|| raw.to_string(), String::from)
}

fn push(out: &mut Vec<Run>, style: &Run, text: String) {
    let text = match out.last() {
        Some(last) if last.text.ends_with('\n') => text.trim_start_matches([' ', '\t']).to_string(),
        _ => text,
    };
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut().filter(|last| same_style(last, style)) {
        last.text.push_str(&text);
        return;
    }
    out.push(Run {
        text,
        ..style.clone()
    });
}

fn same_style(a: &Run, b: &Run) -> bool {
    (a.bold, a.italic, a.strike, a.code, a.image, &a.link)
        == (b.bold, b.italic, b.strike, b.code, b.image, &b.link)
}

fn trim(mut runs: Vec<Run>) -> Vec<Run> {
    while let Some(first) = runs.first_mut().filter(|r| !r.code) {
        first.text = first.text.trim_start().to_string();
        if !first.text.is_empty() {
            break;
        }
        runs.remove(0);
    }
    while let Some(last) = runs.last_mut().filter(|r| !r.code) {
        last.text = last.text.trim_end().to_string();
        if !last.text.is_empty() {
            break;
        }
        runs.pop();
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Run {
        Run {
            text: text.into(),
            ..Run::default()
        }
    }

    fn plain(runs: &[Run]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn para(text: &str) -> Vec<Run> {
        match blocks(text).as_slice() {
            [Block::Paragraph { runs, .. }] => runs.clone(),
            other => panic!("not one paragraph: {other:?}"),
        }
    }

    #[test]
    fn headings_levels_and_anchor() {
        assert_eq!(
            blocks("## Hello, World!"),
            vec![Block::Heading {
                level: 2,
                runs: vec![run("Hello, World!")],
                anchor: "hello-world".into(),
            }]
        );
        assert_eq!(anchor("Hello, World!"), "hello-world");
        assert_eq!(anchor("snake_case and-dash"), "snake_case-and-dash");
        let levels: Vec<u8> = blocks("# a\n\n###### f ##\n\nSet\n===\n\nTwo\n---\n")
            .into_iter()
            .map(|b| match b {
                Block::Heading { level, runs, .. } => {
                    assert!(!plain(&runs).contains('#'));
                    level
                }
                other => panic!("not a heading: {other:?}"),
            })
            .collect();
        assert_eq!(levels, vec![1, 6, 1, 2]);
    }

    #[test]
    fn inline_styles() {
        let bold = Run {
            bold: true,
            ..run("b")
        };
        let italic = Run {
            italic: true,
            ..run("i")
        };
        let strike = Run {
            strike: true,
            ..run("s")
        };
        let both = Run {
            bold: true,
            italic: true,
            ..run("bi")
        };
        let code = Run {
            code: true,
            ..run("c")
        };
        assert_eq!(
            para("**b** *i* ~~s~~ ***bi*** `c`"),
            vec![
                bold,
                run(" "),
                italic,
                run(" "),
                strike,
                run(" "),
                both,
                run(" "),
                code
            ]
        );
        assert_eq!(plain(&para("one\ntwo")), "one two");
        assert_eq!(plain(&para("a\\*b &amp; c")), "a*b & c");
    }

    #[test]
    fn links_and_images() {
        assert_eq!(
            para("[a](x.md)"),
            vec![Run {
                link: Some("x.md".into()),
                ..run("a")
            }]
        );
        assert_eq!(
            para("![logo](l.png)"),
            vec![Run {
                image: true,
                ..run("[image: logo]")
            }]
        );
        let refs = blocks("see [r] and <https://w.x>\n\n[r]: http://r.x\n");
        let Block::Paragraph { runs, .. } = &refs[0] else {
            panic!("not a paragraph: {refs:?}");
        };
        let links: Vec<_> = runs.iter().filter_map(|r| r.link.clone()).collect();
        assert_eq!(links, vec!["http://r.x".to_string(), "https://w.x".into()]);
        assert_eq!(refs.len(), 1);
    }

    #[test]
    fn lists_nest_and_tasks() {
        let items: Vec<(usize, Mark, String)> = blocks("- a\n  - b\n- [x] c\n1. d")
            .into_iter()
            .map(|b| match b {
                Block::Item {
                    depth, mark, runs, ..
                } => (depth, mark, plain(&runs)),
                other => panic!("not an item: {other:?}"),
            })
            .collect();
        assert_eq!(
            items,
            vec![
                (0, Mark::Bullet, "a".into()),
                (1, Mark::Bullet, "b".into()),
                (0, Mark::Task(true), "c".into()),
                (0, Mark::Number(1), "d".into()),
            ]
        );
        let marks: Vec<Mark> = blocks("3. a\n4. b\n- [ ] c")
            .into_iter()
            .filter_map(|b| match b {
                Block::Item { mark, .. } => Some(mark),
                _ => None,
            })
            .collect();
        assert_eq!(
            marks,
            vec![Mark::Number(3), Mark::Number(4), Mark::Task(false)]
        );
    }

    #[test]
    fn quote_depth() {
        let quotes: Vec<(usize, String)> = blocks("> a\n> > b\n\nc")
            .into_iter()
            .map(|b| match b {
                Block::Paragraph { runs, quote } => (quote, plain(&runs)),
                other => panic!("not a paragraph: {other:?}"),
            })
            .collect();
        assert_eq!(
            quotes,
            vec![(1, "a".into()), (2, "b".into()), (0, "c".into())]
        );
        assert_eq!(
            blocks("> - x\n>   y"),
            vec![Block::Item {
                depth: 0,
                mark: Mark::Bullet,
                runs: vec![run("x y")],
                quote: 1,
            }]
        );
    }

    #[test]
    fn code_block_lang() {
        assert_eq!(
            blocks("```rust\nfn main() {}\n  x\n```\n\n```\nplain\n```"),
            vec![
                Block::Code {
                    lang: Some("rust".into()),
                    text: "fn main() {}\n  x".into(),
                    quote: 0,
                },
                Block::Code {
                    lang: None,
                    text: "plain".into(),
                    quote: 0,
                },
            ]
        );
        assert_eq!(
            blocks("> ```\n> y\n> ```"),
            vec![Block::Code {
                lang: None,
                text: "y".into(),
                quote: 1,
            }]
        );
        assert_eq!(
            blocks("    ind\n      two\n"),
            vec![Block::Code {
                lang: None,
                text: "ind\n  two".into(),
                quote: 0,
            }]
        );
    }

    #[test]
    fn table_header_and_rows() {
        let table = blocks("| A | B\\|c |\n|---|---|\n| 1 | **2** |\n| 3 | 4 |");
        let [Block::Table { header, rows }] = table.as_slice() else {
            panic!("not one table: {table:?}");
        };
        let texts = |cells: &Vec<Vec<Run>>| cells.iter().map(|c| plain(c)).collect::<Vec<_>>();
        assert_eq!(texts(header), vec!["A", "B|c"]);
        assert_eq!(
            rows.iter().map(texts).collect::<Vec<_>>(),
            vec![vec!["1", "2"], vec!["3", "4"]]
        );
        assert!(rows[0][1][0].bold);
    }

    #[test]
    fn rule_and_html() {
        assert_eq!(
            blocks("a\n\n---\n\n<div>hi</div>\n"),
            vec![
                Block::Paragraph {
                    runs: vec![run("a")],
                    quote: 0,
                },
                Block::Rule,
                Block::Html("<div>hi</div>".into()),
            ]
        );
    }

    #[test]
    fn empty_file_is_empty() {
        assert!(blocks("").is_empty());
        assert!(blocks("\n\n  \n").is_empty());
    }

    #[test]
    fn crlf_is_normalized() {
        assert_eq!(plain(&para("a\r\nb")), "a b");
        assert_eq!(
            blocks("```\r\nx\r\ny\r\n```"),
            vec![Block::Code {
                lang: None,
                text: "x\ny".into(),
                quote: 0,
            }]
        );
    }

    #[test]
    fn unclosed_fence_keeps_text() {
        assert_eq!(
            blocks("```rs\nfn a()"),
            vec![Block::Code {
                lang: Some("rs".into()),
                text: "fn a()".into(),
                quote: 0,
            }]
        );
    }
}
