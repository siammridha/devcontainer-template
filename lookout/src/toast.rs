/// Characters of 11 pt SF Mono that fit on one line of a toast.
const CHARS_PER_LINE: usize = 46;

/// More than two lines, or long enough to wrap past two at the toast's width.
pub fn needs_more(detail: &str) -> bool {
    detail
        .lines()
        .map(|line| line.chars().count().div_ceil(CHARS_PER_LINE).max(1))
        .sum::<usize>()
        > 2
}

/// "Pushed 1 commit", "Pulled 3 commits".
pub fn commits(verb: &str, count: u32) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{verb} {count} commit{s}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_short_lines_need_no_more_button() {
        assert!(!needs_more("error: rejected\nhint: pull first"));
    }

    #[test]
    fn a_third_line_needs_the_more_button() {
        assert!(needs_more("a\nb\nc"));
    }

    #[test]
    fn one_long_line_that_wraps_past_two_lines_needs_the_more_button() {
        assert!(needs_more(&"x".repeat(100)));
    }

    #[test]
    fn commit_counts_read_naturally() {
        assert_eq!(commits("Pushed", 1), "Pushed 1 commit");
        assert_eq!(commits("Pulled", 3), "Pulled 3 commits");
    }
}
