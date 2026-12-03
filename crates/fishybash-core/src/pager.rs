//! The completion list below the input line: state, filter, layout and rendering.
//!
//! The selection mirrors Readline's `menu-complete` exactly: there are `n + 1`
//! positions, position 0 is the original text (nothing selected), position `k`
//! is entry `k - 1`. Readline inserts the text; the list only shows what is
//! currently selected.

use std::cell::Cell;

use crate::theme::{RESET, Role, Theme};
use crate::{fuzzy, width};

/// Space between two columns.
const GAP: &str = "  ";
/// Descriptions are shortened to this width so several columns fit.
const DESC_MAX: usize = 40;

/// An entry of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Candidate as Bash returned it (used by the filter).
    pub key: Vec<u8>,
    /// Display text ("Projects/" instead of "Desktop/Projects").
    pub display: String,
    /// Optional description ("list directory contents").
    pub desc: Option<String>,
    /// The entry's own color (SGR), e.g. from LS_COLORS.
    pub color: Option<String>,
    /// Text the fuzzy filter matches against (default: display text).
    pub match_text: Option<String>,
}

impl Entry {
    pub fn new(key: impl Into<Vec<u8>>, display: impl Into<String>) -> Self {
        Self { key: key.into(), display: display.into(), desc: None, color: None, match_text: None }
    }

    fn desc_width(&self) -> usize {
        self.desc.as_deref().map_or(0, |d| width::width(d).min(DESC_MAX) + 4) // "  (" + ")"
    }

    fn cell_width(&self) -> usize {
        width::width(&self.display) + self.desc_width()
    }
}

#[derive(Debug, Clone)]
pub struct Pager {
    entries: Vec<Entry>,
    /// Indices of the entries that pass the filter.
    visible: Vec<usize>,
    /// 0 = no selection, k = visible[k - 1]
    pos: usize,
    /// first visible row (scroll position)
    top: usize,
    /// typed part whose characters are highlighted in the entries
    pattern: String,
    /// widest visible cell (cached; only changes with the filter or the
    /// entries)
    widest: Cell<Option<usize>>,
}

/// Arrangement of the entries: column by column like `ls` and fish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub cols: usize,
    pub rows: usize,
    /// width of a column without the gap
    pub col_width: usize,
}

impl Pager {
    pub fn new(entries: Vec<Entry>) -> Self {
        let visible = (0..entries.len()).collect();
        Self { entries, visible, pos: 0, top: 0, pattern: String::new(), widest: Cell::new(None) }
    }

    /// Convenience constructor for entries without a separate key.
    pub fn from_names<S: Into<String>>(names: impl IntoIterator<Item = S>) -> Self {
        Self::new(
            names
                .into_iter()
                .map(|n| {
                    let n = n.into();
                    Entry::new(n.clone().into_bytes(), n)
                })
                .collect(),
        )
    }

    /// Number of visible entries.
    pub fn len(&self) -> usize {
        self.visible.len()
    }

    pub fn is_empty(&self) -> bool {
        self.visible.is_empty()
    }

    /// Sets the typed part whose characters are highlighted in the entries
    /// (for file names only the part after the last "/").
    pub fn set_pattern(&mut self, pattern: &str) {
        self.pattern = pattern.to_owned();
    }

    /// Candidate of the selected entry.
    pub fn selected_key(&self) -> Option<&[u8]> {
        let i = *self.visible.get(self.selected()?)?;
        Some(&self.entries[i].key)
    }

