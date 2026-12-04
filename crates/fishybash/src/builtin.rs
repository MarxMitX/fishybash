//! The `fishybash` builtin: show the status and change settings.

use std::ffi::{CStr, c_char, c_int};
use std::fmt::Write as _;
use std::io::Write as _;

use fishybash_core::theme::{RESET, Role, Theme};

use crate::filecolors::{self, FileColors};
use crate::state::{HistorySource, ResizeRedraw, State, with};
use crate::{atuin, ffi};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const SYNOPSIS: &CStr = c"fishybash [rows N | complete-suggestions on|off | descriptions on|off | highlight on|off | file-colors ls|eza|off | history auto|atuin|bash | resize-redraw auto|full|last | color [NAME [COLOR…|reset]]]";

/// Long help for `help fishybash` (NULL-terminated).
#[repr(transparent)]
pub struct DocLines([*const c_char; 11]);
// SAFETY: only points to immutable static strings.
unsafe impl Sync for DocLines {}

pub static DOC: DocLines = DocLines([
    c"fishyBash: fish-style autosuggestions and completion for Bash. Without arguments: status.".as_ptr(),
    c"  rows N                        height of the completion list (default 8)".as_ptr(),
    c"  complete-suggestions on|off   suggestions from completions as well".as_ptr(),
    c"  descriptions on|off           descriptions in the list".as_ptr(),
    c"  highlight on|off              syntax highlighting of the input".as_ptr(),
    c"  file-colors ls|eza|off        file colors in the list like ls or eza".as_ptr(),
    c"  history auto|atuin|bash       source of suggestions (auto: atuin if active)".as_ptr(),
    c"  resize-redraw auto|full|last  after a window resize: redraw the whole prompt or its last line"
        .as_ptr(),
    c"  color                         show all colors".as_ptr(),
    c"  color NAME COLOR…|reset       change a color, e.g. fishybash color command green --bold".as_ptr(),
    std::ptr::null(),
]);

/// Runs `fishybash …` (arguments from Bash's WORD_LIST).
pub fn run(list: *mut ffi::WordList) -> c_int {
    let words = words(list);
    let args: Vec<&str> = words.iter().map(String::as_str).collect();
    match execute(&args) {
        Ok(text) => {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(text.as_bytes());
            let _ = stdout.flush();
            0
        }
        Err(Failure { message, code }) => {
            let _ = writeln!(std::io::stderr(), "{message}");
            code
        }
    }
}

fn words(mut list: *mut ffi::WordList) -> Vec<String> {
    let mut out = Vec::new();
    // SAFETY: Bash passes a valid, NULL-terminated WORD_LIST.
    unsafe {
        while !list.is_null() {
            let w = (*list).word;
            if !w.is_null() && !(*w).word.is_null() {
                out.push(CStr::from_ptr((*w).word).to_string_lossy().into_owned());
            }
            list = (*list).next;
        }
    }
    out
}

struct Failure {
    message: String,
    code: c_int,
}

impl Failure {
    fn new(message: impl Into<String>, code: c_int) -> Self {
        Self { message: message.into(), code }
    }

    fn usage() -> Self {
        Self::new(format!("usage: {}", SYNOPSIS.to_string_lossy()), 2)
    }
}

fn on_off(word: &str) -> Result<bool, Failure> {
    match word {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(Failure::usage()),
    }
}

