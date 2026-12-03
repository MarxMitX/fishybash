//! `fishybash` – activates fishyBash in Bash, the way starship or atuin do it:
//!
//! ```bash
//! eval "$(fishybash init bash)"     # at the end of ~/.bashrc
//! ```
//!
//! `fishybash init bash` only prints a short Bash snippet that loads the library
//! `libfishybash.so` via `enable -f`. Once loaded, the builtin of the same name
//! shadows this program; running `eval "$(fishybash init bash)"` again (e.g. when
//! .bashrc is sourced again) reaches the builtin and does nothing.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const LIB: &str = "libfishybash.so";

const USAGE: &str = "\
fishyBash – fish-style autosuggestions and completion for Bash

Usage:
  eval \"$(fishybash init bash)\"   activate fishyBash in the current shell
                                  (permanently: put this line at the end of ~/.bashrc)
  fishybash lib-path              show the path of the library to load
  fishybash --version             show the version

The library is searched in: $FISHYBASH_LIB, <bin>/../lib/fishybash/libfishybash.so,
<bin>/libfishybash.so (build directory).";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["init", "bash"] => match find_library() {
            Ok(lib) => {
                print!("{}", init_bash(&lib));
                ExitCode::SUCCESS
            }
            Err(msg) => {
                // Nothing on stdout, so `eval` stays harmless.
                eprintln!("fishybash: {msg}");
                ExitCode::FAILURE
            }
        },
        ["init", shell] => {
            eprintln!("fishybash: '{shell}' is not supported – fishyBash is for bash only");
            ExitCode::from(2)
        }
        ["lib-path"] => match find_library() {
            Ok(lib) => {
                println!("{}", lib.display());
                ExitCode::SUCCESS
            }
            Err(msg) => {
                eprintln!("fishybash: {msg}");
                ExitCode::FAILURE
            }
        },
        ["--version" | "-V" | "version"] => {
            println!("fishyBash {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [] | ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Finds `libfishybash.so`: `$FISHYBASH_LIB` first, then next to the program.
fn find_library() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("FISHYBASH_LIB") {
        let p = PathBuf::from(p);
        return if p.is_file() {
            Ok(p)
        } else {
            Err(format!("FISHYBASH_LIB points to '{}', but the file does not exist", p.display()))
        };
    }
    let exe = std::env::current_exe().map_err(|e| format!("cannot determine own path: {e}"))?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent().ok_or("cannot determine own directory")?;
    candidates(dir)
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.canonicalize().unwrap_or(p))
        .ok_or_else(|| format!("{LIB} not found (searched: {})", list(&candidates(dir))))
}

/// Possible locations, relative to the program's directory: installed
/// (`<prefix>/bin` + `<prefix>/lib/fishybash`) or a Cargo build (`target/release`).
fn candidates(bin_dir: &Path) -> Vec<PathBuf> {
    vec![bin_dir.join("../lib/fishybash").join(LIB), bin_dir.join(LIB)]
}

fn list(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
}

/// The snippet for `eval`. Loads only in interactive shells and only if the
/// builtin is not loaded yet (`builtin fishybash` fails then – no subshell, so
/// shell startup stays fast).
fn init_bash(lib: &Path) -> String {
    let lib = shell_quote(&lib.display().to_string());
    format!(
        "# fishyBash – fish-style autosuggestions and completion for Bash\n\
         if [[ $- == *i* ]] && ! builtin fishybash --version >/dev/null 2>&1; then\n    \
             enable -f {lib} fishybash || echo \"fishybash: could not load \"{lib} >&2\n\
         fi\n"
    )
}

/// Wraps in single quotes (safe for arbitrary paths).
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_is_safe_for_odd_paths() {
        assert_eq!(shell_quote("/a b/lib.so"), "'/a b/lib.so'");
        assert_eq!(shell_quote("/it's/lib.so"), r"'/it'\''s/lib.so'");
    }

    #[test]
    fn snippet_loads_only_once_and_only_interactively() {
        let s = init_bash(Path::new("/opt/fishybash/lib/fishybash/libfishybash.so"));
        assert!(
            s.contains("if [[ $- == *i* ]] && ! builtin fishybash --version >/dev/null 2>&1; then"),
            "{s}"
        );
        assert!(s.contains("enable -f '/opt/fishybash/lib/fishybash/libfishybash.so' fishybash"), "{s}");
    }

    #[test]
    fn installed_layout_comes_before_build_dir() {
        let c = candidates(Path::new("/home/x/.local/bin"));
        assert_eq!(c[0], Path::new("/home/x/.local/bin/../lib/fishybash/libfishybash.so"));
        assert_eq!(c[1], Path::new("/home/x/.local/bin/libfishybash.so"));
    }
}
