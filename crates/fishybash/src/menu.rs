//! The selection list: open it (from Readline's match list or fuzzily),
//! filter while typing, navigate and close.
//!
//! For Readline's list, Readline's `menu-complete` inserts the selection
//! (including quoting and "/" for directories); fishyBash only shows what is
//! selected. For the fuzzy list, fishyBash replaces the word itself.

use std::ffi::{CStr, c_int};

use fishybash_core::cmdline;
use fishybash_core::names;
use fishybash_core::pager::{Entry, Pager};

use crate::complete::{self, Fuzzy};
use crate::ffi::{self, CommandFn};
use crate::filecolors;
use crate::state::{FuzzyMenu, Menu, MenuSource, State, with};
use crate::{commands, process, rl, term};

/// Takes over Readline's match list (from the display hook).
pub fn open_from_readline(lcd: Vec<u8>, keys: Vec<Vec<u8>>, filenames: bool) {
    let line = rl::line();
    let before = String::from_utf8_lossy(&line[..rl::point().min(line.len())]).into_owned();
    let mut pager = build_pager(keys, filenames, cmdline::split_word(&before).0);
    pager.set_pattern(&typed_part(&lcd, filenames));
    install(Menu { pager, filenames, word: lcd, base: None, source: MenuSource::Readline { stale: false } });
}

/// Opens the list of the fuzzy completion.
pub fn open_fuzzy(fuzzy: Fuzzy) {
    let Fuzzy { start, word, keep, candidates, insert } = fuzzy;
    let line = rl::line();
    let before = String::from_utf8_lossy(&line[..start.min(line.len())]).into_owned();
    let mut pager = build_pager(candidates, insert.filenames, &before);
    let dashes = if insert.filenames { 0 } else { keep };
    for e in pager.entries_mut() {
        e.match_text = Some(complete::match_text(&e.key, dashes, insert.filenames));
    }
    pager.set_pattern(&String::from_utf8_lossy(&word[keep..]));
    install(Menu {
        pager,
        filenames: insert.filenames,
        word: word.clone(),
        base: None,
        source: MenuSource::Fuzzy(FuzzyMenu { start, typed: word, keep, insert }),
    });
}

fn install(menu: Menu) {
    with(|s| {
        s.menu = Some(menu);
        s.menu_generation += 1;
    });
}

/// List entries from candidates: display name (for files only the last path
/// component, directories with "/"), color and, if enabled, description.
/// `before` is the text of the line before the word.
fn build_pager(keys: Vec<Vec<u8>>, filenames: bool, before: &str) -> Pager {
    let home = process::home();
    let infos: Vec<Option<names::FileInfo>> =
        keys.iter().map(|k| filenames.then(|| names::file_info(k, home.as_deref())).flatten()).collect();
    let displays: Vec<String> = keys
        .iter()
        .zip(&infos)
        .map(|(k, info)| names::display_name(k, filenames, info.is_some_and(|i| i.is_dir)))
        .collect();
    let (file_colors, describe) = with(|s| (s.opts.file_colors, s.opts.descriptions));
    let colors = if filenames {
        let kinds: Vec<_> = infos.iter().map(|i| i.map(|i| i.kind)).collect();
        filecolors::colors(&keys, &displays, &kinds, file_colors)
    } else {
        vec![None; keys.len()]
    };
    let entries = keys
        .into_iter()
        .zip(displays)
        .zip(colors)
        .map(|((key, display), color)| Entry { color, ..Entry::new(key, display) })
        .collect();
    let mut pager = Pager::new(entries);
    if describe {
        with(|s| s.descriptions.annotate(&mut pager, before, filenames));
    }
    pager
}

/// The part of the word whose characters are highlighted in the entries:
/// for file names only the piece after the last "/".
fn typed_part(word: &[u8], filenames: bool) -> String {
    let part = if filenames { word.rsplit(|&b| b == b'/').next().unwrap_or(word) } else { word };
    String::from_utf8_lossy(part).into_owned()
}

/// On every redisplay: keep the list open (list commands), filter while
/// typing, otherwise close it.
pub fn update(s: &mut State) {
    let Some(menu) = s.menu.as_mut() else { return };
    let (line, point, end) = (rl::line(), rl::point(), rl::end());
    if menu.base.is_none() {
        // first redisplay after opening: remember the reference point for the filter
        menu.base = Some(line[..point.min(line.len())].to_vec());
    }
    let last = rl::last_func();
    if last.is_some_and(commands::is_menu_cmd) {
        return;
    }
    if last.is_some_and(commands::is_filter_cmd) && menu.pager.selected().is_none() {
        let base = menu.base.as_deref().unwrap_or_default();
        if let Some(word) = filter_word(base, &menu.word, line, point, end) {
            menu.filter(word);
            return;
        }
    }
    s.menu = None;
}