/// Evaluates the arguments; returns the text to print.
fn execute(args: &[&str]) -> Result<String, Failure> {
    let done = || Ok(String::new());
    match args {
        [] => Ok(with(status)),
        // Debug builds only: the next redisplay panics on purpose (tests that
        // fishyBash disables itself and the shell keeps running).
        #[cfg(debug_assertions)]
        ["__panic"] => {
            with(|s| s.debug_panic = true);
            done()
        }
        // `eval "$(fishybash init bash)"` while fishyBash is already loaded (e.g. when
        // .bashrc is sourced again): the builtin shadows the `fishybash` program.
        ["init", ..] => Ok("# fishyBash is already loaded\n".into()),
        ["--version" | "version"] => Ok(format!("fishyBash {VERSION}\n")),
        ["rows", n] => {
            let n = n
                .parse::<usize>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| Failure::new("fishybash: rows expects a number greater than 0", 1))?;
            with(|s| s.opts.max_rows = n);
            done()
        }
        ["complete-suggestions", v] => {
            let on = on_off(v)?;
            with(|s| {
                s.opts.complete_suggestions = on;
                s.suggest.last = None;
                s.suggest.slow_commands.clear(); // measure again
            });
            done()
        }
        ["descriptions", v] => {
            let on = on_off(v)?;
            with(|s| s.opts.descriptions = on);
            done()
        }
        ["highlight", v] => {
            let on = on_off(v)?;
            with(|s| s.opts.highlight = on);
            done()
        }
        ["file-colors", v] => {
            let mode = match *v {
                "ls" => FileColors::Ls,
                "off" => FileColors::Off,
                "eza" if filecolors::eza_available() => FileColors::Eza,
                "eza" => {
                    return Err(Failure::new(
                        "fishybash: eza is not installed (or not in PATH) – file colors stay unchanged",
                        1,
                    ));
                }
                _ => return Err(Failure::usage()),
            };
            with(|s| s.opts.file_colors = mode);
            done()
        }
        ["history", v] => {
            let source = match *v {
                "auto" => HistorySource::Auto,
                "bash" => HistorySource::Bash,
                "atuin" if atuin::binary().is_some() => HistorySource::Atuin,
                "atuin" => {
                    return Err(Failure::new(
                        "fishybash: atuin is not installed – suggestions keep using the bash history",
                        1,
                    ));
                }
                _ => return Err(Failure::usage()),
            };
            with(|s| {
                s.opts.history = source;
                s.suggest.atuin_failures = 0;
                s.suggest.atuin_bin = None;
                s.suggest.last = None;
            });
            done()
        }
        ["resize-redraw", v] => {
            let mode = match *v {
                "auto" => ResizeRedraw::Auto,
                "full" => ResizeRedraw::Full,
                "last" => ResizeRedraw::Last,
                _ => return Err(Failure::usage()),
            };
            with(|s| s.opts.resize_redraw = mode);
            done()
        }
        ["color"] => Ok(with(|s| color_table(&s.theme))),
        ["color", name, spec @ ..] => {
            let role = Role::from_name(name).ok_or_else(|| {
                Failure::new(format!("fishybash: unknown element '{name}' (list: fishybash color)"), 2)
            })?;
            match spec {
                [] => Err(Failure::usage()),
                ["reset"] => {
                    with(|s| s.theme.reset(role));
                    done()
                }
                _ => with(|s| s.theme.set(role, &spec.join(" ")))
                    .map(|()| String::new())
                    .map_err(|e| Failure::new(format!("fishybash: {e}"), 2)),
            }
        }
        _ => Err(Failure::usage()),
    }
}

fn status(s: &mut State) -> String {
    let on = |b: bool| if b { "on" } else { "off" };
    let history = match (s.atuin(), s.opts.history.name()) {
        (Some(_), source) => format!("atuin ({source})"),
        (None, source) if s.suggest.atuin_given_up() => {
            format!("bash history (atuin not responding, {source})")
        }
        (None, source) => format!("bash history ({source})"),
    };
    let o = &s.opts;
    let mut out = format!(
        "fishyBash {VERSION}: {}\n  \
         suggestions from: {history}\n  \
         completion suggestions: {}\n  \
         descriptions: {}\n  \
         highlighting: {}\n  \
         file colors: {}\n  \
         list height: {} rows\n  \
         redraw after resize: {}\n",
        if s.active { "active" } else { "inactive" },
        on(o.complete_suggestions),
        on(o.descriptions),
        on(o.highlight),
        o.file_colors.name(),
        o.max_rows,
        o.resize_redraw.name(),
    );
    if !s.suggest.slow_commands.is_empty() {
        let names: Vec<&str> =
            s.suggest.slow_commands.iter().map(|c| if c.is_empty() { "<command name>" } else { c }).collect();
        let _ = writeln!(out, "  no completion suggestions (too slow) for: {}", names.join(", "));
    }
    out
}

/// All colors, each name shown in its own color.
fn color_table(theme: &Theme) -> String {
    let mut out = String::new();
    for &role in Role::ALL {
        let sgr = theme.sgr(role);
        let name = if sgr.is_empty() {
            format!("{:<18}", role.name())
        } else {
            format!("{sgr}{:<18}{RESET}", role.name())
        };
        let _ = writeln!(out, "{name} {:<28} {}", theme.spec(role), role.description());
    }
    out
}
