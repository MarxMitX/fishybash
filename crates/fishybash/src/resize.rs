//! Redrawing after the terminal window was resized (SIGWINCH).
//!
//! Without a custom redisplay function, Readline clears the input rows and
//! redraws only the last line of a multi-line prompt. With one (ours), it only
//! calls `rl_forced_update_display`, which prints the WHOLE prompt again at
//! the cursor: every resize event would leave another copy of the prompt's
//! upper lines on the screen. So fishyBash takes over:
//!
//! * `last` – like Readline without fishyBash: clear from the start of the last
//!   prompt line and redraw only that line. kitty's and Ghostty's shell
//!   integrations are built for this: they erase the prompt themselves and
//!   leave the upper lines to the shell's redraw of the last line.
//! * `full` – clear from the FIRST prompt line and redraw the whole prompt.
//!   Most terminals (VTE, Konsole, WezTerm, Alacritty, …) rewrap the screen
//!   on resize: a prompt line wider than the new window then takes several
//!   rows, which Readline does not know and leaves behind as garbage. The
//!   rows are computed for a terminal that rewraps; on one that does not
//!   (e.g. xterm), `last` is the better choice.
//! * `auto` – `full` in tmux (it rewraps); `last` if kitty's or Ghostty's
//!   shell integration marks the prompt, and in xterm; `full` otherwise.

use std::ffi::CStr;

use fishybash_core::width;

use crate::hooks::{SYNC_BEGIN, SYNC_END};
use crate::state::{Deco, ResizeRedraw, with};
use crate::{ffi, rl, term};

/// Clears the prompt and redraws it after a resize. Called from the
/// redisplay hook while Readline handles SIGWINCH; Readline has already
/// forgotten where the cursor was (`rl_on_new_line`), our last redisplay
/// knows.
pub fn redraw() {
    let (mode, last_vpos, last_cols) = with(|s| {
        s.deco = Deco::default();
        s.resizing = true;
        (s.opts.resize_redraw, s.last_vpos, s.last_cols)
    });
    let full = match mode {
        ResizeRedraw::Last => false,
        ResizeRedraw::Full => true,
        ResizeRedraw::Auto => auto_full(),
    };
    let (rows, cols) = term::screen_size();
    let full_up = if full { full_rows_up(last_vpos, last_cols, cols).filter(|&up| up < rows) } else { None };
    let up = full_up.unwrap_or(last_vpos);

    let mut out = SYNC_BEGIN.to_vec();
    out.push(b'\r');
    if up > 0 {
        out.extend_from_slice(format!("\x1b[{up}A").as_bytes());
    }
    // Clear to the end of the screen, but never with the cursor at the top
    // left corner: tmux then treats it as clearing the whole screen and first
    // scrolls everything into its history (`scroll-on-clear`), so each resize
    // would leave a copy of the prompt there. So: clear this row, the rest from
    // the next row (at the bottom edge `B` does nothing and `J` clears this
    // row once more), and come back.
    out.extend_from_slice(b"\x1b7\x1b[2K\x1b[B\x1b[J\x1b8");
    term::write(&out);
    // SAFETY: Readline functions; both call the redisplay hook again, which
    // takes the normal path while `resizing` is set.
    unsafe {
        if full_up.is_some() {
            ffi::rl_forced_update_display(); // the whole prompt
        } else {
            ffi::rl_redraw_prompt_last_line();
        }
    }
    with(|s| s.resizing = false);
    term::write(SYNC_END);
    term::flush();
}

/// `auto`: redraw the whole prompt? Not if the terminal erases the prompt
/// on resize itself – kitty and Ghostty do when their shell integration marks
/// the prompt (OSC 133) and expect Bash's behavior (only the last line is
/// redrawn) – nor in xterm, which does not rewrap. tmux rewraps and handles
/// the pane itself, whatever terminal it runs in.
fn auto_full() -> bool {
    let var = |name: &CStr| -> String {
        // SAFETY: NUL-terminated name; Bash returns NULL or a valid C string.
        unsafe {
            let p = ffi::get_string_value(name.as_ptr());
            if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
        }
    };
    if !var(c"TMUX").is_empty() {
        return true;
    }
    let term = var(c"TERM");
    let kitty = !var(c"KITTY_WINDOW_ID").is_empty() || term == "xterm-kitty";
    let ghostty = var(c"TERM_PROGRAM") == "ghostty" || term == "xterm-ghostty";
    let erases_prompt = (kitty || ghostty) && has_prompt_marks(rl::display_prompt());
    let xterm = !var(c"XTERM_VERSION").is_empty();
    !erases_prompt && !xterm
}

