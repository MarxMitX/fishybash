//! The Readline commands of fishyBash.
//!
//! The interaction model follows fish:
//! * TAB: unique -> complete; ambiguous -> show the list, insert nothing;
//!   further TABs cycle through the same level. If Bash finds nothing, a
//!   fuzzy search runs.
//! * With the list open: typing filters, arrow keys navigate, Shift-TAB goes
//!   backwards, Enter accepts the selection without executing.
//! * Without a list: right arrow accepts the grey suggestion; all other keys
//!   behave as before (including bindings of other tools).

use std::ffi::{CString, c_int};

use crate::ffi::{self, CommandFn};
use crate::state::{Prev, with};
use crate::{complete, guard, menu, render, rl};

enum Mode {
    /// fishyBash inactive or Readline not reading the prompt: just pass through
    Off,
    Normal,
    Menu,
}

fn mode() -> Mode {
    with(|s| {
        if !s.active || !rl::at_prompt() {
            Mode::Off
        } else if s.menu.is_some() {
            Mode::Menu
        } else {
            Mode::Normal
        }
    })
}

/// Commands that keep an open list open.
pub fn is_menu_cmd(f: CommandFn) -> bool {
    [
        complete as CommandFn,
        complete_backward as CommandFn,
        up as CommandFn,
        down as CommandFn,
        left as CommandFn,
        right as CommandFn,
    ]
    .into_iter()
    .any(|g| std::ptr::fn_addr_eq(f, g))
}

/// Commands that filter an open list instead of closing it.
pub fn is_filter_cmd(f: CommandFn) -> bool {
    [ffi::rl_insert as CommandFn, ffi::rl_rubout as CommandFn].into_iter().any(|g| std::ptr::fn_addr_eq(f, g))
}

/// Pass on to the binding this key had before fishyBash (e.g. a macro from
/// atuin); otherwise `fallback`.
fn chain(count: c_int, key: c_int, fallback: Option<CommandFn>) -> c_int {
    enum Act {
        Call(CommandFn),
        Macro(CString),
        Nothing,
    }
    let seq = rl::executing_keyseq();
    let map = rl::keymap();
    let act = with(|s| {
        let saved = &s.saved;
        let prev = saved.keys.iter().find(|k| k.map == map && k.key.seq.to_bytes() == seq);
        let accept = saved.accept_seqs.iter().find(|(m, q, _)| *m == map && q == seq);
        match (prev.map(|k| &k.prev), accept) {
            (Some(Prev::Func(f)), _) => Act::Call(*f),
            (Some(Prev::Macro(m)), _) => Act::Macro(m.clone()),
            (_, Some(&(_, _, f))) => Act::Call(f),
            _ => fallback.map_or(Act::Nothing, Act::Call),
        }
    });
    // SAFETY: calls a Readline command, or hands a malloc'ed string to
    // Readline, which frees it after playing it back.
    unsafe {
        match act {
            Act::Call(f) => f(count, key),
            Act::Macro(m) => {
                ffi::rl_push_macro_input(libc::strdup(m.as_ptr()));
                0
            }
            Act::Nothing => 0,
        }
    }
}

/// TAB without an open list.
fn start_completion() {
    let before = (rl::line().to_vec(), rl::point());
    // SAFETY: force a rebuild, even if the last command was menu-complete.
    unsafe { ffi::rl_last_func = None };
    // unique: Readline inserts; ambiguous: the display hook opens the list
    menu::menu_complete(1);
    let nothing_found = !menu::is_open() && rl::line() == before.0.as_slice() && rl::point() == before.1;
    if nothing_found {
        // fuzzy: one match -> insert it directly, several -> our own list
        if let Some(fuzzy) = complete::fuzzy() {
            if let [only] = fuzzy.candidates.as_slice() {
                complete::replace_word(fuzzy.start, &complete::insertion_text(only, fuzzy.insert));
            } else {
                menu::open_fuzzy(fuzzy);
            }
        }
    }
}

pub extern "C" fn complete(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Off => chain(count, key, Some(ffi::rl_complete as CommandFn)),
        Mode::Menu => {
            menu::step(1);
            0
        }
        Mode::Normal => {
            start_completion();
            0
        }
    })
}

pub extern "C" fn complete_backward(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Off => chain(count, key, None),
        Mode::Menu => {
            menu::step(-1);
            0
        }
        Mode::Normal => {
            start_completion();
            0
        }
    })
}

pub extern "C" fn up(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Menu => {
            menu::step(-1);
            0
        }
        _ => chain(count, key, Some(ffi::rl_get_previous_history as CommandFn)),
    })
}

pub extern "C" fn down(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Menu => {
            menu::step(1);
            0
        }
        _ => chain(count, key, Some(ffi::rl_get_next_history as CommandFn)),
    })
}

pub extern "C" fn left(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Menu => {
            menu::step(-menu::rows());
            0
        }
        _ => chain(count, key, Some(ffi::rl_backward_char as CommandFn)),
    })
}

pub extern "C" fn right(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Menu => {
            menu::step(menu::rows());
            0
        }
        Mode::Normal if rl::point() == rl::end() => match with(|s| s.suggest.current.take()) {
            Some(text) => {
                let text = CString::new(text).unwrap_or_default();
                // SAFETY: Readline copies the text.
                unsafe { ffi::rl_insert_text(text.as_ptr()) }
            }
            None => chain(count, key, Some(ffi::rl_forward_char as CommandFn)),
        },
        _ => chain(count, key, Some(ffi::rl_forward_char as CommandFn)),
    })
}

/// Enter (and all other key sequences that finish a line).
pub extern "C" fn accept_line(count: c_int, key: c_int) -> c_int {
    guard(0, || match mode() {
        Mode::Off => chain(count, key, Some(ffi::rl_newline as CommandFn)),
        // like fish: with the list open, Enter only accepts the selection
        Mode::Menu if menu::accept_selection() => 0,
        _ => {
            render::clear_extras();
            chain(count, key, Some(ffi::rl_newline as CommandFn))
        }
    })
}
