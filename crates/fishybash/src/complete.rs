//! Generates candidates from Bash's completion without changing the line:
//! * as the second source for the grey suggestion (like fish),
//! * for fuzzy completion when Bash finds nothing for the typed prefix
//!   (`cd doc` -> `Documents/`, `cd dwn` -> `Downloads/`).
//!
//! This mirrors what Readline does in `rl_complete_internal` up to the point
//! where the match list exists: find the word start, set the defaults, call
//! Bash's completion (bash-completion), otherwise file names.

use std::ffi::{CStr, CString, c_char, c_int};

use fishybash_core::{fuzzy, names, suggest};

use crate::{ffi, process, rl};

/// Result of a completion.
struct Generated {
    /// The word as it appears in the line (up to the cut).
    word: Vec<u8>,
    /// As returned by Readline/Bash: with several matches `[0]` is the common
    /// prefix, with exactly one match `[0]` is the match.
    matches: Vec<Vec<u8>>,
    filenames: bool,
    quoting: bool,
    suppress_append: bool,
}

impl Generated {
    /// Only the candidates (without the common prefix).
    fn candidates(&self) -> &[Vec<u8>] {
        if self.matches.len() > 1 { &self.matches[1..] } else { &self.matches }
    }
}

/// Start of the word before the cursor, as Readline determines it, and
/// whether the word is quoted.
fn word_start() -> (usize, bool) {
    // SAFETY: a Readline function that moves rl_point; we restore it.
    unsafe {
        let end = ffi::rl_point;
        if end <= 0 {
            return (0, false);
        }
        let (mut found_quote, mut delimiter): (c_int, c_int) = (0, 0);
        let quote_char = ffi::_rl_find_completion_word(&raw mut found_quote, &raw mut delimiter);
        let start = ffi::rl_point.max(0) as usize;
        ffi::rl_point = end;
        (start, found_quote != 0 || quote_char != 0)
    }
}

/// Bash's completion for the word `[start, cut)`, as if the cursor were at
/// `cut` and the line ended there. The line is truncated briefly for this and
/// restored unchanged afterwards.
fn run_completion(start: usize, cut: usize) -> Option<Generated> {
    let line = rl::line();
    if start > cut || cut > line.len() {
        return None;
    }
    let word = line[start..cut].to_vec();
    let text = CString::new(word.clone()).ok()?;
    // SAFETY: runs on Bash's only thread; rl_line_buffer has at least
    // rl_end + 1 bytes, so truncating is safe, and everything is restored.
    unsafe {
        let (saved_end, saved_point) = (ffi::rl_end, ffi::rl_point);
        let buf = ffi::rl_line_buffer.cast::<u8>();
        let tail: Vec<u8> = std::slice::from_raw_parts(buf.add(cut), saved_end as usize - cut + 1).to_vec();
        *buf.add(cut) = 0;
        ffi::rl_end = cut as c_int;
        ffi::rl_point = cut as c_int;

        // like set_completion_defaults() in Readline
        ffi::rl_filename_completion_desired = 0;
        ffi::rl_filename_quoting_desired = 1;
        ffi::rl_completion_type = c_int::from(b'%');
        ffi::rl_completion_suppress_append = 0;
        ffi::rl_completion_suppress_quote = 0;
        ffi::rl_completion_append_character = c_int::from(b' ');
        ffi::rl_completion_invoking_key = c_int::from(b'\t');
        ffi::rl_completion_found_quote = 0;
        ffi::rl_completion_quote_character = 0;

        ffi::rl_readline_state |= ffi::RL_STATE_COMPLETING;
        let mut list = match ffi::rl_attempted_completion_function {
            Some(f) => f(text.as_ptr(), start as c_int, cut as c_int),
            None => std::ptr::null_mut(),
        };
        if list.is_null() && ffi::rl_attempted_completion_over == 0 {
            list = ffi::rl_completion_matches(text.as_ptr(), ffi::rl_filename_completion_function);
        }
        ffi::rl_attempted_completion_over = 0;
        ffi::rl_readline_state &= !ffi::RL_STATE_COMPLETING;

        std::ptr::copy_nonoverlapping(tail.as_ptr(), buf.add(cut), tail.len());
        ffi::rl_end = saved_end;
        ffi::rl_point = saved_point;

        Some(Generated {
            word,
            matches: take_matches(list),
            filenames: ffi::rl_filename_completion_desired != 0,
            quoting: ffi::rl_filename_quoting_desired != 0,
            suppress_append: ffi::rl_completion_suppress_append != 0,
        })
    }
}

/// Copies a match list allocated by Readline/Bash and frees it.
unsafe fn take_matches(list: *mut *mut c_char) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    if list.is_null() {
        return out;
    }
    // SAFETY: NULL-terminated array of malloc'ed strings, both now owned by us.
    unsafe {
        let mut i = 0;
        loop {
            let p = *list.add(i);
            if p.is_null() {
                break;
            }
            out.push(CStr::from_ptr(p).to_bytes().to_vec());
            libc::free(p.cast());
            i += 1;
        }
        libc::free(list.cast());
    }
    out
}

