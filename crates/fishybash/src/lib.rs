//! fishyBash – fish-style autosuggestions and completion for Bash's native Readline.
//!
//! Loaded as a Bash builtin (usually via `eval "$(fishybash init bash)"`):
//!
//! ```bash
//! enable -f /path/to/libfishybash.so fishybash
//! ```
//!
//! Readline stays in charge of input, key bindings, history and inputrc.
//! fishyBash takes over the display (syntax colors, grey suggestion, completion
//! list) and the key logic of completion. Candidates come from Bash's
//! programmable completion (bash-completion).
//!
//! Structure:
//! * `hooks` – Readline calls into fishyBash (redisplay, match list, key input, …),
//! * `commands` / `keys` – fishyBash's Readline commands and their keys,
//! * `menu` – the completion list, `suggestion` – the grey suggestion,
//! * `render` / `paint` – drawing list/suggestion and syntax colors,
//! * `resize` – redrawing the prompt after the window was resized,
//! * `complete`, `describe`, `filecolors`, `atuin` – data sources,
//! * `ffi` / `rl` / `term` / `process` – Bash, Readline, terminal, environment.
//!
//! Robustness: every entry point from C is wrapped in `guard`. An internal
//! error disables fishyBash and restores Readline instead of killing the shell.

mod atuin;
mod builtin;
mod commands;
mod complete;
mod describe;
mod ffi;
mod filecolors;
mod hooks;
mod keys;
mod menu;
mod paint;
mod process;
mod render;
mod resize;
mod rl;
mod state;
mod suggestion;
mod term;

use std::ffi::{CStr, c_char, c_int};
use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};

use state::{Saved, SavedKey, try_with, with};

/// Readline settings fishyBash relies on.
const SETTINGS: &[(&CStr, &CStr)] = &[
    // ambiguous: show the list on the first TAB
    (c"show-all-if-ambiguous", c"on"),
    // the first TAB only inserts the common prefix, selects nothing yet
    (c"menu-complete-display-prefix", c"on"),
    // otherwise menu-complete stops at 100 matches ("Display all ...?")
    (c"completion-query-items", c"0"),
];

/// Runs `f` and catches a panic so it never unwinds into Bash/Readline.
/// After a panic fishyBash is disabled and Readline is restored.
pub(crate) fn guard<R>(fallback: R, f: impl FnOnce() -> R) -> R {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => {
            uninstall();
            term::write(hooks::SYNC_END); // in case we were in the middle of drawing
            term::flush();
            let _ = writeln!(
                std::io::stderr(),
                "\nfishybash: internal error – fishyBash has been disabled, the shell continues normally."
            );
            // Inside readline(): redraw the line on the new screen line.
            // SAFETY: reads Readline state and calls the default redisplay.
            unsafe {
                if ffi::rl_readline_state & ffi::RL_STATE_TERMPREPPED != 0 {
                    ffi::rl_on_new_line();
                    ffi::rl_redisplay();
                }
            }
            fallback
        }
    }
}

