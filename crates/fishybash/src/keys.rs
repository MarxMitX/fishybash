//! Readline commands of fishyBash, their key bindings in the keymaps, and
//! saving/restoring previous bindings.

use std::ffi::{CStr, c_char, c_int, c_void};

use crate::commands as cmd;
use crate::ffi::{self, CommandFn, Keymap};
use crate::state::{Prev, SavedKey};

pub const EMACS: &CStr = c"emacs";
pub const VI_INSERT: &CStr = c"vi-insert";
pub const VI_COMMAND: &CStr = c"vi-command";
pub const KEYMAPS: &[&CStr] = &[EMACS, VI_INSERT, VI_COMMAND];

/// Keymaps used for typing.
const EDIT: &[&CStr] = &[EMACS, VI_INSERT];
const ALL: &[&CStr] = KEYMAPS;

/// A named Readline command (also bindable via `bind`/inputrc).
pub struct Command {
    pub name: &'static CStr,
    pub func: CommandFn,
}

impl Command {
    const fn new(name: &'static CStr, func: CommandFn) -> Self {
        Self { name, func }
    }
}

/// A key that fishyBash binds when loaded.
pub struct Key {
    pub seq: &'static CStr,
    pub func: CommandFn,
    /// Readline's default command for this key: the fallback if nothing was
    /// bound before (e.g. because Readline had not bound the arrow keys yet).
    pub default: Option<CommandFn>,
    pub maps: &'static [&'static CStr],
}

impl Key {
    const fn new(
        seq: &'static CStr,
        func: CommandFn,
        default: Option<CommandFn>,
        maps: &'static [&'static CStr],
    ) -> Self {
        Self { seq, func, default, maps }
    }
}

pub const COMMANDS: &[Command] = &[
    Command::new(c"fishybash-complete", cmd::complete),
    Command::new(c"fishybash-complete-backward", cmd::complete_backward),
    Command::new(c"fishybash-up", cmd::up),
    Command::new(c"fishybash-down", cmd::down),
    Command::new(c"fishybash-left", cmd::left),
    Command::new(c"fishybash-right", cmd::right),
    Command::new(c"fishybash-accept-line", cmd::accept_line),
];

pub const KEYS: &[Key] = &[
    Key::new(c"\t", cmd::complete, Some(ffi::rl_complete), EDIT),
    Key::new(c"\x1b[Z", cmd::complete_backward, None, EDIT),
    Key::new(c"\x1b[A", cmd::up, Some(ffi::rl_get_previous_history), ALL),
    Key::new(c"\x1bOA", cmd::up, Some(ffi::rl_get_previous_history), ALL),
    Key::new(c"\x1b[B", cmd::down, Some(ffi::rl_get_next_history), ALL),
    Key::new(c"\x1bOB", cmd::down, Some(ffi::rl_get_next_history), ALL),
    Key::new(c"\x1b[C", cmd::right, Some(ffi::rl_forward_char), ALL),
    Key::new(c"\x1bOC", cmd::right, Some(ffi::rl_forward_char), ALL),
    Key::new(c"\x06", cmd::right, Some(ffi::rl_forward_char), &[EMACS]),
    Key::new(c"\x1b[D", cmd::left, Some(ffi::rl_backward_char), ALL),
    Key::new(c"\x1bOD", cmd::left, Some(ffi::rl_backward_char), ALL),
    Key::new(c"\r", cmd::accept_line, Some(ffi::rl_newline), ALL),
    Key::new(c"\n", cmd::accept_line, Some(ffi::rl_newline), ALL),
];

pub fn is_ours(f: CommandFn) -> bool {
    COMMANDS.iter().any(|c| std::ptr::fn_addr_eq(c.func, f))
}

/// Result of looking up an existing binding.
pub enum Lookup {
    Prev(Prev),
    /// The sequence is a prefix of longer bindings: leave it alone.
    Keymap,
}