/// Suggestion from Bash's completion for the word at the end of the line:
/// the part by which the common prefix of all candidates extends the word
/// (with exactly one candidate the rest of it, directories with "/").
pub fn suggestion() -> Option<Vec<u8>> {
    let point = rl::point();
    if point == 0 || point != rl::end() {
        return None;
    }
    let (start, quoted) = word_start();
    if quoted {
        return None;
    }
    let g = run_completion(start, point)?;
    if g.matches.is_empty() {
        return None;
    }
    let unique = g.matches.len() == 1;
    let lcd = &g.matches[0];
    let mut suffix = suggest::extension(&g.word, lcd)?.to_vec();
    if g.filenames {
        suffix = suggest::escape(&suffix, &rl::filename_quote_chars());
        if unique && !lcd.ends_with(b"/") && names::is_dir(lcd, process::home().as_deref()) {
            suffix.push(b'/');
        }
    }
    (!suffix.is_empty()).then_some(suffix)
}

/// Result of the fuzzy completion.
pub struct Fuzzy {
    /// Start of the word in the line (`[start, rl_point)` gets replaced).
    pub start: usize,
    /// The typed word.
    pub word: Vec<u8>,
    /// This many bytes at the start of the word stay fixed (directory or dashes).
    pub keep: usize,
    /// Candidates of the best match kind, in Bash's order.
    pub candidates: Vec<Vec<u8>>,
    pub insert: Insertion,
}

/// How a chosen candidate is inserted into the line.
#[derive(Clone, Copy)]
pub struct Insertion {
    pub filenames: bool,
    pub quoting: bool,
    pub suppress_append: bool,
}

/// Text that replaces the word when `candidate` is accepted: file names with
/// Bash's quoting, directories with "/", otherwise with a trailing space
/// (unless the completion forbids it, e.g. for `--option=`).
pub fn insertion_text(candidate: &[u8], how: Insertion) -> Vec<u8> {
    let mut text = candidate.to_vec();
    if how.filenames && how.quoting {
        text = quote_filename(candidate).unwrap_or(text);
    }
    if how.filenames && names::is_dir(candidate, process::home().as_deref()) {
        if !text.ends_with(b"/") {
            text.push(b'/');
        }
    } else if !how.suppress_append {
        text.push(b' ');
    }
    text
}

fn quote_filename(candidate: &[u8]) -> Option<Vec<u8>> {
    let c = CString::new(candidate).ok()?;
    // SAFETY: Bash's quoting function returns a malloc'ed string (or NULL).
    unsafe {
        let f = ffi::rl_filename_quoting_function?;
        let mut quote: c_char = 0;
        let q = f(c.as_ptr().cast_mut(), ffi::SINGLE_MATCH, &raw mut quote);
        if q.is_null() {
            return None;
        }
        let out = CStr::from_ptr(q).to_bytes().to_vec();
        libc::free(q.cast());
        Some(out)
    }
}

/// Text the fuzzy pattern is matched against: the last path component for
/// file names, otherwise the candidate without the fixed dashes.
pub fn match_text(candidate: &[u8], keep_dashes: usize, filenames: bool) -> String {
    let text = String::from_utf8_lossy(candidate);
    if filenames {
        let trimmed = text.trim_end_matches('/');
        trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned()
    } else {
        text.get(keep_dashes..).unwrap_or(&text).to_owned()
    }
}

/// Fuzzy completion like fish: Bash is asked for all candidates in the same
/// context (same directory or options), which are then filtered fuzzily by
/// the typed rest.
pub fn fuzzy() -> Option<Fuzzy> {
    let point = rl::point();
    let (start, quoted) = word_start();
    if quoted || start > point {
        return None;
    }
    let word = rl::line().get(start..point)?.to_vec();
    // the directory part ("Music/") or leading dashes ("--") stay fixed
    let (keep, dashes) = match word.iter().rposition(|&b| b == b'/') {
        Some(i) => (i + 1, 0),
        None => {
            let d = word.iter().take_while(|&&b| b == b'-').count();
            (d, d)
        }
    };
    let pattern = String::from_utf8_lossy(&word[keep..]).into_owned();
    if pattern.is_empty() {
        return None;
    }
    let g = run_completion(start, start + keep)?;
    // sorted and deduplicated, as Readline does before displaying
    let mut sorted = g.candidates().to_vec();
    sorted.sort();
    sorted.dedup();
    let items = sorted.into_iter().map(|c| {
        let text = match_text(&c, dashes, g.filenames);
        (c, text)
    });
    let candidates: Vec<Vec<u8>> = fuzzy::best(items, &pattern).into_iter().map(|(c, _)| c).collect();
    (!candidates.is_empty()).then_some(Fuzzy {
        start,
        word,
        keep,
        candidates,
        insert: Insertion { filenames: g.filenames, quoting: g.quoting, suppress_append: g.suppress_append },
    })
}

/// Replaces `[start, rl_point)` with `text` (one undo step).
pub fn replace_word(start: usize, text: &[u8]) {
    let Ok(c) = CString::new(text) else { return };
    // SAFETY: Readline commands for editing the line; Readline copies the text.
    unsafe {
        ffi::rl_begin_undo_group();
        ffi::rl_delete_text(start as c_int, ffi::rl_point);
        ffi::rl_point = start as c_int;
        ffi::rl_insert_text(c.as_ptr());
        ffi::rl_end_undo_group();
    }
}
