//! Read access to Readline's state as safe functions.
//!
//! The returned slices point into Readline's memory. They are only valid
//! within the current callback and must not be kept across a call that lets
//! Readline change the buffer.

use std::ffi::CStr;

use crate::ffi;

/// The current input line (bytes, not necessarily UTF-8).
pub fn line() -> &'static [u8] {
    // SAFETY: rl_line_buffer is a buffer managed by Readline with at least
    // rl_end valid bytes; it is only read within a callback.
    unsafe {
        let p = ffi::rl_line_buffer;
        let n = ffi::rl_end;
        if p.is_null() || n <= 0 { &[] } else { std::slice::from_raw_parts(p.cast::<u8>(), n as usize) }
    }
}

pub fn point() -> usize {
    // SAFETY: plain read of a Readline variable.
    unsafe { ffi::rl_point.max(0) as usize }
}

pub fn end() -> usize {
    // SAFETY: as above.
    unsafe { ffi::rl_end.max(0) as usize }
}

/// The column where Readline last placed the cursor.
pub fn cursor_col() -> usize {
    // SAFETY: as above.
    unsafe { ffi::_rl_last_c_pos.max(0) as usize }
}

/// (last row of the input, row of the cursor), relative to the start of the prompt.
pub fn visible_lines() -> (usize, usize) {
    // SAFETY: as above.
    unsafe { (ffi::_rl_vis_botlin.max(0) as usize, ffi::_rl_last_v_pos.max(0) as usize) }
}

pub fn last_func() -> Option<ffi::CommandFn> {
    // SAFETY: as above.
    unsafe { ffi::rl_last_func }
}

pub fn filename_completion() -> bool {
    // SAFETY: as above.
    unsafe { ffi::rl_filename_completion_desired != 0 }
}

/// Is a history search running (Ctrl-R etc.)? Then no suggestions.
pub fn searching() -> bool {
    // SAFETY: as above.
    unsafe {
        ffi::rl_readline_state & (ffi::RL_STATE_ISEARCH | ffi::RL_STATE_NSEARCH | ffi::RL_STATE_SEARCH) != 0
    }
}

/// Is the redisplay part of Readline's reaction to a window resize (SIGWINCH)?
pub fn in_signal_handler() -> bool {
    // SAFETY: reading a Readline variable.
    unsafe { ffi::rl_readline_state & ffi::RL_STATE_SIGHANDLER != 0 }
}

/// Is Readline reading input for the prompt, and not e.g. for `read -e`,
/// which also uses Readline?
pub fn at_prompt() -> bool {
    // SAFETY: reading a Bash variable.
    unsafe { ffi::executing_builtin == 0 }
}

/// Value of a Readline variable ("on"/"off"/…).
pub fn variable(name: &CStr) -> Option<String> {
    // SAFETY: Readline returns a valid string or NULL.
    unsafe {
        let v = ffi::rl_variable_value(name.as_ptr());
        (!v.is_null()).then(|| CStr::from_ptr(v).to_string_lossy().into_owned())
    }
}

pub fn variable_on(name: &CStr) -> bool {
    variable(name).is_some_and(|v| v == "on")
}

/// The current (top) keymap, e.g. emacs or vi-insert.
pub fn keymap() -> ffi::Keymap {
    // SAFETY: plain Readline call.
    unsafe { ffi::rl_get_keymap() }
}

pub fn keymap_by_name(name: &CStr) -> ffi::Keymap {
    // SAFETY: name is NUL-terminated; returns NULL for an unknown name.
    unsafe { ffi::rl_get_keymap_by_name(name.as_ptr()) }
}

/// Characters Bash escapes with a backslash in unquoted file names.
pub fn filename_quote_chars() -> Vec<u8> {
    // SAFETY: NULL or a valid C string.
    unsafe {
        let p = ffi::rl_filename_quote_characters;
        if p.is_null() {
            b" \t\n\\\"'@<>=;|&()#$`?*[!:{~".to_vec()
        } else {
            CStr::from_ptr(p).to_bytes().to_vec()
        }
    }
}

/// The key sequence that triggered the currently running command.
pub fn executing_keyseq() -> &'static [u8] {
    // SAFETY: Readline keeps rl_key_sequence_length valid bytes in rl_executing_keyseq.
    unsafe {
        let p = ffi::rl_executing_keyseq;
        let n = ffi::rl_key_sequence_length;
        if p.is_null() || n <= 0 { &[] } else { std::slice::from_raw_parts(p.cast::<u8>(), n as usize) }
    }
}

/// History entries from newest to oldest.
pub fn history_newest_first() -> impl Iterator<Item = &'static [u8]> {
    // SAFETY: history_list() returns a NULL-terminated array of entries that
    // stay valid until the next change to the history.
    let (list, n) = unsafe { (ffi::history_list(), ffi::history_length.max(0) as usize) };
    let n = if list.is_null() { 0 } else { n };
    (0..n).rev().filter_map(move |i| {
        // SAFETY: i < history_length; entries and lines are valid or NULL.
        unsafe {
            let e = *list.add(i);
            if e.is_null() || (*e).line.is_null() {
                return None;
            }
            Some(CStr::from_ptr((*e).line).to_bytes())
        }
    })
}

/// The prompt currently displayed, with invisible parts between \001 and \002.
pub fn display_prompt() -> &'static [u8] {
    // SAFETY: NULL or a valid C string, only read within a callback.
    unsafe {
        let p = ffi::rl_display_prompt;
        if p.is_null() { &[] } else { CStr::from_ptr(p).to_bytes() }
    }
}

/// Visible text of the last prompt row (where the input starts).
/// Invisible parts (colors, `\[…\]` in Bash) are between \001 and \002.
pub fn prompt_last_line() -> String {
    let bytes = display_prompt();
    let last = bytes.iter().rposition(|&b| b == b'\n').map_or(bytes, |i| &bytes[i + 1..]);
    let mut visible = Vec::with_capacity(last.len());
    let mut hidden = false;
    for &b in last {
        match b {
            1 => hidden = true,
            2 => hidden = false,
            _ if !hidden => visible.push(b),
            _ => {}
        }
    }
    String::from_utf8_lossy(&visible).into_owned()
}

/// Horizontal scroll mode (the line does not wrap)?
pub fn horizontal_scroll() -> bool {
    // SAFETY: reading a Readline variable.
    unsafe { ffi::_rl_horizontal_scroll_mode != 0 }
}
