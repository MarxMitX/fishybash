//! Drawing the grey suggestion and the selection list, bypassing Readline but
//! keeping Readline's picture of the line correct: afterwards the cursor is
//! always exactly where Readline expects it.
//!
//! Everything after the end of the input and all rows below belong to fishyBash.
//! The suggestion starts right at the end of the input and may wrap over
//! several rows (also for multi-line suggestions); the list follows below.

use std::io::Write as _;

use fishybash_core::theme::{RESET, Role};
use fishybash_core::width;

use crate::state::{Deco, State, with};
use crate::{rl, term};

/// IND: one row down, scrolling at the bottom edge; the column stays.
const IND: &[u8] = b"\x1bD";

/// Control characters would confuse the terminal. Newlines stay (multi-line
/// suggestions), tabs become spaces.
fn printable(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .map(|c| match c {
            '\n' => '\n',
            '\t' => ' ',
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

/// Draws suggestion and list according to the state and clears whatever from
/// last time no longer applies.
pub fn decorations(out: &mut Vec<u8>, s: &mut State) {
    let (rows, cols) = term::screen_size();
    let (botlin, vpos) = rl::visible_lines();
    let cpos = rl::cursor_col();
    let (point, end) = (rl::point(), rl::end());

    // Where does the input end? (rows below the cursor, column if reliably known)
    let (end_down, end_col) = if point >= end {
        (0, Some(cpos))
    } else {
        let tail = String::from_utf8_lossy(rl::line().get(point..end).unwrap_or_default());
        let (down, col) = width::advance(cpos, &tail, cols);
        if vpos + down == botlin {
            (down, Some(col))
        } else {
            // Our model differs from Readline's: don't touch the end row.
            (botlin.saturating_sub(vpos), None)
        }
    };

    let ghost: Vec<String> = match (&s.suggest.current, end_col) {
        (Some(sug), Some(col)) => width::wrap(&printable(sug), cols.saturating_sub(col).max(1), cols),
        _ => Vec::new(),
    };
    let ghost_below = ghost.len().saturating_sub(1);

    let menu_lines = match s.menu.as_mut() {
        Some(menu) => {
            // rows from the start of the prompt to the end of the suggestion
            let used = vpos + end_down + 1 + ghost_below;
            let cap = s.opts.max_rows.min(rows.saturating_sub(used + 1)).max(1);
            menu.pager.render(cols, cap, &s.theme)
        }
        None => Vec::new(),
    };

    let new_below = ghost_below + menu_lines.len();
    let clear_below = new_below > 0 || s.deco.below > 0;
    let touch_end_row = end_col.is_some() && (!ghost.is_empty() || s.deco.on_end_row);
    s.deco = Deco { on_end_row: !ghost.is_empty(), end_col: end_col.unwrap_or(0), below: new_below };
    if !clear_below && !touch_end_row {
        return;
    }

    let suggestion_style = s.theme.sgr(Role::Autosuggestion);
    if clear_below {
        // Reserve space and go back; nothing scrolls from here on, so saving
        // and restoring the cursor (DECSC/DECRC) is safe.
        let reserve = end_down + new_below.max(1);
        for _ in 0..reserve {
            out.extend_from_slice(IND);
        }
        let _ = write!(out, "\x1b[{reserve}A");
    }
    out.extend_from_slice(b"\x1b7");
    if end_down > 0 {
        let _ = write!(out, "\x1b[{end_down}B");
    }
    if let Some(col) = end_col {
        let _ = write!(out, "\x1b[{}G", col + 1);
        if touch_end_row {
            out.extend_from_slice(b"\x1b[K");
            if let Some(first) = ghost.first() {
                let _ = write!(out, "{suggestion_style}{first}{RESET}");
            }
        }
    }
    if clear_below {
        out.extend_from_slice(b"\x1b[B\r\x1b[J");
        let ghost_rows = ghost.iter().skip(1).map(|r| format!("{suggestion_style}{r}{RESET}"));
        for (i, row) in ghost_rows.chain(menu_lines).enumerate() {
            if i > 0 {
                out.extend_from_slice(b"\x1b[B\r");
            }
            out.extend_from_slice(row.as_bytes());
        }
    }
    out.extend_from_slice(b"\x1b8");
}

/// Removes suggestion and list from the screen (e.g. before a line is executed).
pub fn clear_extras() {
    with(|s| {
        s.suggest.current = None;
        s.menu = None;
        let mut out = Vec::new();
        decorations(&mut out, s);
        term::write(&out);
    });
    term::flush();
}