    /// Fuzzy filter like fish (see [`fuzzy::best`]): only entries of the best
    /// match kind remain. Resets the selection and highlights `pattern` in the
    /// entries.
    pub fn filter_fuzzy(&mut self, pattern: &str) {
        let items = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e.match_text.clone().unwrap_or_else(|| e.display.clone())));
        self.visible = fuzzy::best(items, pattern).into_iter().map(|(i, _)| i).collect();
        self.pattern = pattern.to_owned();
        self.reset_view();
    }

    /// Modify entries (e.g. add descriptions).
    pub fn entries_mut(&mut self) -> &mut [Entry] {
        self.widest.set(None);
        &mut self.entries
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// After a new filter: nothing selected, start at the top.
    fn reset_view(&mut self) {
        self.pos = 0;
        self.top = 0;
        self.widest.set(None);
    }

    /// Index (among the visible entries) of the selection, if any.
    pub fn selected(&self) -> Option<usize> {
        self.pos.checked_sub(1)
    }

    /// Only shows entries whose candidate starts with `prefix`. Resets the
    /// selection.
    pub fn filter(&mut self, prefix: &[u8], ignore_case: bool) {
        self.visible = (0..self.entries.len())
            .filter(|&i| {
                let key = &self.entries[i].key;
                key.len() >= prefix.len()
                    && if ignore_case {
                        key[..prefix.len()].eq_ignore_ascii_case(prefix)
                    } else {
                        key.starts_with(prefix)
                    }
            })
            .collect();
        self.reset_view();
    }

    /// Moves the selection by `count`, cycling through `n + 1` positions
    /// (exactly like Readline's `menu-complete` with the same `count`).
    pub fn step(&mut self, count: isize) {
        let size = self.visible.len() as isize + 1;
        self.pos = (self.pos as isize + count).rem_euclid(size) as usize;
    }

    pub fn layout(&self, screen_cols: usize) -> Layout {
        let usable = screen_cols.saturating_sub(1).max(1); // keep the last column free: no auto-wrap
        let widest = self.widest.get().unwrap_or_else(|| {
            let w = self.visible.iter().map(|&i| self.entries[i].cell_width()).max().unwrap_or(1).max(1);
            self.widest.set(Some(w));
            w
        });
        let col_width = widest.min(usable);
        let cols = ((usable + GAP.len()) / (col_width + GAP.len())).max(1);
        let rows = self.visible.len().div_ceil(cols);
        Layout { cols, rows, col_width }
    }

    /// Produces the list's lines (with escape sequences) for `screen_cols`
    /// columns and at most `max_rows` list rows. Keeps the selection visible
    /// (scrolls) and appends a status line if needed.
    pub fn render(&mut self, screen_cols: usize, max_rows: usize, theme: &Theme) -> Vec<String> {
        let lay = self.layout(screen_cols);
        if lay.rows == 0 {
            return Vec::new();
        }
        let visible = lay.rows.min(max_rows.max(1));
        if let Some(i) = self.selected() {
            let r = i % lay.rows;
            if r < self.top {
                self.top = r;
            }
            if r >= self.top + visible {
                self.top = r + 1 - visible;
            }
        }
        self.top = self.top.min(lay.rows - visible);

        let mut lines = Vec::with_capacity(visible + 1);
        for r in self.top..self.top + visible {
            let mut line = String::new();
            for c in 0..lay.cols {
                let i = c * lay.rows + r;
                let Some(&idx) = self.visible.get(i) else { break };
                if c > 0 {
                    line.push_str(GAP);
                }
                cell(
                    &mut line,
                    &self.entries[idx],
                    &self.pattern,
                    lay.col_width,
                    self.selected() == Some(i),
                    theme,
                );
            }
            lines.push(line.trim_end().to_owned());
        }

        if lay.rows > visible {
            let below = lay.rows - (self.top + visible);
            let text = if self.top == 0 {
                format!("…and {below} more row{}", if below == 1 { "" } else { "s" })
            } else {
                format!("rows {}–{} of {}", self.top + 1, self.top + visible, lay.rows)
            };
            lines.push(format!("{}{text}{RESET}", theme.sgr(Role::PagerProgress)));
        }
        lines
    }
}

