//! Fetches and caches descriptions for the list.
//!
//! * Command names (first word): short description from `whatis`.
//! * Options (all candidates start with `-`): from `<command> --help`.
//!   For security reasons only for programs in system directories (or
//!   ~/.cargo/bin): a custom script could ignore `--help` and do something
//!   else entirely.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use fishybash_core::cmdline::{self, Context};
use fishybash_core::describe;
use fishybash_core::pager::Pager;

use crate::{ffi, process};

const TIMEOUT: Duration = Duration::from_millis(700);
/// Only programs from these directories (or ~/.cargo/bin) get `--help`.
const TRUSTED_DIRS: &[&str] = &["/usr/", "/bin/", "/sbin/", "/opt/", "/snap/"];
/// Only ask whatis for lists of manageable size.
const MAX_WHATIS: usize = 300;

#[derive(Default)]
pub struct Descriptions {
    /// command -> options with descriptions (None: none / not available)
    help: HashMap<String, Option<Rc<HashMap<String, String>>>>,
    /// command name -> short description
    whatis: HashMap<String, Option<String>>,
}

impl Descriptions {
    /// Adds descriptions to the list entries. `before` is the text of the
    /// line before the word being completed.
    pub fn annotate(&mut self, pager: &mut Pager, before: &str, filenames: bool) {
        let entries = pager.entries_mut();
        if entries.is_empty() {
            return;
        }
        if entries.iter().all(|e| e.key.first() == Some(&b'$')) {
            annotate_variables(pager);
            return;
        }
        match cmdline::context(before) {
            Context::CommandName => self.annotate_commands(pager),
            Context::Argument { command, index } => {
                let all_options = pager.entries_mut().iter().all(|e| e.key.first() == Some(&b'-'));
                // options always; subcommands (git status, cargo build) only
                // in first position and not for file names
                if all_options || (index == 0 && !filenames) {
                    self.annotate_from_help(pager, &command);
                }
            }
        }
    }

    fn annotate_commands(&mut self, pager: &mut Pager) {
        let unknown: Vec<String> = pager
            .entries_mut()
            .iter()
            .map(|e| String::from_utf8_lossy(&e.key).into_owned())
            .filter(|n| !n.contains('/') && !n.is_empty() && !self.whatis.contains_key(n))
            .collect();
        if !unknown.is_empty() && unknown.len() <= MAX_WHATIS {
            let found = process::find_in_path("whatis")
                .and_then(|w| {
                    let mut args = vec!["--"];
                    args.extend(unknown.iter().map(String::as_str));
                    process::output(&w, &args, TIMEOUT)
                })
                .map(|text| describe::parse_whatis(&text))
                .unwrap_or_default();
            for name in unknown {
                let desc = found.get(&name).cloned();
                self.whatis.insert(name, desc);
            }
        }
        for e in pager.entries_mut() {
            e.desc = self.whatis.get(&*String::from_utf8_lossy(&e.key)).cloned().flatten();
        }
    }

    fn annotate_from_help(&mut self, pager: &mut Pager, cmd: &str) {
        let help = self.help.entry(cmd.to_owned()).or_insert_with(|| load_help(cmd)).clone();
        let Some(help) = help else { return };
        for e in pager.entries_mut() {
            let key = String::from_utf8_lossy(&e.key);
            let key = if key.starts_with('-') { describe::option_key(&key) } else { key.trim_end() };
            e.desc = help.get(key).cloned();
        }
    }
}

/// `$HOME` etc.: the current value as description (like fish).
fn annotate_variables(pager: &mut Pager) {
    for e in pager.entries_mut() {
        let name =
            String::from_utf8_lossy(&e.key).trim_start_matches('$').trim_matches(['{', '}']).to_owned();
        let Ok(c) = CString::new(name) else { continue };
        // SAFETY: Bash returns the variable's value or NULL.
        let value = unsafe {
            let v = ffi::get_string_value(c.as_ptr());
            (!v.is_null()).then(|| CStr::from_ptr(v).to_string_lossy().into_owned())
        };
        e.desc = value
            .map(|v| v.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>())
            .filter(|v| !v.trim().is_empty());
    }
}

/// Extra help calls for commands whose `--help` does not show all subcommands.
fn extra_help(cmd: &str) -> &'static [&'static [&'static str]] {
    match cmd {
        "git" => &[&["help", "-a"]],
        _ => &[],
    }
}

fn load_help(cmd: &str) -> Option<Rc<HashMap<String, String>>> {
    let program = process::find_in_path(cmd)?;
    if !trusted(&program) {
        return None;
    }
    let mut map = HashMap::new();
    for args in std::iter::once(&["--help"][..]).chain(extra_help(cmd).iter().copied()) {
        if let Some(text) = process::output(&program, args, TIMEOUT) {
            for (k, v) in describe::parse_help(&text) {
                map.entry(k).or_insert(v);
            }
        }
    }
    (!map.is_empty()).then(|| Rc::new(map))
}

/// Is the program (after resolving symlinks) in a system directory?
fn trusted(program: &Path) -> bool {
    let Ok(real) = program.canonicalize() else {
        return false;
    };
    TRUSTED_DIRS.iter().any(|d| real.starts_with(d))
        || process::home().is_some_and(|h| real.starts_with(h.join(".cargo/bin")))
}
