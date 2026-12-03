//! Parsing colored terminal output (SGR sequences), e.g. from
//! `eza --color=always`: which formatting applies to which character?

/// Visible text of a line without any control sequences (colors, bold,
/// hyperlinks).
pub fn strip(line: &str) -> String {
    styled_chars(line).0
}

/// Splits a line into visible text and the formatting active for each
/// character (SGR sequences since the last reset, concatenated). Other control
/// sequences (e.g. hyperlinks) are skipped.
pub fn styled_chars(line: &str) -> (String, Vec<String>) {
    let mut plain = String::new();
    let mut styles = Vec::new();
    let mut current = String::new();
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '\x1b' {
            plain.push(c);
            styles.push(current.clone());
            continue;
        }
        match chars.peek().map(|&(_, n)| n) {
            Some('[') => {
                chars.next();
                let start = i;
                let mut end = line.len();
                let mut fin = ' ';
                for (j, d) in chars.by_ref() {
                    if d.is_ascii_alphabetic() || d == '~' {
                        end = j + 1;
                        fin = d;
                        break;
                    }
                }
                if fin == 'm' {
                    let seq = &line[start..end];
                    let params = &seq[2..seq.len() - 1];
                    if params.is_empty() || params.split(';').all(|p| p == "0" || p.is_empty()) {
                        current.clear();
                    } else {
                        current.push_str(seq);
                    }
                }
            }
            Some(']') => {
                // skip OSC (e.g. hyperlink) up to BEL or ESC \
                chars.next();
                while let Some((_, d)) = chars.next() {
                    if d == '\x07' {
                        break;
                    }
                    if d == '\x1b' && chars.peek().map(|&(_, n)| n) == Some('\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    (plain, styles)
}

/// Formatting that eza gives the name of `path`: looks for the line with
/// exactly this path (followed by " -> …" for symlinks) and takes the
/// formatting at the start of the last path component (eza colors the
/// directory before it).
pub fn eza_style(lines: &[(String, Vec<String>)], path: &str) -> Option<String> {
    let path = path.trim_end_matches('/');
    let base_start = path.rfind('/').map_or(0, |i| path[..=i].chars().count());
    lines
        .iter()
        .find(|(plain, _)| plain == path || plain.strip_prefix(path).is_some_and(|r| r.starts_with(" -> ")))
        .and_then(|(_, styles)| styles.get(base_start).cloned())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_per_character() {
        let (plain, styles) = styled_chars("\x1b[36mFolder/\x1b[1;34mSub\x1b[0m x");
        assert_eq!(plain, "Folder/Sub x");
        assert_eq!(styles[0], "\x1b[36m");
        assert_eq!(styles[7], "\x1b[36m\x1b[1;34m", "sequences are concatenated");
        assert_eq!(styles[11], "", "after reset");
    }

    #[test]
    fn hyperlinks_are_skipped() {
        let (plain, _) = styled_chars("\x1b]8;;file:///a\x1b\\\x1b[32ma\x1b[0m\x1b]8;;\x1b\\");
        assert_eq!(plain, "a");
    }

    #[test]
    fn style_of_names_in_eza_output() {
        let out = "\x1b[1;32ma.rs\x1b[0m\n\
                   \x1b[36mlink\x1b[0m \x1b[1;90m->\x1b[0m \x1b[1;32ma.rs\x1b[0m\n\
                   \x1b[36mFolder/\x1b[1;34mSub\x1b[0m\n\
                   notes.txt";
        let lines: Vec<_> = out.lines().map(styled_chars).collect();
        assert_eq!(eza_style(&lines, "a.rs").as_deref(), Some("\x1b[1;32m"));
        assert_eq!(eza_style(&lines, "link").as_deref(), Some("\x1b[36m"));
        assert_eq!(eza_style(&lines, "Folder/Sub/").as_deref(), Some("\x1b[36m\x1b[1;34m"));
        assert_eq!(eza_style(&lines, "notes.txt"), None, "uncolored");
        assert_eq!(eza_style(&lines, "missing"), None);
    }
}
