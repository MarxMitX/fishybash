//! atuin as a source for the grey suggestion.
//!
//! atuin knows the directory and exit status of every command. Like fish,
//! fishyBash prefers what already succeeded in the current directory, otherwise
//! the newest successful command anywhere. Failed commands (typos) are never
//! suggested.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process;

const TIMEOUT: Duration = Duration::from_millis(500);

/// atuin in the shell's PATH or at the installer's default location.
pub fn binary() -> Option<PathBuf> {
    process::find_in_path("atuin").or_else(|| {
        let p = process::home()?.join(".atuin/bin/atuin");
        process::is_executable(&p).then_some(p)
    })
}

/// Is atuin recording this shell? (set by `atuin init bash`)
pub fn recording() -> bool {
    std::env::var_os("ATUIN_SESSION").is_some_and(|v| !v.is_empty())
}

pub enum Answer {
    /// missing rest of the line
    Found(Vec<u8>),
    Nothing,
    /// atuin did not run (error, timeout)
    Failed,
}

/// Newest successful command starting with `line`: first in the current
/// directory, then anywhere.
pub fn suggestion(bin: &Path, line: &[u8]) -> Answer {
    let Ok(query) = std::str::from_utf8(line) else {
        return Answer::Nothing;
    };
    for filter in ["directory", "global"] {
        let args = [
            "search",
            "--cmd-only",
            "--print0",
            "--search-mode",
            "prefix",
            "--filter-mode",
            filter,
            "--exit",
            "0",
            "--limit",
            "20",
            "--",
            query,
        ];
        let Some(out) = process::output(bin, &args, TIMEOUT) else {
            return Answer::Failed;
        };
        // atuin returns the newest matches, but oldest first, so search from
        // the end. The prefix search ignores case (SQL LIKE): only take
        // matches that really start with the line.
        let found = out
            .split('\0')
            .rev()
            .map(|c| c.strip_suffix('\n').unwrap_or(c))
            .find(|c| c.len() > query.len() && c.starts_with(query));
        if let Some(cmd) = found {
            return Answer::Found(cmd.as_bytes()[line.len()..].to_vec());
        }
    }
    Answer::Nothing
}
