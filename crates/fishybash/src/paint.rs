//! Syntax highlighting of the input line.
//!
//! Readline has already drawn the line (uncolored). fishyBash writes the same
//! characters at the same positions again, with color. Readline's picture of
//! the line stays valid; Readline knows nothing about colors anyway.
//!
//! Safety net: painting only happens if fishyBash's model of the positions
//! (prompt width, wrapping, tabs, wide characters) ends exactly where Readline
//! has the cursor. Otherwise the line simply stays uncolored, e.g. with
//! unusual prompts.

use std::cell::RefCell;
use std::ffi::{CString, OsString};
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use fishybash_core::highlight::{self, Resolver, Span};
use fishybash_core::names;
use fishybash_core::theme::{RESET, Role, Theme};
use fishybash_core::width;

use crate::state::HighlightCache;
use crate::{ffi, process, rl, term};

/// Longer lines (e.g. large pastes) are not colored.
const MAX_LEN: usize = 4096;
/// At most this many entries of a directory are read.
const MAX_LISTING: usize = 4096;

/// Answers the lexer's questions with Bash's knowledge (cached).
struct BashResolver<'a> {
    cache: RefCell<&'a mut HighlightCache>,
    home: Option<PathBuf>,
}

impl Resolver for BashResolver<'_> {
    fn is_command(&self, name: &str) -> bool {
        if let Some(&known) = self.cache.borrow().commands.get(name) {
            return known;
        }
        let known = command_exists(name, self.home.as_deref());
        self.cache.borrow_mut().commands.insert(name.to_owned(), known);
        known
    }

    fn is_path(&self, word: &str) -> bool {
        if let Some(&known) = self.cache.borrow().paths.get(word) {
            return known;
        }
        let known = self.potential_path(word);
        self.cache.borrow_mut().paths.insert(word.to_owned(), known);
        known
    }
}

impl BashResolver<'_> {
    /// Does the path exist, or does an entry in the directory start like this
    /// (like fish, which underlines while typing)? Each directory is read only
    /// once per prompt, not on every key.
    fn potential_path(&self, word: &str) -> bool {
        let home = self.home.as_deref();
        if std::fs::symlink_metadata(names::expand_tilde(word.as_bytes(), home)).is_ok() {
            return true;
        }
        if word.ends_with('/') {
            return false;
        }
        let (dir, base) = match word.rfind('/') {
            Some(0) => ("/", &word[1..]),
            Some(i) => (&word[..i], &word[i + 1..]),
            None => (".", word),
        };
        let mut cache = self.cache.borrow_mut();
        let entries =
            cache.dirs.entry(names::expand_tilde(dir.as_bytes(), home)).or_insert_with_key(|d| list_dir(d));
        entries.iter().any(|name| name.as_bytes().starts_with(base.as_bytes()))
    }
}

/// Names in the directory (at most [`MAX_LISTING`]; none if it is unreadable).
fn list_dir(dir: &Path) -> Vec<OsString> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries.take(MAX_LISTING).flatten().map(|e| e.file_name()).collect()
}

/// Like `type`: alias, function, builtin or program in PATH (or path to an
/// executable file). Keywords are already recognized by the lexer.
fn command_exists(name: &str, home: Option<&Path>) -> bool {
    if name.is_empty() {
        return false;
    }
    if name.contains('/') {
        return process::is_executable(&names::expand_tilde(name.as_bytes(), home));
    }
    let Ok(c) = CString::new(name) else { return false };
    let ptr = c.as_ptr().cast_mut();
    // SAFETY: pure lookup functions of Bash; the string stays valid.
    let in_bash = unsafe {
        !ffi::find_alias(ptr).is_null()
            || !ffi::find_function(ptr).is_null()
            || !ffi::find_shell_builtin(ptr).is_null()
    };
    in_bash || process::find_in_path(name).is_some()
}

/// New column: 0 after moving to the next screen row if `full`; this is how
/// Readline wraps.
fn wrap(out: &mut Vec<u8>, col: usize, full: bool) -> usize {
    if full {
        out.extend_from_slice(b"\x1b[B\r");
        0
    } else {
        col
    }
}

fn style(span: &Span, theme: &Theme) -> String {
    let base = theme.sgr(span.role);
    if span.path { format!("{base}{}", theme.sgr(Role::ValidPath)) } else { base.to_owned() }
}

/// Repaints the input line in color (or nothing if it would not fit safely).
pub fn paint_input(out: &mut Vec<u8>, theme: &Theme, cache: &mut HighlightCache) {
    let line = rl::line();
    if line.is_empty() || line.len() > MAX_LEN || rl::searching() || rl::horizontal_scroll() {
        return;
    }
    let Ok(text) = std::str::from_utf8(line) else {
        return;
    };
    // Readline displays control characters (except tab and newline)
    // differently depending on the locale, so leave such lines uncolored.
    if text.chars().any(|c| c.is_control() && c != '\t' && c != '\n') {
        return;
    }
    let Some(before_cursor) = text.get(..rl::point()) else {
        return;
    };
    let (_, cols) = term::screen_size();
    let (_, vpos) = rl::visible_lines();

    // Where does the input start, and does our calculation end at the cursor?
    let (start_row, start_col) = width::advance(0, &rl::prompt_last_line(), cols);
    let (down, col) = width::advance(start_col, before_cursor, cols);
    if (start_row + down, col) != (vpos, rl::cursor_col()) {
        return;
    }

    let resolver = BashResolver { cache: RefCell::new(cache), home: process::home() };
    let spans = highlight::highlight(text, &resolver);
    let styles: Vec<String> = spans.iter().map(|s| style(s, theme)).collect();
    if styles.iter().all(String::is_empty) {
        return;
    }

    out.extend_from_slice(b"\x1b7");
    if vpos > start_row {
        let _ = write!(out, "\x1b[{}A", vpos - start_row);
    }
    let _ = write!(out, "\x1b[{}G", start_col + 1);

    let mut col = start_col;
    let mut si = 0;
    let mut current = "";
    let mut utf8 = [0u8; 4];
    for (i, ch) in text.char_indices() {
        if ch == '\n' {
            col = wrap(out, col, true);
            continue;
        }
        while si < spans.len() && spans[si].end <= i {
            si += 1;
        }
        let wanted = match spans.get(si) {
            Some(span) if span.start <= i => styles[si].as_str(),
            _ => "",
        };
        if wanted != current {
            out.extend_from_slice(RESET.as_bytes());
            out.extend_from_slice(wanted.as_bytes());
            current = wanted;
        }
        col = wrap(out, col, col >= cols);
        if ch == '\t' {
            // like Readline: spaces up to the next multiple of eight
            for _ in 0..(col / 8 + 1) * 8 - col {
                col = wrap(out, col, col >= cols);
                out.push(b' ');
                col += 1;
            }
            continue;
        }
        let w = width::char_width(ch);
        col = wrap(out, col, w > 1 && col + w > cols);
        out.extend_from_slice(ch.encode_utf8(&mut utf8).as_bytes());
        col += w;
    }
    out.extend_from_slice(RESET.as_bytes());
    out.extend_from_slice(b"\x1b8");
}