fn has_prompt_marks(prompt: &[u8]) -> bool {
    prompt.windows(6).any(|w| w == b"\x1b]133;")
}

/// Rows from the first prompt row up to the cursor after a rewrapping
/// terminal adapted the screen to `cols`. `None` if our model does not match
/// Readline's last layout (then the rows are not known reliably).
fn full_rows_up(last_vpos: usize, last_cols: usize, cols: usize) -> Option<usize> {
    if rl::horizontal_scroll() || last_cols == 0 {
        return None;
    }
    let input = String::from_utf8_lossy(rl::line().get(..rl::point())?);
    let layout = Layout::new(rl::display_prompt(), &input);
    (layout.rows_to_cursor(last_cols) == last_vpos)
        .then(|| layout.prefix_rows(cols) + layout.rows_to_cursor(cols))
}

/// What the terminal rewraps: the prompt lines before the last one, and the
/// last prompt line with the input up to the cursor.
struct Layout {
    /// Visible widths of the prompt lines before the last one.
    prefix: Vec<usize>,
    /// Last prompt line (visible part) + input up to the cursor.
    region: String,
}

impl Layout {
    fn new(prompt: &[u8], input_before_cursor: &str) -> Layout {
        let (prefix, last) = match prompt.iter().rposition(|&b| b == b'\n') {
            Some(i) => {
                let lines = prompt[..i].split(|&b| b == b'\n');
                (lines.map(|l| width::advance(0, &visible(l), usize::MAX).1).collect(), &prompt[i + 1..])
            }
            None => (Vec::new(), prompt),
        };
        Layout { prefix, region: visible(last) + input_before_cursor }
    }

    /// Rows the prompt lines before the last one take at width `cols`.
    fn prefix_rows(&self, cols: usize) -> usize {
        self.prefix.iter().map(|w| w.div_ceil(cols.max(1)).max(1)).sum()
    }

    /// Rows from the start of the last prompt line down to the cursor
    /// (Readline's `_rl_last_v_pos`).
    fn rows_to_cursor(&self, cols: usize) -> usize {
        width::advance(0, &self.region, cols).0
    }
}

/// The visible text of a prompt part: invisible parts (`\[…\]` in Bash) are
/// between \001 and \002.
fn visible(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut hidden = false;
    for &b in bytes {
        match b {
            1 => hidden = true,
            2 => hidden = false,
            _ if !hidden => out.push(b),
            _ => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARSHIP: &[u8] =
        b"\n\x01\x1b[1m\x02 main  ~  13:11 \x01\x1b[0m\x02\n\x01\x1b[32m\x02-> \x01\x1b[0m\x02";

    #[test]
    fn single_line_prompt() {
        let l = Layout::new(b"$ ", "echo");
        assert_eq!(l.prefix_rows(80), 0);
        assert_eq!(l.rows_to_cursor(80), 0);
        assert_eq!(l.rows_to_cursor(4), 1); // "$ ec|ho"
    }

    #[test]
    fn multi_line_prompt_rewraps() {
        let l = Layout::new(STARSHIP, "ls");
        // empty first line (add_newline) + " main  ~  13:11 " (16 columns)
        assert_eq!(l.prefix, vec![0, 16]);
        assert_eq!(l.prefix_rows(80), 2);
        assert_eq!(l.prefix_rows(10), 1 + 2);
        assert_eq!(l.prefix_rows(16), 2, "exactly filled row: no extra row");
        assert_eq!(l.rows_to_cursor(80), 0);
    }

    #[test]
    fn newline_in_input_starts_a_row() {
        let l = Layout::new(b"top\n$ ", "for x\ndo");
        assert_eq!(l.rows_to_cursor(80), 1);
        assert_eq!(l.prefix_rows(80), 1);
    }

    #[test]
    fn detects_semantic_prompt_marks() {
        assert!(has_prompt_marks(b"\x01\x1b]133;A\x07\x02$ "));
        assert!(!has_prompt_marks(STARSHIP));
    }
}