/// The word to filter by: the word at opening plus the characters typed since.
/// `None` if that is no longer unambiguous (cursor not at the end, deleted
/// past the start, space or quoting typed).
fn filter_word(base: &[u8], word: &[u8], line: &[u8], point: usize, end: usize) -> Option<Vec<u8>> {
    if point != end {
        return None;
    }
    let typed = line.get(..point)?.strip_prefix(base)?;
    if typed.iter().any(|b| b" \t\n\\'\"".contains(b)) {
        return None;
    }
    Some([word, typed].concat())
}

impl Menu {
    fn filter(&mut self, word: Vec<u8>) {
        match &mut self.source {
            MenuSource::Fuzzy(f) => {
                let pattern = String::from_utf8_lossy(word.get(f.keep..).unwrap_or_default()).into_owned();
                f.typed = word;
                self.pager.filter_fuzzy(&pattern);
            }
            MenuSource::Readline { stale } => {
                let ignore_case = rl::variable_on(c"completion-ignore-case");
                self.pager.filter(&word, ignore_case);
                self.pager.set_pattern(&typed_part(&word, self.filenames));
                *stale = true;
            }
        }
    }
}

pub fn is_open() -> bool {
    with(|s| s.menu.is_some())
}

pub fn close() {
    with(|s| s.menu = None);
}

/// Enter with the list open: a selection is accepted (the list closes); it
/// is only executed on the next Enter, like fish.
pub fn accept_selection() -> bool {
    with(|s| {
        let selected = s.menu.as_ref().is_some_and(|m| m.pager.selected().is_some());
        if selected {
            s.menu = None;
        }
        selected
    })
}

/// Rows of the list (step size for left/right = one column further).
pub fn rows() -> isize {
    let (_, cols) = term::screen_size();
    with(|s| s.menu.as_ref().map_or(1, |m| m.pager.layout(cols).rows.max(1) as isize))
}

/// Moves the selection by `count` (TAB, arrow keys).
pub fn step(count: isize) {
    enum Plan {
        Replace(usize, Vec<u8>),
        Rebuild,
        Readline,
    }
    let plan = with(|s| {
        let menu = s.menu.as_mut()?;
        Some(match &menu.source {
            MenuSource::Fuzzy(f) => {
                menu.pager.step(count);
                let text = match menu.pager.selected_key() {
                    Some(key) => complete::insertion_text(key, f.insert),
                    None => f.typed.clone(),
                };
                Plan::Replace(f.start, text)
            }
            MenuSource::Readline { stale: true } => Plan::Rebuild,
            MenuSource::Readline { stale: false } => Plan::Readline,
        })
    });
    match plan {
        None => {}
        Some(Plan::Replace(start, text)) => complete::replace_word(start, &text),
        Some(Plan::Rebuild) => {
            // The list was filtered while typing; Readline's menu still belongs
            // to the old word. Rebuild for the current word: unique -> Readline
            // inserts it, otherwise the display hook opens the new list.
            close();
            // SAFETY: writes a Readline variable (forces a rebuild).
            unsafe { ffi::rl_last_func = None };
            menu_complete(1);
            if is_open() {
                readline_step(count);
            }
        }
        Some(Plan::Readline) => readline_step(count),
    }
}

/// Advances Readline's `menu-complete` and updates the display.
fn readline_step(count: isize) {
    let generation = with(|s| s.menu_generation);
    // Readline resets menu-complete if the last command was not
    // menu-complete. But we are still in the same menu.
    // SAFETY: writes a Readline variable.
    unsafe { ffi::rl_last_func = Some(ffi::rl_menu_complete as CommandFn) };
    menu_complete(count as c_int);
    with(|s| {
        // If Readline rebuilt the menu, nothing is selected there yet.
        if s.menu_generation == generation {
            if let Some(menu) = s.menu.as_mut() {
                menu.pager.step(count);
            }
        }
    });
}

/// Calls Readline's `menu-complete` without the bell (fish does not beep).
pub fn menu_complete(count: c_int) {
    const BELL: &CStr = c"bell-style";
    // SAFETY: reads/sets Readline variables; rl_menu_complete is a regular command.
    unsafe {
        let old = ffi::rl_variable_value(BELL.as_ptr());
        let old = if old.is_null() { c"audible".to_owned() } else { CStr::from_ptr(old).to_owned() };
        ffi::rl_variable_bind(BELL.as_ptr(), c"none".as_ptr());
        ffi::rl_menu_complete(count, c_int::from(b'\t'));
        ffi::rl_variable_bind(BELL.as_ptr(), old.as_ptr());
    }
}