/// Installs fishyBash's hooks, settings and keys.
fn install() {
    if with(|s| s.active) {
        return;
    }
    // Scripts and `bash --noediting` have no Readline input: change nothing
    // (`fishybash` reports "inactive").
    // SAFETY: reads Bash variables.
    if unsafe { ffi::interactive_shell == 0 || ffi::no_line_editing != 0 } {
        return;
    }
    // https://no-color.org: no syntax colors (suggestion and list stay readable)
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        with(|s| s.opts.highlight = false);
    }
    let mut saved = Saved::default();
    // SAFETY: all accesses to Readline globals happen on Bash's only thread,
    // outside of a running Readline command.
    unsafe {
        if ffi::bash_readline_initialized == 0 {
            ffi::initialize_readline();
        }
        saved.redisplay = ffi::rl_redisplay_function;
        saved.display_matches = ffi::rl_completion_display_matches_hook;
        saved.startup = ffi::rl_startup_hook;
        saved.pre_input = ffi::rl_pre_input_hook;
        saved.getc = ffi::rl_getc_function;
        ffi::rl_redisplay_function = Some(hooks::redisplay);
        ffi::rl_completion_display_matches_hook = Some(hooks::display_matches);
        ffi::rl_startup_hook = Some(hooks::startup);
        ffi::rl_pre_input_hook = Some(hooks::pre_input);
        ffi::rl_getc_function = Some(hooks::getc);

        for (name, value) in SETTINGS {
            let old = ffi::rl_variable_value(name.as_ptr());
            if !old.is_null() {
                saved.variables.push((name, CStr::from_ptr(old).to_owned()));
            }
            ffi::rl_variable_bind(name.as_ptr(), value.as_ptr());
        }

        if !with(|s| std::mem::replace(&mut s.defuns_added, true)) {
            for c in keys::COMMANDS {
                ffi::rl_add_defun(c.name.as_ptr(), c.func, -1);
            }
        }
    }

    for &name in keys::KEYMAPS {
        let map = rl::keymap_by_name(name);
        if map.is_null() {
            continue;
        }
        for key in keys::KEYS.iter().filter(|k| k.maps.contains(&name)) {
            if let keys::Lookup::Prev(prev) = keys::lookup(key.seq, map) {
                keys::bind(key, map);
                saved.keys.push(SavedKey { map, key, prev });
            }
        }
        // Other sequences that accept the line (e.g. atuin's macros): clear
        // suggestion and list first.
        let ours = commands::accept_line as ffi::CommandFn;
        for (seq, original) in keys::find_bound(map, keys::ACCEPTING) {
            keys::swap_entry(map, &seq, original, ours);
            saved.accept_seqs.push((map, seq, original));
        }
    }

    with(|s| {
        s.saved = saved;
        s.active = true;
    });
}

/// Reverts everything [`install`] changed.
fn uninstall() {
    let saved = try_with(|s| {
        s.active = false;
        s.new_prompt();
        s.deco = state::Deco::default();
        std::mem::take(&mut s.saved)
    });
    let Some(saved) = saved else {
        // State not reachable: at least restore Readline's display.
        // SAFETY: as in install().
        unsafe {
            ffi::rl_redisplay_function = Some(ffi::rl_redisplay);
            ffi::rl_completion_display_matches_hook = None;
            ffi::rl_getc_function = Some(ffi::rl_getc);
        }
        return;
    };
    if saved.redisplay.is_none() && saved.keys.is_empty() {
        return; // was not installed
    }
    // SAFETY: as in install().
    unsafe {
        ffi::rl_redisplay_function = saved.redisplay.or(Some(ffi::rl_redisplay));
        ffi::rl_completion_display_matches_hook = saved.display_matches;
        ffi::rl_startup_hook = saved.startup;
        ffi::rl_pre_input_hook = saved.pre_input;
        ffi::rl_getc_function = saved.getc.or(Some(ffi::rl_getc));
        for (name, value) in &saved.variables {
            ffi::rl_variable_bind(name.as_ptr(), value.as_ptr());
        }
    }
    for key in &saved.keys {
        keys::restore(key);
    }
    let ours = commands::accept_line as ffi::CommandFn;
    for (map, seq, original) in &saved.accept_seqs {
        keys::swap_entry(*map, seq, ours, *original);
    }
}

// ---------- Entry points for Bash ----------

extern "C" fn fishybash_builtin(list: *mut ffi::WordList) -> c_int {
    guard(1, || builtin::run(list))
}

/// Looked up by `enable -f` via dlsym. Must be writable: Bash sets `flags`
/// and `handle` when loading.
#[unsafe(no_mangle)]
pub static mut fishybash_struct: ffi::Builtin = ffi::Builtin {
    name: c"fishybash".as_ptr(),
    function: Some(fishybash_builtin),
    flags: ffi::BUILTIN_ENABLED,
    long_doc: (&raw const builtin::DOC).cast(),
    short_doc: builtin::SYNOPSIS.as_ptr(),
    handle: std::ptr::null_mut(),
};

/// Called by Bash after `enable -f`; 0 = loading failed.
#[unsafe(no_mangle)]
pub extern "C" fn fishybash_builtin_load(_name: *mut c_char) -> c_int {
    guard(0, || {
        install();
        1
    })
}

/// Called by Bash on `enable -d fishybash`.
#[unsafe(no_mangle)]
pub extern "C" fn fishybash_builtin_unload(_name: *mut c_char) {
    guard((), uninstall)
}
