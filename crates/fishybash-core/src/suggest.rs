//! Sources of the grey suggestion: history and completions.

/// Finds the newest history entry that starts with `line` and is longer, and
/// returns the missing rest (the part shown in grey).
///
/// `history` must run from the newest to the oldest entry. Multi-line entries
/// (e.g. with `shopt -s lithist`) are allowed.
pub fn from_history<'a>(history: impl IntoIterator<Item = &'a [u8]>, line: &[u8]) -> Option<&'a [u8]> {
    if line.is_empty() {
        return None;
    }
    history.into_iter().find(|h| h.len() > line.len() && h.starts_with(line)).map(|h| &h[line.len()..])
}

/// By how much does the common prefix of all candidates (for a single
/// candidate: the candidate itself) extend the typed word?
///
/// `None` if `lcd` does not start with `word` at all (e.g. different case or
/// quoting) – then no suggestion is possible.
pub fn extension<'a>(word: &[u8], lcd: &'a [u8]) -> Option<&'a [u8]> {
    lcd.strip_prefix(word)
}

/// Escapes special characters with a backslash, as Bash does when completing
/// an unquoted file name ("My Doc" -> "My\ Doc").
pub fn escape(text: &[u8], specials: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &b in text {
        if specials.contains(&b) {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// Does the earlier suggestion `old` (for the line `old_line`) still apply to
/// the current line? If the user typed exactly the next characters of the
/// suggestion, the rest stays – without recomputing it.
pub fn carry_over<'a>(old_line: &[u8], old: &'a [u8], line: &[u8]) -> Option<&'a [u8]> {
    let typed = line.strip_prefix(old_line)?;
    let rest = old.strip_prefix(typed)?;
    (!rest.is_empty()).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hist<'a>(entries: &'a [&'a str]) -> impl Iterator<Item = &'a [u8]> {
        entries.iter().map(|s| s.as_bytes())
    }

    #[test]
    fn newest_matching_entry_wins() {
        let h = ["ls -la /etc", "echo hello-world", "echo first"];
        assert_eq!(from_history(hist(&h), b"echo "), Some(&b"hello-world"[..]));
    }

    #[test]
    fn no_suggestion_for_empty_line_or_exact_match() {
        let h = ["echo hello"];
        assert_eq!(from_history(hist(&h), b""), None);
        assert_eq!(from_history(hist(&h), b"echo hello"), None);
    }

    #[test]
    fn multiline_entries_are_suggested() {
        let h = ["for i in 1 2\ndo echo $i; done"];
        assert_eq!(from_history(hist(&h), b"for "), Some(&b"i in 1 2\ndo echo $i; done"[..]));
    }

    #[test]
    fn extension_of_common_prefix() {
        assert_eq!(extension(b"Music/A", b"Music/Album-"), Some(&b"lbum-"[..]));
        assert_eq!(extension(b"D", b"D"), Some(&b""[..]));
        assert_eq!(extension(b"d", b"Desktop"), None);
    }

    #[test]
    fn escape_like_bash() {
        assert_eq!(escape(b"My Doc(1)", b" ()"), b"My\\ Doc\\(1\\)".to_vec());
    }

    #[test]
    fn suggestion_carries_over_while_typing_along() {
        assert_eq!(carry_over(b"cd Mu", b"sic/", b"cd Mus"), Some(&b"ic/"[..]));
        assert_eq!(carry_over(b"cd Mu", b"sic/", b"cd Mux"), None);
        assert_eq!(carry_over(b"cd Mu", b"sic/", b"cd Music/"), None, "typed completely");
    }
}
