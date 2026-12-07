pub const TAB: usize = 4;

/// A place between characters: a row and a column on screen, after tabs are expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

fn columns(line: &str) -> impl Iterator<Item = (usize, usize, usize, char)> + '_ {
    let mut col = 0;
    line.char_indices().map(move |(byte, c)| {
        let width = if c == '\t' { TAB - col % TAB } else { 1 };
        let start = col;
        col += width;
        (byte, start, width, c)
    })
}

pub fn display_width(line: &str) -> usize {
    columns(line)
        .last()
        .map_or(0, |(_, start, width, _)| start + width)
}

pub fn widest<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    lines.map(display_width).max().unwrap_or(0)
}

pub fn snap(line: &str, col: usize) -> usize {
    for (_, start, width, _) in columns(line) {
        if col < start + width {
            return if (col - start) * 2 < width {
                start
            } else {
                start + width
            };
        }
    }
    display_width(line)
}

fn byte_at(line: &str, col: usize) -> usize {
    columns(line)
        .find(|&(_, start, _, _)| start >= col)
        .map_or(line.len(), |(byte, ..)| byte)
}

/// `rows` holds the rows from the selection's first row on; `None` is a hatched half.
pub fn selected(rows: &[Option<&str>], a: Pos, b: Pos) -> String {
    let (start, end) = (a.min(b), a.max(b));
    if start == end {
        return format!("{}\n", rows.first().copied().flatten().unwrap_or(""));
    }
    let mut parts = Vec::new();
    for (row, line) in (start.row..=end.row).zip(rows) {
        let Some(line) = line else {
            continue;
        };
        let from = if row == start.row {
            byte_at(line, start.col)
        } else {
            0
        };
        let to = if row == end.row {
            byte_at(line, end.col)
        } else {
            line.len()
        };
        parts.push(&line[from..to.max(from)]);
    }
    parts.join("\n")
}

/// The columns to paint on `row`; one column past the line's end shows that the selection goes on.
pub fn row_span(a: Pos, b: Pos, row: usize, width: usize) -> Option<(usize, usize)> {
    let (start, end) = (a.min(b), a.max(b));
    if row < start.row || row > end.row {
        return None;
    }
    let from = if row == start.row { start.col } else { 0 };
    let to = if row == end.row { end.col } else { width + 1 };
    (from < to).then_some((from, to))
}

pub fn word(line: &str, col: usize) -> (usize, usize) {
    let cells: Vec<_> = columns(line).collect();
    let Some(at) = cells
        .iter()
        .position(|&(_, start, width, _)| col < start + width)
        .or(cells.len().checked_sub(1))
    else {
        return (col, col);
    };
    let is_word = |i: usize| cells[i].3.is_alphanumeric() || cells[i].3 == '_';
    if !is_word(at) {
        return (cells[at].1, cells[at].1 + cells[at].2);
    }
    let first = (0..at)
        .rev()
        .take_while(|&i| is_word(i))
        .last()
        .unwrap_or(at);
    let last = (at..cells.len())
        .take_while(|&i| is_word(i))
        .last()
        .unwrap_or(at);
    (cells[first].1, cells[last].1 + cells[last].2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(row: usize, col: usize) -> Pos {
        Pos { row, col }
    }

    #[test]
    fn tabs_count_to_the_next_stop_of_four() {
        assert_eq!(display_width("ab"), 2);
        assert_eq!(display_width("\tx"), 5);
        assert_eq!(display_width("ab\tc"), 5);
        assert_eq!(widest(["a", "\t\t", "abc"].into_iter()), 8);
    }

    #[test]
    fn a_column_snaps_to_the_nearest_character_edge() {
        assert_eq!(snap("abc", 2), 2);
        assert_eq!(snap("abc", 9), 3);
        assert_eq!(snap("\tx", 1), 0);
        assert_eq!(snap("\tx", 3), 4);
        assert_eq!(snap("", 5), 0);
    }

    #[test]
    fn a_selection_inside_one_line_copies_that_part() {
        assert_eq!(
            selected(&[Some("hello world")], pos(0, 6), pos(0, 11)),
            "world"
        );
        assert_eq!(selected(&[Some("\tab")], pos(3, 4), pos(3, 5)), "a");
    }

    #[test]
    fn a_selection_over_lines_joins_them_and_skips_empty_halves() {
        let rows = [Some("one"), None, Some("two"), Some("three")];
        assert_eq!(selected(&rows, pos(0, 1), pos(3, 2)), "ne\ntwo\nth");
    }

    #[test]
    fn an_empty_selection_copies_the_whole_line_as_vscode_does() {
        assert_eq!(
            selected(&[Some("let x = 1;")], pos(0, 3), pos(0, 3)),
            "let x = 1;\n"
        );
    }

    #[test]
    fn each_row_highlights_its_part_and_runs_past_the_end_when_the_selection_goes_on() {
        let (a, b) = (pos(1, 2), pos(3, 1));
        assert_eq!(row_span(a, b, 0, 5), None);
        assert_eq!(row_span(b, a, 1, 5), Some((2, 6)));
        assert_eq!(row_span(a, b, 2, 0), Some((0, 1)));
        assert_eq!(row_span(a, b, 3, 5), Some((0, 1)));
        assert_eq!(row_span(pos(0, 1), pos(0, 3), 0, 5), Some((1, 3)));
        assert_eq!(row_span(pos(0, 1), pos(0, 1), 0, 5), None);
    }

    #[test]
    fn a_double_click_takes_the_word_or_the_one_character() {
        assert_eq!(word("let foo_bar = 1;", 6), (4, 11));
        assert_eq!(word("let foo_bar = 1;", 12), (12, 13));
        assert_eq!(word("a\tb", 1), (1, 4));
        assert_eq!(word("abc", 3), (0, 3));
        assert_eq!(word("", 0), (0, 0));
    }
}