/// Looks up the current binding of `seq` in `map` (before overwriting it).
pub fn lookup(seq: &CStr, map: Keymap) -> Lookup {
    let mut kind: c_int = ffi::ISFUNC;
    // SAFETY: seq is NUL-terminated, map is a valid keymap.
    let p = unsafe { ffi::rl_function_of_keyseq(seq.as_ptr(), map, &raw mut kind) };
    if p.is_null() {
        return Lookup::Prev(Prev::Unbound);
    }
    match kind {
        ffi::ISFUNC => {
            // SAFETY: for ISFUNC the entry is an rl_command_func_t*.
            let f: CommandFn = unsafe { std::mem::transmute::<*mut c_void, CommandFn>(p) };
            Lookup::Prev(if is_ours(f) { Prev::Unbound } else { Prev::Func(f) })
        }
        // SAFETY: for ISMACR the entry is the (translated) macro text.
        ffi::ISMACR => Lookup::Prev(Prev::Macro(unsafe { CStr::from_ptr(p as *const c_char) }.to_owned())),
        _ => Lookup::Keymap,
    }
}

pub fn bind(key: &Key, map: Keymap) {
    // SAFETY: Readline copies the key sequence.
    unsafe { ffi::rl_bind_keyseq_in_map(key.seq.as_ptr(), Some(key.func), map) };
}

/// Restores a binding.
pub fn restore(k: &SavedKey) {
    // SAFETY: Readline copies the key sequence; macro text must be allocated
    // with malloc, Readline takes ownership of it.
    unsafe {
        match &k.prev {
            Prev::Func(f) => {
                ffi::rl_bind_keyseq_in_map(k.key.seq.as_ptr(), Some(*f), k.map);
            }
            Prev::Macro(m) => {
                ffi::rl_generic_bind(ffi::ISMACR, k.key.seq.as_ptr(), libc::strdup(m.as_ptr()), k.map);
            }
            Prev::Unbound => {
                ffi::rl_bind_keyseq_in_map(k.key.seq.as_ptr(), k.key.default, k.map);
            }
        }
    }
}

// ---------- other keys that finish a line ----------

/// Readline commands that finish the line. If they are bound to other key
/// sequences (e.g. in macros from atuin), fishyBash has to clean up first.
pub const ACCEPTING: &[CommandFn] = &[ffi::rl_newline, ffi::rl_operate_and_get_next];

/// All key sequences in `map` bound directly to one of `funcs`.
pub fn find_bound(map: Keymap, funcs: &[CommandFn]) -> Vec<(Vec<u8>, CommandFn)> {
    fn walk(
        map: Keymap,
        prefix: &mut Vec<u8>,
        depth: usize,
        funcs: &[CommandFn],
        out: &mut Vec<(Vec<u8>, CommandFn)>,
    ) {
        if map.is_null() || depth > 6 {
            return;
        }
        for k in 0..ffi::KEYMAP_SIZE - 1 {
            // SAFETY: a keymap has KEYMAP_SIZE entries.
            let e = unsafe { &*map.add(k) };
            if e.function.is_null() {
                continue;
            }
            match c_int::from(e.kind) {
                ffi::ISFUNC => {
                    if let Some(&f) = funcs.iter().find(|f| **f as *mut c_void == e.function) {
                        let mut seq = prefix.clone();
                        seq.push(k as u8);
                        out.push((seq, f));
                    }
                }
                ffi::ISKMAP => {
                    prefix.push(k as u8);
                    walk(e.function.cast(), prefix, depth + 1, funcs, out);
                    prefix.pop();
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(map, &mut Vec::new(), 0, funcs, &mut out);
    out
}

/// Entry for `seq` in `map` (through prefix keymaps).
fn entry_at(mut map: Keymap, seq: &[u8]) -> Option<*mut ffi::KeymapEntry> {
    let (last, prefix) = seq.split_last()?;
    for &b in prefix {
        // SAFETY: index < 256 < KEYMAP_SIZE.
        let e = unsafe { &*map.add(b as usize) };
        if c_int::from(e.kind) != ffi::ISKMAP || e.function.is_null() {
            return None;
        }
        map = e.function.cast();
    }
    // SAFETY: as above.
    Some(unsafe { map.add(*last as usize) })
}

/// Swaps the binding `from` -> `to` at exactly this place (only if it is
/// still `from`). Done directly in the keymap so that sequences with
/// arbitrary bytes need not pass through Readline's escape translation.
pub fn swap_entry(map: Keymap, seq: &[u8], from: CommandFn, to: CommandFn) {
    if let Some(e) = entry_at(map, seq) {
        // SAFETY: e points to a valid keymap entry.
        unsafe {
            if c_int::from((*e).kind) == ffi::ISFUNC && (*e).function == from as *mut c_void {
                (*e).function = to as *mut c_void;
            }
        }
    }
}
