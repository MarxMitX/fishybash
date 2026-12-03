//! Column widths in the terminal (Unicode-aware: CJK and emoji take 2 columns)
//! and a model of Readline's line wrapping.

use unicode_width::UnicodeWidthChar;

/// Number of terminal columns a character takes.
pub fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// Number of terminal columns `s` takes.
pub fn width(s: &str) -> usize {
    s.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// Longest prefix of `s` that fits into `max` columns, together with its width.
pub fn truncate(s: &str, max: usize) -> (&str, usize) {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        let w = c.width().unwrap_or(0);
        if used + w > max {
            return (&s[..i], used);
        }
        used += w;
    }
    (s, used)
}

/// Like `truncate`, but appends `…` if something was cut. Result ≤ `max` columns.
pub fn ellipsize(s: &str, max: usize) -> (String, usize) {
    let w = width(s);
    if w <= max {
        return (s.to_owned(), w);
    }
    if max == 0 {
        return (String::new(), 0);
    }
    let (t, tw) = truncate(s, max - 1);
    (format!("{t}…"), tw + 1)
}

/// Brings `s` to exactly `w` columns: cuts it or pads it with spaces.
pub fn fit(s: &str, w: usize) -> String {
    let (t, used) = truncate(s, w);
    let mut out = String::with_capacity(t.len() + (w - used));
    out.push_str(t);
    out.extend(std::iter::repeat_n(' ', w - used));
    out
}

/// Models how Readline displays `text` starting at column `col` and returns
/// (rows down, end column). Tabs jump to the next multiple of eight, control
/// characters appear as `^X`, a newline in the text starts a new row, wide
/// characters that no longer fit move to the next row, and an exactly filled
/// row puts the cursor at the start of the next one.
pub fn advance(mut col: usize, text: &str, cols: usize) -> (usize, usize) {
    let cols = cols.max(1);
    let mut down = 0;
    for c in text.chars() {
        let (w, wide) = match c {
            '\n' => {
                down += 1;
                col = 0;
                continue;
            }
            '\t' => ((col / 8 + 1) * 8 - col, false),
            c if c.is_control() => (2, false),
            c => {
                let w = c.width().unwrap_or(0);
                (w, w > 1)
            }
        };
        if wide && col + w > cols {
            down += 1;
            col = 0;
        }
        col += w;
        while col >= cols {
            down += 1;
            col -= cols;
        }
    }
    (down, col)
}

/// Wraps `text` into rows for display: the first row has room for `first`
/// columns, every further row for `cols`. `\n` in the text starts a new row.
pub fn wrap(text: &str, first: usize, cols: usize) -> Vec<String> {
    let cols = cols.max(1);
    let mut rows = vec![String::new()];
    let mut room = first;
    for c in text.chars() {
        if c == '\n' {
            rows.push(String::new());
            room = cols;
            continue;
        }
        let w = c.width().unwrap_or(0);
        if w > room {
            rows.push(String::new());
            room = cols;
        }
        rows.last_mut().expect("at least one row").push(c);
        room -= w.min(room);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_and_wide_chars() {
        assert_eq!(width("Desktop/"), 8);
        assert_eq!(width("日本"), 4);
        assert_eq!(width(""), 0);
    }

    #[test]
    fn truncate_never_splits_a_wide_char() {
        assert_eq!(truncate("日本語", 5), ("日本", 4));
        assert_eq!(truncate("abc", 10), ("abc", 3));
        assert_eq!(truncate("abc", 0), ("", 0));
    }

    #[test]
    fn ellipsize_marks_cuts() {
        assert_eq!(ellipsize("abcdef", 4), ("abc…".to_owned(), 4));
        assert_eq!(ellipsize("abc", 4), ("abc".to_owned(), 3));
    }

    #[test]
    fn fit_pads_and_cuts() {
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("abcdef", 3), "abc");
        assert_eq!(fit("日本語", 5), "日本 ");
    }

    #[test]
    fn advance_follows_readline_wrapping() {
        assert_eq!(advance(2, "abc", 80), (0, 5));
        assert_eq!(advance(78, "ab", 80), (1, 0), "exactly filled -> next row");
        assert_eq!(advance(78, "abc", 80), (1, 1));
        assert_eq!(advance(79, "日", 80), (1, 2), "wide character moves to the next row");
        assert_eq!(advance(3, "\t", 80), (0, 8));
        assert_eq!(advance(5, "a\nbc", 80), (1, 2));
        assert_eq!(advance(0, "\x01", 80), (0, 2), "^A");
    }

    #[test]
    fn wrap_uses_first_room_then_full_rows() {
        assert_eq!(wrap("abcdef", 2, 3), vec!["ab", "cde", "f"]);
        assert_eq!(wrap("ab\ncd", 10, 10), vec!["ab", "cd"]);
        assert_eq!(wrap("日本", 3, 4), vec!["日", "本"]);
    }
}
