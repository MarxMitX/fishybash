//! The shell's environment and external programs (whatis, `--help`, eza, atuin).
//!
//! Two peculiarities inside the Bash process:
//! * The environment of Rust's `Command` dates from Bash's startup. Current
//!   values (e.g. a PATH extended in .bashrc) are fetched via `getenv`, which
//!   inside the Bash process returns Bash's own (exported) variables.
//! * Bash reaps terminated children in its SIGCHLD handler. To keep it from
//!   reaping ours, SIGCHLD stays blocked until we have waited ourselves;
//!   afterwards Bash's handler sees nothing of our child.

use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Variables passed to external programs with their current value.
const VARS: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "MANPATH",
    "NO_COLOR",
    // colors and themes for eza
    "LS_COLORS",
    "EZA_COLORS",
    "EXA_COLORS",
    "EZA_CONFIG_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    // atuin: session and custom paths
    "ATUIN_SESSION",
    "ATUIN_CONFIG_DIR",
    "ATUIN_DB_PATH",
];

/// At most this much output is read.
const MAX_OUTPUT: u64 = 1 << 20;

/// The shell's HOME.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Looks up an executable in the shell's current PATH.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| is_executable(p))
}

pub fn is_executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Runs `program args` with a time limit and returns its standard output if
/// the program finished in time (exit status is ignored).
pub fn output(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    // SAFETY: sigset_t is plain data; zeroed it is valid (empty).
    let (mut block, mut old): (libc::sigset_t, libc::sigset_t) =
        unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
    // SAFETY: pointers to valid local sigset_t values; the mask only affects this thread.
    unsafe {
        libc::sigemptyset(&raw mut block);
        libc::sigaddset(&raw mut block, libc::SIGCHLD);
        libc::pthread_sigmask(libc::SIG_BLOCK, &raw const block, &raw mut old);
    }
    let result = run(program, args, timeout);
    // SAFETY: restores this thread's previous mask.
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &raw const old, std::ptr::null_mut()) };
    result
}

fn run(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    for var in VARS {
        match std::env::var_os(var) {
            Some(v) => cmd.env(var, v),
            None => cmd.env_remove(var),
        };
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // Read in a separate thread so a full pipe cannot block the child.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout).take(MAX_OUTPUT).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    // Grandchildren might keep the pipe open: don't wait forever.
    let buf = rx.recv_timeout(Duration::from_millis(100)).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}
