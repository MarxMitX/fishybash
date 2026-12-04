//! Global state of the module.
//!
//! Readline calls our functions without a context pointer, so the state is
//! global. Bash is single-threaded; `thread_local` + `RefCell` is enough.
//!
//! Important: never call a Readline function that calls back into fishyBash
//! (e.g. `rl_menu_complete` -> display hook) while `with` is active.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::ffi::{CStr, CString, OsString};
use std::path::PathBuf;

use fishybash_core::pager::Pager;
use fishybash_core::theme::Theme;

use crate::complete::Insertion;
use crate::describe::Descriptions;
use crate::ffi;
use crate::filecolors::FileColors;
use crate::keys::Key;

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// Like `with`, but without panicking if the state is currently borrowed.
pub fn try_with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().map(|mut s| f(&mut s)))
}

#[derive(Default)]
pub struct State {
    /// Hooks and keys are installed. `false` after unloading or after an
    /// internal error: commands then only pass through.
    pub active: bool,
    pub opts: Options,
    pub theme: Theme,

    /// The open selection list.
    pub menu: Option<Menu>,
    /// Counts every opening of a list (detects whether Readline rebuilt it).
    pub menu_generation: u64,
    pub suggest: Suggestions,
    /// What was last drawn after or below the input.
    pub deco: Deco,
    /// Clear leftovers after the cursor at the next prompt (e.g. after Ctrl-C).
    pub residue: bool,
    /// Cursor row after the last redisplay, relative to the last prompt line
    /// (Readline forgets it before redrawing after a window resize).
    pub last_vpos: usize,
    /// Terminal width at the last redisplay.
    pub last_cols: usize,
    /// A redraw after a window resize is running.
    pub resizing: bool,

    pub descriptions: Descriptions,
    /// Answers for syntax highlighting (reset per prompt).
    pub highlight_cache: HighlightCache,

    /// `rl_add_defun` cannot be undone: call it only once.
    pub defuns_added: bool,
    /// Debug builds only: the next redisplay triggers a test panic (`fishybash __panic`).
    pub debug_panic: bool,
    pub saved: Saved,
}

impl State {
    /// Discard everything that only applies to the current input line.
    pub fn new_prompt(&mut self) {
        self.menu = None;
        self.suggest.new_prompt();
        self.highlight_cache = HighlightCache::default();
    }

    /// The atuin program, if it should serve as the source of suggestions.
    pub fn atuin(&mut self) -> Option<PathBuf> {
        let wanted = match self.opts.history {
            HistorySource::Bash => false,
            HistorySource::Atuin => true,
            HistorySource::Auto => crate::atuin::recording(),
        };
        if !wanted || self.suggest.atuin_given_up() {
            return None;
        }
        self.suggest.atuin_bin.get_or_insert_with(crate::atuin::binary).clone()
    }
}

/// Settings (changeable via `fishybash …`).
pub struct Options {
    pub max_rows: usize,
    /// Also take suggestions from completions when the history has none.
    pub complete_suggestions: bool,
    /// Descriptions in the list (whatis / --help).
    pub descriptions: bool,
    /// Syntax highlighting of the input line.
    pub highlight: bool,
    /// Colors for files in the list.
    pub file_colors: FileColors,
    /// Where the grey suggestion from the history comes from.
    pub history: HistorySource,
    /// How the prompt is redrawn after the window was resized.
    pub resize_redraw: ResizeRedraw,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_rows: 8,
            complete_suggestions: true,
            descriptions: true,
            highlight: true,
            file_colors: FileColors::Ls,
            history: HistorySource::Auto,
            resize_redraw: ResizeRedraw::Auto,
        }
    }
}

/// Redrawing after a window resize (see `resize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeRedraw {
    /// `last` if kitty's or Ghostty's shell integration is active, else `full`
    Auto,
    /// the whole prompt (for terminals that rewrap on resize)
    Full,
    /// only the last prompt line, like Bash
    Last,
}

impl ResizeRedraw {
    pub fn name(self) -> &'static str {
        match self {
            ResizeRedraw::Auto => "auto",
            ResizeRedraw::Full => "full",
            ResizeRedraw::Last => "last",
        }
    }
}

/// Source of history suggestions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistorySource {
    /// atuin if it records this shell, otherwise Bash's history
    Auto,
    Atuin,
    Bash,
}

impl HistorySource {
    pub fn name(self) -> &'static str {
        match self {
            HistorySource::Auto => "auto",
            HistorySource::Atuin => "atuin",
            HistorySource::Bash => "bash",
        }
    }
}

// ---------- Selection list ----------