/// One cell: display text (matched characters highlighted), optionally
/// "  (description)", padded to `w` columns.
///
/// Every segment gets its complete formatting and ends with RESET; for the
/// selection the selection style comes first so it spans all segments. The
/// padding stays unstyled: the selection is only as wide as its text.
fn cell(out: &mut String, e: &Entry, pattern: &str, w: usize, selected: bool, theme: &Theme) {
    let sel = if selected { theme.sgr(Role::PagerSelected) } else { "" };
    let segment = |out: &mut String, style: &str, text: &str| {
        if text.is_empty() {
            return;
        }
        if sel.is_empty() && style.is_empty() {
            out.push_str(text);
        } else {
            out.push_str(sel);
            out.push_str(style);
            out.push_str(text);
            out.push_str(RESET);
        }
    };

    let (display, mut used) = width::truncate(&e.display, w);
    let color = e.color.as_deref().unwrap_or("");
    let highlight = format!("{color}{}", theme.sgr(Role::PagerPrefix));
    let highlight = highlight.as_str();
    // emit matched characters (prefix, substring or subsequence) as runs
    let hits = fuzzy::find(display, pattern).map(|m| m.positions).unwrap_or_default();
    let mut run_start = 0;
    let mut run_hit = false;
    for (n, (i, _)) in display.char_indices().enumerate() {
        let hit = hits.binary_search(&n).is_ok();
        if hit != run_hit {
            segment(out, if run_hit { highlight } else { color }, &display[run_start..i]);
            run_start = i;
            run_hit = hit;
        }
    }
    segment(out, if run_hit { highlight } else { color }, &display[run_start..]);

    if let Some(desc) = &e.desc {
        let room = w.saturating_sub(used + 4).min(DESC_MAX);
        if room >= 3 {
            let (d, dw) = width::ellipsize(desc, room);
            segment(out, theme.sgr(Role::PagerDescription), &format!("  ({d})"));
            used += dw + 4;
        }
    }
    out.extend(std::iter::repeat_n(' ', w.saturating_sub(used)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn albums(n: usize) -> Pager {
        Pager::from_names((1..=n).map(|i| format!("Album-{i:03}/")))
    }

    fn plain(lines: &[String]) -> Vec<String> {
        // strip escape sequences so only the visible text remains
        lines
            .iter()
            .map(|l| {
                let mut out = String::new();
                let mut chars = l.chars();
                while let Some(c) = chars.next() {
                    if c == '\x1b' {
                        for d in chars.by_ref() {
                            if d.is_ascii_alphabetic() {
                                break;
                            }
                        }
                    } else {
                        out.push(c);
                    }
                }
                out.trim_end().to_owned()
            })
            .collect()
    }

    fn dirs() -> Pager {
        Pager::from_names(["Desktop/", "Documents/", "Downloads/", "Music/"])
    }

    #[test]
    fn small_list_fits_on_one_line() {
        let lines = plain(&dirs().render(80, 8, &Theme::default()));
        assert_eq!(lines, vec!["Desktop/    Documents/  Downloads/  Music/"]);
    }

    #[test]
    fn layout_is_column_major() {
        let p = albums(100);
        let lay = p.layout(80);
        assert_eq!(lay, Layout { cols: 6, rows: 17, col_width: 10 });
    }

    #[test]
    fn long_list_is_capped_with_status_line() {
        let mut p = albums(100);
        let lines = plain(&p.render(80, 8, &Theme::default()));
        assert_eq!(lines.len(), 9);
        assert!(lines[0].starts_with("Album-001/  Album-018/"));
        assert_eq!(lines[8], "…and 9 more rows");
    }

    #[test]
    fn selection_scrolls_into_view() {
        let mut p = albums(100);
        p.step(12); // Album-012
        let lines = plain(&p.render(80, 8, &Theme::default()));
        assert!(lines[0].starts_with("Album-005/"), "{lines:?}");
        assert!(lines[7].starts_with("Album-012/"), "{lines:?}");
        assert_eq!(lines[8], "rows 5–12 of 17");
    }

    #[test]
    fn selected_item_is_highlighted() {
        let mut p = Pager::from_names(["a/", "b/"]);
        p.step(2);
        let theme = Theme::default();
        let line = &p.render(80, 8, &theme)[0];
        assert!(line.contains(&format!("{}b/{RESET}", theme.sgr(Role::PagerSelected))), "{line:?}");
    }

    #[test]
    fn selection_does_not_cover_the_padding() {
        let mut p = Pager::from_names(["a-long-name/", "b/", "c/"]);
        p.step(2);
        let theme = Theme::default();
        let line = &p.render(80, 8, &theme)[0];
        let sel = theme.sgr(Role::PagerSelected);
        assert!(line.contains(&format!("{sel}b/{RESET}          ")), "{line:?}");
        assert_eq!(line.matches(sel).count(), 1, "{line:?}");
    }

    #[test]
    fn step_cycles_through_n_plus_one_positions_like_readline() {
        let mut p = Pager::from_names(["a", "b", "c"]);
        assert_eq!(p.selected(), None);
        p.step(1);
        assert_eq!(p.selected(), Some(0));
        p.step(3);
        assert_eq!(p.selected(), None); // back at the original text
        p.step(-1);
        assert_eq!(p.selected(), Some(2));
    }

    #[test]
    fn narrow_terminal_cuts_long_items() {
        let mut p = Pager::from_names(["a-very-long-folder-name/"]);
        let lines = plain(&p.render(12, 8, &Theme::default()));
        assert_eq!(lines, vec!["a-very-long"]);
    }

    #[test]
    fn filter_keeps_matching_keys_and_resets_selection() {
        let mut p = dirs();
        p.step(2);
        p.filter(b"Do", false);
        assert_eq!(p.len(), 2);
        assert_eq!(p.selected(), None);
        assert_eq!(plain(&p.render(80, 8, &Theme::default())), vec!["Documents/  Downloads/"]);
        p.filter(b"", false);
        assert_eq!(p.len(), 4, "filter relaxed again");
        p.filter(b"do", true);
        assert_eq!(p.len(), 2, "case-insensitive");
        p.filter(b"x", false);
        assert!(p.is_empty());
        assert!(p.render(80, 8, &Theme::default()).is_empty());
    }

    #[test]
    fn descriptions_are_shown_in_parentheses() {
        let mut p = Pager::from_names(["--all", "--almost-all"]);
        p.entries_mut()[0].desc = Some("do not ignore entries starting with .".into());
        p.entries_mut()[1].desc = Some("do not list implied . and ..".into());
        let theme = Theme::default();
        let raw = p.render(80, 8, &theme);
        let lines = plain(&raw);
        assert_eq!(
            lines,
            vec![
                "--all  (do not ignore entries starting with .)",
                "--almost-all  (do not list implied . and ..)"
            ]
        );
        assert!(raw[0].contains(theme.sgr(Role::PagerDescription)), "{raw:?}");
    }

    #[test]
    fn long_descriptions_are_shortened() {
        let mut p = Pager::from_names(["-x"]);
        p.entries_mut()[0].desc = Some("a very long description that does not fit into the column".into());
        let lines = plain(&p.render(30, 8, &Theme::default()));
        assert_eq!(lines, vec!["-x  (a very long descriptio…)"]); // exactly 29 columns
    }

    #[test]
    fn typed_prefix_is_highlighted() {
        let mut p = Pager::from_names(["Documents/", "Downloads/"]);
        p.set_pattern("Do");
        let theme = Theme::default();
        let line = &p.render(80, 8, &theme)[0];
        assert!(line.starts_with(&format!("{}Do{RESET}cuments/", theme.sgr(Role::PagerPrefix))), "{line:?}");
        assert_eq!(plain(&p.render(80, 8, &theme)), vec!["Documents/  Downloads/"]);
    }

    #[test]
    fn entry_color_is_applied() {
        let mut p = Pager::from_names(["Desktop/"]);
        p.entries_mut()[0].color = Some("\x1b[01;34m".into());
        let line = &p.render(80, 8, &Theme::default())[0];
        assert!(line.starts_with("\x1b[01;34mDesktop/"), "{line:?}");
    }

    #[test]
    fn fuzzy_filter_keeps_best_kind_and_highlights_hits() {
        let mut p = Pager::from_names(["Desktop/", "Documents/", "Downloads/", "Music/"]);
        p.filter_fuzzy("dwn");
        assert_eq!(p.len(), 1);
        let theme = Theme::default();
        let hl = theme.sgr(Role::PagerPrefix);
        let line = &p.render(80, 8, &theme)[0];
        assert!(line.starts_with(&format!("{hl}D{RESET}o{hl}wn{RESET}loads/")), "{line:?}");

        p.filter_fuzzy("o");
        assert_eq!(plain(&p.render(80, 8, &theme)), vec!["Desktop/    Documents/  Downloads/"]);
        p.step(2);
        assert_eq!(p.selected_key(), Some(&b"Documents/"[..]));
    }

    #[test]
    fn match_text_overrides_display_for_filtering() {
        let mut p = Pager::from_names(["--almost-all", "--all"]);
        for e in p.entries_mut() {
            e.match_text = Some(e.display.trim_start_matches('-').to_owned());
        }
        p.filter_fuzzy("alm");
        assert_eq!(p.len(), 1, "prefix of 'almost-all' after the dashes");
    }
}
