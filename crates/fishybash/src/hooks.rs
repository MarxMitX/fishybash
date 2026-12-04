//! Hooks through which Readline calls fishyBash. They delegate to the modules.

use std::ffi::{CStr, c_char, c_int};

use crate::state::with;
use crate::{ffi, guard, menu, paint, render, resize, rl, suggestion, term};

/// Synchronized output (DEC 2026): Readline's uncolored line and fishyBash's
/// colors appear in one step, without flicker. Terminals without support
/// ignore the sequences.
pub const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
pub const SYNC_END: &[u8] = b"\x1b[?2026l";

/// Replaces Readline's redisplay: first draw the line as usual, then add
/// colors, the grey suggestion and the list.
pub extern "C" fn redisplay() {
    guard((), || {
        // Window resized: see `resize`.
        if rl::in_signal_handler() && !with(|s| s.resizing) {
            resize::redraw();
            return;
        }
        let (base, active) = with(|s| (s.saved.redisplay, s.active));
        let base = base
            .filter(|f| !std::ptr::fn_addr_eq(*f, redisplay as ffi::VoidFn))
            .unwrap_or(ffi::rl_redisplay as ffi::VoidFn);
        // In `read -e` and the like, Readline stays unchanged.
        let ours = active && rl::at_prompt();
        if ours {
            term::write(SYNC_BEGIN);
        }
        // SAFETY: Readline's original display function.
        unsafe { base() };
        // Where Readline left the cursor, for the next resize.
        let cols = term::screen_size().1;
        with(|s| (s.last_vpos, s.last_cols) = (rl::visible_lines().1, cols));

        if cfg!(debug_assertions) && with(|s| std::mem::take(&mut s.debug_panic)) {
            panic!("deliberate test panic (fishybash __panic)");
        }
        if !ours {
            return;
        }
        with(|s| {
            menu::update(s);
            suggestion::update(s);
            let mut out = Vec::new();
            if s.opts.highlight {
                paint::paint_input(&mut out, &s.theme, &mut s.highlight_cache);
            }
            render::decorations(&mut out, s);
            out.extend_from_slice(SYNC_END);
            term::write(&out);
        });
        term::flush();
    })
}

/// Typing pause after which pending suggestions are computed (the same as
/// Readline's default `keyboard-input-timeout`).
const IDLE_DELAY_MS: c_int = 100;

/// Readline needs the next key. If a suggestion is pending (atuin,
/// completion), wait briefly for input first; after a typing pause, compute
/// it and redraw. The key itself is always read by the previous
/// `rl_getc_function` (normally Readline's `rl_getc`), which also handles
/// signals and Bash's `TMOUT`.
///
/// Why not `rl_event_hook`, Readline's interface for idle work: with an event
/// hook set, Readline reads keys through `rl_gather_tyi` instead of
/// `rl_getc`. In some Bash builds (e.g. Bash 5.3 on Fedora 45) that function
/// only waits for input and never reads it, so the shell would no longer
/// react to keys. `rl_getc` works in every build.
pub extern "C" fn getc(stream: *mut libc::FILE) -> c_int {
    let (interrupted, base) = guard((false, None), || {
        let interrupted = wait_and_compute(stream);
        let base = with(|s| s.saved.getc).filter(|f| !std::ptr::fn_addr_eq(*f, getc as ffi::GetcFn));
        (interrupted, base)
    });
    // A signal (e.g. Ctrl-C) arrived while waiting: let Bash react to it, as
    // rl_getc does when its read is interrupted. Bash may longjmp back to the
    // prompt, so this happens outside `guard`, and this frame only holds
    // plain values that need no dropping.
    if interrupted {
        // SAFETY: Bash's own hook, called like Readline does in rl_getc.
        unsafe {
            if let Some(hook) = ffi::rl_signal_event_hook {
                hook();
            }
        }
    }
    let base = base.unwrap_or(ffi::rl_getc as ffi::GetcFn);
    // SAFETY: previous rl_getc_function (or Readline's default) with
    // Readline's own input stream.
    unsafe { base(stream) }
}

/// Waits up to [`IDLE_DELAY_MS`] for input if a suggestion is pending and
/// computes it if none arrives. `true` if the wait was interrupted by a
/// signal.
fn wait_and_compute(stream: *mut libc::FILE) -> bool {
    if !with(|s| s.active && s.suggest.pending) {
        return false;
    }
    // SAFETY: Readline's input stream, valid while readline() runs.
    let fd = unsafe { libc::fileno(stream) };
    let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    match unsafe { libc::poll(&raw mut pfd, 1, IDLE_DELAY_MS) } {
        // typing pause: compute now
        0 => {
            if suggestion::compute_pending() {
                redisplay();
            }
            false
        }
        // a key is waiting: read it first, the suggestion stays pending
        1.. => false,
        _ => std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted,
    }
}

/// Readline wants to display a match list: take it over as our list; it is
/// drawn in the redisplay.
pub extern "C" fn display_matches(matches: *mut *mut c_char, num: c_int, _max_len: c_int) {
    guard((), || {
        let get = |i: usize| -> Vec<u8> {
            // SAFETY: matches[0..=num] are valid C strings (matches[0] is the
            // common prefix of all candidates).
            unsafe {
                let p = *matches.add(i);
                if p.is_null() { Vec::new() } else { CStr::from_ptr(p).to_bytes().to_vec() }
            }
        };
        let keys = (1..=num.max(0) as usize).map(get).collect();
        menu::open_from_readline(get(0), keys, rl::filename_completion());
    })
}

/// New readline() call, BEFORE the prompt is first drawn.
///
/// After Ctrl-C, Readline has written `^C` at the cursor position (= start
/// of the grey suggestion) and Bash has started a new line. Erase the rest of
/// the suggestion on the line above; leftovers below it (wrap, list) are
/// cleared by [`pre_input`] after the prompt.
pub extern "C" fn startup() -> c_int {
    guard(0, || {
        let (deco, old) = with(|s| {
            let deco = std::mem::take(&mut s.deco);
            s.new_prompt();
            s.residue = deco.on_end_row || deco.below > 0;
            (deco, s.saved.startup)
        });
        // SAFETY: reads Bash/Readline variables.
        let (interrupted, echo) = unsafe {
            (ffi::last_command_exit_value == 130, ffi::_rl_echoctl != 0 && ffi::_rl_echo_control_chars != 0)
        };
        if deco.on_end_row && interrupted {
            let col = deco.end_col + if echo { 2 } else { 0 };
            term::write(format!("\x1b[A\x1b[{}G\x1b[K\x1b[B\r", col + 1).as_bytes());
            term::flush();
        }
        // SAFETY: previously installed hook.
        old.map_or(0, |f| unsafe { f() })
    })
}

/// AFTER the prompt: erase leftovers behind the cursor.
pub extern "C" fn pre_input() -> c_int {
    guard(0, || {
        let (residue, old) = with(|s| (std::mem::take(&mut s.residue), s.saved.pre_input));
        if residue {
            term::write(b"\x1b[J");
            term::flush();
        }
        // SAFETY: previously installed hook.
        old.map_or(0, |f| unsafe { f() })
    })
}