/// The open selection list with everything that belongs to it.
pub struct Menu {
    pub pager: Pager,
    /// The entries are file names (the last path component is highlighted).
    pub filenames: bool,
    /// Word when the list opened (common prefix of the candidates), the base for filtering.
    pub word: Vec<u8>,
    /// Line up to the cursor at the first redisplay after opening. Characters
    /// typed since then are appended to `word` and filter the list.
    pub base: Option<Vec<u8>>,
    pub source: MenuSource,
}

pub enum MenuSource {
    /// Readline's `menu-complete` inserts the selection. `stale`: the list was
    /// filtered, Readline's menu still belongs to the old word.
    Readline { stale: bool },
    /// Fuzzy completion: Readline only knows prefixes, so fishyBash replaces the
    /// word itself.
    Fuzzy(FuzzyMenu),
}

pub struct FuzzyMenu {
    /// Start of the word in the line (replaced up to the cursor).
    pub start: usize,
    /// The word as the user typed it (extended while filtering), position 0 of the list.
    pub typed: Vec<u8>,
    /// This many bytes at the start of the word are not part of the pattern (directory, "--").
    pub keep: usize,
    pub insert: Insertion,
}

// ---------- Grey suggestion ----------

/// After this many consecutive failures atuin is no longer asked.
pub const ATUIN_MAX_FAILURES: u8 = 3;

#[derive(Default)]
pub struct Suggestions {
    /// The suggestion currently shown (missing rest of the line).
    pub current: Option<Vec<u8>>,
    /// Last answer: (line, suggestion). While the user types exactly the
    /// suggestion, it stays valid without a new search.
    pub last: Option<(Vec<u8>, Option<Vec<u8>>)>,
    /// A line Bash's history has no match for. Then no extension of it has a
    /// match either: typing on needs no new search.
    pub history_miss: Option<Vec<u8>>,
    /// Look up the current line when idle (atuin, completion).
    pub pending: bool,
    /// The atuin program (looked up again per prompt); `None` = not looked up yet.
    pub atuin_bin: Option<Option<PathBuf>>,
    /// Consecutive atuin failures (from [`ATUIN_MAX_FAILURES`] on: Bash's history).
    pub atuin_failures: u8,
    /// Commands whose completion was too slow for suggestions (per session).
    pub slow_commands: BTreeSet<String>,
}

impl Suggestions {
    fn new_prompt(&mut self) {
        self.current = None;
        // The directory and the history may have changed
        self.last = None;
        self.history_miss = None;
        self.pending = false;
        self.atuin_bin = None;
    }

    pub fn atuin_given_up(&self) -> bool {
        self.atuin_failures >= ATUIN_MAX_FAILURES
    }
}

// ---------- Drawing ----------

/// What fishyBash last drew after or below the input.
#[derive(Default, Clone, Copy)]
pub struct Deco {
    /// Grey suggestion on the last input row (from `end_col`).
    pub on_end_row: bool,
    pub end_col: usize,
    /// Rows used below the input (wrapped suggestion + list).
    pub below: usize,
}

/// Cached answers for syntax highlighting.
#[derive(Default)]
pub struct HighlightCache {
    /// Command name -> exists?
    pub commands: HashMap<String, bool>,
    /// Word -> (prefix of) an existing path?
    pub paths: HashMap<String, bool>,
    /// Directory -> names in it (for path prefixes).
    pub dirs: HashMap<PathBuf, Vec<OsString>>,
}

// ---------- Restoring on unload ----------

/// A key's binding before fishyBash took it over.
pub enum Prev {
    Func(ffi::CommandFn),
    Macro(CString),
    Unbound,
}

/// A key bound by fishyBash in one keymap.
pub struct SavedKey {
    pub map: ffi::Keymap,
    pub key: &'static Key,
    pub prev: Prev,
}

/// What fishyBash changed when loading and restores when unloading.
#[derive(Default)]
pub struct Saved {
    pub redisplay: Option<ffi::VoidFn>,
    pub display_matches: Option<ffi::DisplayMatchesFn>,
    pub startup: Option<ffi::HookFn>,
    pub pre_input: Option<ffi::HookFn>,
    pub getc: Option<ffi::GetcFn>,
    pub variables: Vec<(&'static CStr, CString)>,
    pub keys: Vec<SavedKey>,
    /// Other key sequences that accept a line (e.g. from other tools' macros)
    /// and now go through fishyBash: (keymap, sequence, original).
    pub accept_seqs: Vec<(ffi::Keymap, Vec<u8>, ffi::CommandFn)>,
}
