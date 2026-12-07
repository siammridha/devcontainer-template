use std::time::Duration;

use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Same,
    Add,
    Del,
}

/// One line of a whole-file diff; numbers count from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Added,
    Changed,
}

// The diff, the syntax colors and the change bars must all split lines at the same places.
pub fn one_ending(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    }
}

pub fn lines(old: Option<&str>, new: Option<&str>) -> Vec<Line> {
    let (old, new) = (old.unwrap_or(""), new.unwrap_or(""));
    // A huge rewrite could otherwise keep the diff running for a long time.
    let diff = TextDiff::configure()
        .timeout(Duration::from_secs(2))
        .diff_lines(old, new);
    let number = |i: Option<usize>| i.map(|i| i as u32 + 1);
    diff.iter_all_changes()
        .map(|change| Line {
            kind: match change.tag() {
                ChangeTag::Equal => Kind::Same,
                ChangeTag::Delete => Kind::Del,
                ChangeTag::Insert => Kind::Add,
            },
            old_no: number(change.old_index()),
            new_no: number(change.new_index()),
            text: change
                .value()
                .trim_end_matches('\n')
                .trim_end_matches('\r')
                .to_string(),
        })
        .collect()
}

pub fn side_by_side(lines: &[Line]) -> Vec<(Option<Line>, Option<Line>)> {
    let mut rows = Vec::new();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let flush = |rows: &mut Vec<_>, removed: &mut Vec<Line>, added: &mut Vec<Line>| {
        let n = removed.len().max(added.len());
        let mut left = removed.drain(..);
        let mut right = added.drain(..);
        for _ in 0..n {
            rows.push((left.next(), right.next()));
        }
    };
    for line in lines {
        match line.kind {
            Kind::Del => removed.push(line.clone()),
            Kind::Add => added.push(line.clone()),
            Kind::Same => {
                flush(&mut rows, &mut removed, &mut added);
                rows.push((Some(line.clone()), Some(line.clone())));
            }
        }
    }
    flush(&mut rows, &mut removed, &mut added);
    rows
}

pub fn marks(lines: &[Line]) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut pending = 0;
    for line in lines {
        match line.kind {
            Kind::Del => pending += 1,
            Kind::Add if pending > 0 => {
                pending -= 1;
                marks.push(Mark::Changed);
            }
            Kind::Add => marks.push(Mark::Added),
            Kind::Same => {
                pending = 0;
                marks.push(Mark::None);
            }
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lines: &[Line]) -> Vec<(Kind, Option<u32>, Option<u32>, &str)> {
        lines
            .iter()
            .map(|l| (l.kind, l.old_no, l.new_no, l.text.as_str()))
            .collect()
    }

    #[test]
    fn a_change_shows_the_whole_file_with_both_numbers() {
        let lines = lines(Some("a\nb\nc\n"), Some("a\nB\nc\nd\n"));
        assert_eq!(
            kinds(&lines),
            [
                (Kind::Same, Some(1), Some(1), "a"),
                (Kind::Del, Some(2), None, "b"),
                (Kind::Add, None, Some(2), "B"),
                (Kind::Same, Some(3), Some(3), "c"),
                (Kind::Add, None, Some(4), "d"),
            ]
        );
    }

    #[test]
    fn a_new_file_is_all_added_and_a_deleted_file_all_removed() {
        let added = lines(None, Some("x\r\ny"));
        assert_eq!(
            kinds(&added),
            [
                (Kind::Add, None, Some(1), "x"),
                (Kind::Add, None, Some(2), "y")
            ]
        );
        let removed = lines(Some("x\n"), None);
        assert_eq!(kinds(&removed), [(Kind::Del, Some(1), None, "x")]);
    }

    #[test]
    fn line_endings_are_made_the_same_before_diffing() {
        assert_eq!(one_ending("a\r\nb\rc\n".into()), "a\nb\nc\n");
        let lines = lines(Some(&one_ending("a\r\nb\r\n".into())), Some("a\nb\n"));
        assert!(lines.iter().all(|l| l.kind == Kind::Same));
    }

    #[test]
    fn identical_text_has_no_changes() {
        let lines = lines(Some("a\nb\n"), Some("a\nb\n"));
        assert!(lines.iter().all(|l| l.kind == Kind::Same));
        assert!(super::lines(None, None).is_empty());
    }

    #[test]
    fn side_by_side_pairs_removed_runs_with_the_added_runs_after_them() {
        let rows = side_by_side(&lines(Some("a\nb\nc\nz\n"), Some("a\nB\nz\nn\n")));
        fn text(l: &Option<Line>) -> Option<&str> {
            l.as_ref().map(|l| l.text.as_str())
        }
        let pairs: Vec<_> = rows.iter().map(|(l, r)| (text(l), text(r))).collect();
        assert_eq!(
            pairs,
            [
                (Some("a"), Some("a")),
                (Some("b"), Some("B")),
                (Some("c"), None),
                (Some("z"), Some("z")),
                (None, Some("n")),
            ]
        );
    }

    #[test]
    fn marks_tell_added_from_changed_lines_of_the_new_file() {
        let marks = marks(&lines(Some("a\nb\nc\n"), Some("a\nB\nX\nc\nd\n")));
        assert_eq!(
            marks,
            [
                Mark::None,
                Mark::Changed,
                Mark::Added,
                Mark::None,
                Mark::Added
            ]
        );
        assert_eq!(super::marks(&lines(None, Some("q"))), [Mark::Added]);
    }
}
