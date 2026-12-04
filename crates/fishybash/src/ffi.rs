//! Interface to Bash and Readline.
//!
//! All symbols come from the running Bash process: Bash contains Readline
//! (statically linked on Debian) and exports the symbols dynamically. They are
//! only resolved at `enable -f` time. No Bash headers are needed; the few
//! structures are replicated here.

#![allow(non_upper_case_globals)]

use std::ffi::{c_char, c_int, c_ulong, c_void};

/// `rl_command_func_t`: a Readline command (count, key).
pub type CommandFn = unsafe extern "C" fn(c_int, c_int) -> c_int;
/// `rl_voidfunc_t`
pub type VoidFn = unsafe extern "C" fn();
/// `rl_hook_func_t`
pub type HookFn = unsafe extern "C" fn() -> c_int;
/// `rl_getc_func_t`: reads one key from the stream.
pub type GetcFn = unsafe extern "C" fn(*mut libc::FILE) -> c_int;
/// `rl_compdisp_func_t`: displays a match list.
pub type DisplayMatchesFn = unsafe extern "C" fn(*mut *mut c_char, c_int, c_int);
/// `rl_compentry_func_t`: candidate generator.
pub type CompEntryFn = unsafe extern "C" fn(*const c_char, c_int) -> *mut c_char;
/// `rl_completion_func_t`: Bash's completion (text, start, end).
pub type AttemptedCompletionFn = unsafe extern "C" fn(*const c_char, c_int, c_int) -> *mut *mut c_char;
/// `Keymap`: pointer to a table of `KEYMAP_SIZE` entries.
pub type Keymap = *mut KeymapEntry;

/// `KEYMAP_ENTRY`
#[repr(C)]
pub struct KeymapEntry {
    pub kind: c_char,
    pub function: *mut c_void,
}

/// Entries per keymap (256 characters + ANYOTHERKEY).
pub const KEYMAP_SIZE: usize = 257;

/// Kinds of key bindings (`rl_function_of_keyseq`, `rl_generic_bind`).
pub const ISFUNC: c_int = 0;
pub const ISKMAP: c_int = 1;
pub const ISMACR: c_int = 2;

/// Match type for `rl_filename_quoting_function`.
pub const SINGLE_MATCH: c_int = 1;

/// Bits in `rl_readline_state`.
pub const RL_STATE_TERMPREPPED: c_ulong = 0x0000004; // readline() is running
pub const RL_STATE_ISEARCH: c_ulong = 0x0000080; // incremental search (Ctrl-R)
pub const RL_STATE_NSEARCH: c_ulong = 0x0000100; // non-incremental search
pub const RL_STATE_SEARCH: c_ulong = 0x0000200; // history search
pub const RL_STATE_COMPLETING: c_ulong = 0x0004000; // completion in progress
pub const RL_STATE_SIGHANDLER: c_ulong = 0x0008000; // in Readline's signal handler (e.g. SIGWINCH)

/// `HIST_ENTRY`
#[repr(C)]
pub struct HistEntry {
    pub line: *mut c_char,
    pub timestamp: *mut c_char,
    pub data: *mut c_void,
}

// ---------- Bash builtin ABI (builtins.h / command.h) ----------

#[repr(C)]
pub struct WordDesc {
    pub word: *mut c_char,
    pub flags: c_int,
}

#[repr(C)]
pub struct WordList {
    pub next: *mut WordList,
    pub word: *mut WordDesc,
}

#[repr(C)]
pub struct Builtin {
    pub name: *const c_char,
    pub function: Option<unsafe extern "C" fn(*mut WordList) -> c_int>,
    pub flags: c_int,
    pub long_doc: *const *const c_char,
    pub short_doc: *const c_char,
    pub handle: *mut c_char,
}

pub const BUILTIN_ENABLED: c_int = 0x01;

