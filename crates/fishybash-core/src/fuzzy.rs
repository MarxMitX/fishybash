//! Fuzzy matching as in fish: exact prefix first, then case-insensitive
//! prefix, then substring, then subsequence (`dwn` matches `Downloads`).

/// Kind of a match, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Prefix,
    PrefixNoCase,
    Substring,
    Subsequence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub kind: Kind,
    /// Character indices in `text` matched by the pattern (for highlighting).
    pub positions: Vec<usize>,
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Does `pattern` match `text`? Returns the best kind of match.
pub fn find(text: &str, pattern: &str) -> Option<Match> {
    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    if p.is_empty() {
        return Some(Match { kind: Kind::Prefix, positions: Vec::new() });
    }
    if p.len() > t.len() {
        return None;
    }
    let prefix = || (0..p.len()).collect::<Vec<_>>();
    if t.starts_with(&p) {
        return Some(Match { kind: Kind::Prefix, positions: prefix() });
    }
    let tl: Vec<char> = t.iter().map(|&c| fold(c)).collect();
    let pl: Vec<char> = p.iter().map(|&c| fold(c)).collect();
    if tl.starts_with(&pl) {
        return Some(Match { kind: Kind::PrefixNoCase, positions: prefix() });
    }
    if let Some(i) = tl.windows(pl.len()).position(|w| w == pl.as_slice()) {
        return Some(Match { kind: Kind::Substring, positions: (i..i + pl.len()).collect() });
    }
    let mut positions = Vec::with_capacity(pl.len());
    for (i, &c) in tl.iter().enumerate() {
        if positions.len() < pl.len() && c == pl[positions.len()] {
            positions.push(i);
        }
    }
    (positions.len() == pl.len()).then_some(Match { kind: Kind::Subsequence, positions })
}

/// Filters by `pattern` and, like fish, keeps only the matches of the best kind
/// present: if there are prefix matches, substring matches do not count. The
/// input order is preserved.
pub fn best<T>(items: impl IntoIterator<Item = (T, String)>, pattern: &str) -> Vec<(T, Match)> {
    let matched: Vec<(T, Match)> =
        items.into_iter().filter_map(|(item, text)| find(&text, pattern).map(|m| (item, m))).collect();
    let Some(best) = matched.iter().map(|(_, m)| m.kind).min() else {
        return matched;
    };
    matched.into_iter().filter(|(_, m)| m.kind == best).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_in_fish_order() {
        assert_eq!(find("Downloads", "Down").unwrap().kind, Kind::Prefix);
        assert_eq!(find("Downloads", "down").unwrap().kind, Kind::PrefixNoCase);
        assert_eq!(find("Documents", "ume").unwrap().kind, Kind::Substring);
        assert_eq!(find("Downloads", "dwn").unwrap().kind, Kind::Subsequence);
        assert_eq!(find("Desktop", "dwn"), None);
        assert_eq!(find("ab", "abc"), None);
    }

    #[test]
    fn positions_for_highlighting() {
        assert_eq!(find("Documents", "ume").unwrap().positions, vec![3, 4, 5]);
        assert_eq!(find("Downloads", "dwn").unwrap().positions, vec![0, 2, 3]);
        assert_eq!(find("Éclair", "éc").unwrap().positions, vec![0, 1], "case-insensitive Unicode");
    }

    #[test]
    fn only_the_best_kind_survives() {
        fn names(v: Vec<(&str, Match)>) -> Vec<&str> {
            v.into_iter().map(|(s, _)| s).collect()
        }
        let items = ["Desktop", "Documents", "Downloads", "Music"].map(|s| (s, s.to_owned()));
        assert_eq!(
            names(best(items.clone(), "do")),
            vec!["Documents", "Downloads"],
            "prefix beats substring"
        );
        assert_eq!(names(best(items.clone(), "o")), vec!["Desktop", "Documents", "Downloads"]);
        assert_eq!(names(best(items, "xyz")), Vec::<&str>::new());
    }
}