unsafe extern "C" {
    // ---------- Hooks taken over by fishyBash ----------
    pub static mut rl_redisplay_function: Option<VoidFn>;
    pub static mut rl_completion_display_matches_hook: Option<DisplayMatchesFn>;
    pub static mut rl_startup_hook: Option<HookFn>;
    pub static mut rl_pre_input_hook: Option<HookFn>;
    /// Reads the next key; Readline calls it whenever it needs input.
    pub static mut rl_getc_function: Option<GetcFn>;
    /// Set by Bash when it wants to react to a signal (e.g. Ctrl-C).
    pub static mut rl_signal_event_hook: Option<HookFn>;

    // ---------- State of the input line ----------
    pub static mut rl_line_buffer: *mut c_char;
    pub static mut rl_point: c_int;
    pub static mut rl_end: c_int;
    pub static mut rl_last_func: Option<CommandFn>;
    pub static mut rl_executing_keyseq: *mut c_char;
    pub static mut rl_key_sequence_length: c_int;
    pub static mut rl_outstream: *mut libc::FILE;
    pub static mut rl_readline_state: c_ulong;
    /// The prompt currently displayed (invisible parts in \001…\002).
    pub static mut rl_display_prompt: *mut c_char;
    pub static mut _rl_horizontal_scroll_mode: c_int;

    // Display internals (rows relative to the prompt start, cursor column)
    pub static mut _rl_vis_botlin: c_int;
    pub static mut _rl_last_v_pos: c_int;
    pub static mut _rl_last_c_pos: c_int;
    // Is ^C shown on interrupt? (termios ECHOCTL / echo-control-characters)
    pub static mut _rl_echoctl: c_int;
    pub static mut _rl_echo_control_chars: c_int;

    // ---------- Completion ----------
    pub static mut rl_attempted_completion_function: Option<AttemptedCompletionFn>;
    pub static mut rl_attempted_completion_over: c_int;
    pub static mut rl_filename_completion_desired: c_int;
    pub static mut rl_filename_quoting_desired: c_int;
    pub static mut rl_completion_found_quote: c_int;
    pub static mut rl_completion_quote_character: c_int;
    pub static mut rl_completion_type: c_int;
    pub static mut rl_completion_invoking_key: c_int;
    pub static mut rl_completion_suppress_append: c_int;
    pub static mut rl_completion_suppress_quote: c_int;
    pub static mut rl_completion_append_character: c_int;
    pub static mut rl_filename_quote_characters: *const c_char;
    /// Bash's file name quoting (text, match type, pointer to the quote character)
    pub static mut rl_filename_quoting_function:
        Option<unsafe extern "C" fn(*mut c_char, c_int, *mut c_char) -> *mut c_char>;

    pub fn _rl_find_completion_word(found_quote: *mut c_int, delimiter: *mut c_int) -> c_char;
    pub fn rl_completion_matches(text: *const c_char, entry: CompEntryFn) -> *mut *mut c_char;
    pub fn rl_filename_completion_function(text: *const c_char, state: c_int) -> *mut c_char;

    // ---------- Readline functions ----------
    pub fn rl_redisplay();
    /// Readline's default `rl_getc_function`.
    pub fn rl_getc(stream: *mut libc::FILE) -> c_int;
    pub fn rl_on_new_line() -> c_int;
    /// Forced redisplay that draws only the last line of a multi-line prompt.
    pub fn rl_redraw_prompt_last_line();
    /// Redisplay that draws the whole prompt anew.
    pub fn rl_forced_update_display() -> c_int;
    pub fn rl_get_screen_size(rows: *mut c_int, cols: *mut c_int);
    pub fn rl_insert_text(text: *const c_char) -> c_int;
    pub fn rl_delete_text(start: c_int, end: c_int) -> c_int;
    pub fn rl_begin_undo_group() -> c_int;
    pub fn rl_end_undo_group() -> c_int;
    pub fn rl_push_macro_input(macro_text: *mut c_char);

    pub fn rl_insert(count: c_int, key: c_int) -> c_int;
    pub fn rl_rubout(count: c_int, key: c_int) -> c_int;
    pub fn rl_complete(count: c_int, key: c_int) -> c_int;
    pub fn rl_menu_complete(count: c_int, key: c_int) -> c_int;
    pub fn rl_newline(count: c_int, key: c_int) -> c_int;
    pub fn rl_operate_and_get_next(count: c_int, key: c_int) -> c_int;
    pub fn rl_forward_char(count: c_int, key: c_int) -> c_int;
    pub fn rl_backward_char(count: c_int, key: c_int) -> c_int;
    pub fn rl_get_next_history(count: c_int, key: c_int) -> c_int;
    pub fn rl_get_previous_history(count: c_int, key: c_int) -> c_int;

    pub fn rl_add_defun(name: *const c_char, func: CommandFn, key: c_int) -> c_int;
    pub fn rl_bind_keyseq_in_map(keyseq: *const c_char, func: Option<CommandFn>, map: Keymap) -> c_int;
    pub fn rl_generic_bind(kind: c_int, keyseq: *const c_char, data: *mut c_char, map: Keymap) -> c_int;
    pub fn rl_function_of_keyseq(keyseq: *const c_char, map: Keymap, kind: *mut c_int) -> *mut c_void;
    pub fn rl_get_keymap() -> Keymap;
    pub fn rl_get_keymap_by_name(name: *const c_char) -> Keymap;
    pub fn rl_variable_bind(name: *const c_char, value: *const c_char) -> c_int;
    pub fn rl_variable_value(name: *const c_char) -> *mut c_char;

    pub fn history_list() -> *mut *mut HistEntry;
    /// Number of entries in `history_list()`
    pub static mut history_length: c_int;

    // ---------- Bash ----------
    pub static mut bash_readline_initialized: c_int;
    pub static mut interactive_shell: c_int;
    pub static mut no_line_editing: c_int;
    /// > 0 while a builtin is running (e.g. `read -e`)
    pub static mut executing_builtin: c_int;
    /// Exit status of the last command (130 after Ctrl-C at the prompt)
    pub static mut last_command_exit_value: c_int;
    pub fn initialize_readline();
    /// Value of a shell variable (exported or not), otherwise NULL
    pub fn get_string_value(name: *const c_char) -> *mut c_char;
    // Lookups like `type`: only check the result for NULL
    pub fn find_alias(name: *mut c_char) -> *mut c_void;
    pub fn find_function(name: *const c_char) -> *mut c_void;
    pub fn find_shell_builtin(name: *mut c_char) -> *mut c_void;
}
