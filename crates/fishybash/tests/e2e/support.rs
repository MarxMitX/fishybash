//! Test harness: starts a real interactive Bash in a pseudo-terminal, loads
//! fishyBash, types keys and inspects the screen through a terminal emulator
//! (vt100).

use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub use vt100::Color::{Default as Plain, Idx};

pub const ROWS: u16 = 20;
pub const COLS: u16 = 80;

// ---------- Keys ----------

pub const UP: &str = "\x1b[A";
pub const DOWN: &str = "\x1b[B";
pub const RIGHT: &str = "\x1b[C";
pub const LEFT: &str = "\x1b[D";
pub const SHIFT_TAB: &str = "\x1b[Z";
pub const BACKSPACE: &str = "\x7f";
pub const CTRL_C: &str = "\x03";
pub const CTRL_U: &str = "\x15";

// ---------- Programs ----------

/// Path of the built library. `cargo test` does not build the cdylib at its
/// final location, so run `cargo build -p fishybash` once and read the path from
/// Cargo's JSON messages (independent of the directory layout).
/// `FISHYBASH_SO=/path/libfishybash.so` tests a prebuilt library instead.
pub fn so_path() -> PathBuf {
    static SO: OnceLock<PathBuf> = OnceLock::new();
    SO.get_or_init(|| match std::env::var_os("FISHYBASH_SO") {
        Some(p) => p.into(),
        None => build_artifact("fishybash", "libfishybash.so"),
    })
    .clone()
}

/// Path of the `fishybash` program (package fishybash-cli), built like in `so_path`.
pub fn cli_path() -> PathBuf {
    static CLI: OnceLock<PathBuf> = OnceLock::new();
    CLI.get_or_init(|| build_artifact("fishybash-cli", "/fishybash")).clone()
}

/// `cargo build -p <package>` and the path of the output file ending in `suffix`.
fn build_artifact(package: &str, suffix: &str) -> PathBuf {
    let out = Command::new(env!("CARGO"))
        .args(["build", "-p", package, "--message-format=json-render-diagnostics"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stderr(Stdio::inherit())
        .output()
        .expect("start cargo build");
    assert!(out.status.success(), "cargo build -p {package} failed");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains(r#""reason":"compiler-artifact""#))
        .flat_map(|l| l.split('"').filter(|s| s.ends_with(suffix)).map(str::to_owned).collect::<Vec<_>>())
        .last()
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{suffix} not in the output of cargo build -p {package}"))
}

/// Directory of the real atuin program (PATH or ~/.atuin/bin), if any.
pub fn real_atuin_dir() -> Option<PathBuf> {
    let in_path =
        std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).find(|d| d.join("atuin").is_file()));
    in_path.or_else(|| {
        let d = PathBuf::from(std::env::var_os("HOME")?).join(".atuin/bin");
        d.join("atuin").is_file().then_some(d)
    })
}

/// Is the program in the test process's PATH?
pub fn has(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

// ---------- Terminal ----------

/// Directory tree as in the acceptance criteria.
fn fixture(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("fishybash-e2e-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    for d in ["Desktop/Images", "Desktop/Projects", "Documents", "Downloads"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    for f in ["Desktop/Projects/meeting.txt", "Desktop/Projects/plan.md"] {
        std::fs::write(home.join(f), "").unwrap();
    }
    for i in 1..=100 {
        std::fs::create_dir_all(home.join(format!("Music/Album-{i:03}"))).unwrap();
    }
    home
}

/// How a cell is rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub fg: vt100::Color,
    pub bg: vt100::Color,
    pub bold: bool,
    pub underline: bool,
}

/// Foreground color of the first character of `needle` in the cursor row.
pub fn fg(t: &Term, needle: &str) -> vt100::Color {
    t.style(needle, false).fg
}

pub struct Term {
    master: File,
    child: Child,
    parser: vt100::Parser,
    pending_esc: bool,
    pub home: PathBuf,
}

impl Term {
    /// Starts Bash with bash-completion and fishyBash. `before_enable` runs right
    /// before `enable -f` (e.g. to simulate existing key bindings).
    pub fn start(name: &str, before_enable: &str) -> Term {
        let enable = format!("{before_enable}\nenable -f '{}' fishybash", so_path().display());
        Self::start_raw(name, &enable)
    }

    /// Like `start`, but with `tail` instead of `enable -f` at the end of the
    /// rc file (e.g. to test `eval "$(fishybash init bash)"`).
    pub fn start_raw(name: &str, tail: &str) -> Term {
        let home = fixture(name);
        let rc = home.join(".fishybashrc");
        std::fs::write(
            &rc,
            format!(
                "PS1='$ '\n\
                 HISTFILE=/dev/null\n\
                 cd '{home}'\n\
                 . /usr/share/bash-completion/bash_completion\n\
                 history -s 'echo first-entry'\n\
                 history -s 'echo hello-world-in-the-history'\n\
                 history -s 'ls -la /etc'\n\
                 {tail}\n",
                home = home.display(),
            ),
        )
        .unwrap();

        let (mut m, mut s) = (0, 0);
        let ws = libc::winsize { ws_row: ROWS, ws_col: COLS, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: openpty writes two file descriptors; ws is valid.
        let rc_ok = unsafe {
            libc::openpty(&raw mut m, &raw mut s, std::ptr::null_mut(), std::ptr::null(), &raw const ws)
        };
        assert_eq!(rc_ok, 0, "openpty failed");
        // SAFETY: freshly opened descriptor owned only by us.
        let master = unsafe { File::from_raw_fd(m) };
        // SAFETY: as above.
        let slave = unsafe { OwnedFd::from_raw_fd(s) };

        let mut cmd = Command::new("bash");
        cmd.arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &home)
            .env("TERM", "xterm-256color")
            .env("LANG", "C.UTF-8")
            .env("INPUTRC", "/dev/null")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave));
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn().expect("start bash");
        drop(cmd); // close the slave descriptors in the test process

        let mut t = Term {
            master,
            child,
            parser: vt100::Parser::new(NonZeroU16::new(ROWS).unwrap(), NonZeroU16::new(COLS).unwrap(), 0),
            pending_esc: false,
            home,
        };
        t.settle(Duration::from_millis(500), Duration::from_secs(10));
        t
    }

    /// Reads output until nothing arrives for `quiet` (at most `max`).
    fn settle(&mut self, quiet: Duration, max: Duration) {
        let start = Instant::now();
        let mut last = Instant::now();
        let fd = self.master.as_raw_fd();
        let mut buf = [0u8; 8192];
        loop {
            let idle = last.elapsed();
            if idle >= quiet || start.elapsed() >= max {
                break;
            }
            let wait = i32::try_from((quiet - idle).as_millis()).unwrap_or(i32::MAX).max(1);
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            if unsafe { libc::poll(&raw mut pfd, 1, wait) } > 0 {
                match self.master.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        self.feed(&buf[..n]);
                        last = Instant::now();
                    }
                }
            }
        }
    }

    /// vt100 does not know IND (ESC D). IND is a plain line feed (one row
    /// down, scroll at the bottom, column unchanged), so translate it.
    fn feed(&mut self, data: &[u8]) {
        let mut out = Vec::with_capacity(data.len() + 1);
        let mut bytes = data.iter().copied().peekable();
        if std::mem::take(&mut self.pending_esc) {
            if bytes.peek() == Some(&b'D') {
                bytes.next();
                out.push(b'\n');
            } else {
                out.push(0x1b);
            }
        }
        while let Some(b) = bytes.next() {
            if b == 0x1b {
                match bytes.peek() {
                    None => {
                        self.pending_esc = true;
                        continue;
                    }
                    Some(b'D') => {
                        bytes.next();
                        out.push(b'\n');
                        continue;
                    }
                    _ => {}
                }
            }
            out.push(b);
        }
        self.parser.process(&out);
    }

    /// Sends keys and waits until the output settles.
    pub fn send(&mut self, keys: &str) {
        self.master.write_all(keys.as_bytes()).unwrap();
        self.settle(Duration::from_millis(250), Duration::from_secs(5));
    }

    /// Like `send`, but key by key (like a human typing).
    pub fn type_slowly(&mut self, keys: &str) {
        for c in keys.chars() {
            self.send(&c.to_string());
        }
    }

    /// Key by key, but faster than Readline reports idle time (0.1 s).
    pub fn type_quickly(&mut self, keys: &str) {
        for c in keys.chars() {
            self.master.write_all(c.to_string().as_bytes()).unwrap();
            self.settle(Duration::from_millis(20), Duration::from_millis(40));
        }
        self.settle(Duration::from_millis(250), Duration::from_secs(5));
    }

    /// Waits a fixed time while reading output (e.g. because Readline waits
    /// for more characters after ESC).
    pub fn wait(&mut self, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            self.settle(Duration::from_millis(50), until.saturating_duration_since(Instant::now()));
        }
        self.settle(Duration::from_millis(250), Duration::from_secs(5));
    }

    /// Changes the window size like a terminal does when its window is
    /// resized: the kernel then sends SIGWINCH to Bash. The emulator keeps its
    /// contents (no reflow).
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: valid descriptor and winsize.
        let rc = unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &raw const ws) };
        assert_eq!(rc, 0, "TIOCSWINSZ failed");
        self.parser.set_size(NonZeroU16::new(rows).unwrap(), NonZeroU16::new(cols).unwrap());
        self.settle(Duration::from_millis(250), Duration::from_secs(5));
    }

    /// Writes over the emulator's screen without Bash knowing (e.g. to see
    /// whether a row is drawn again). Row is 0-based.
    pub fn scribble(&mut self, row: u16, text: &str) {
        self.parser.process(format!("\x1b7\x1b[{};1H\x1b[2K{text}\x1b8", row + 1).as_bytes());
    }

    /// Rendering of the first character of `needle`, searched in the cursor
    /// row (`below = false`) or below it (`below = true`, the list).
    pub fn style(&self, needle: &str, below: bool) -> Style {
        let cur = self.cursor().0 as usize;
        let rows = self.rows();
        let range = if below { cur + 1..rows.len() } else { cur..cur + 1 };
        for r in range {
            if let Some(i) = rows[r].find(needle) {
                let c = rows[r][..i].chars().count() as u16;
                let cell = self.parser.screen().cell(r as u16, c).expect("cell");
                return Style {
                    fg: cell.fgcolor(),
                    bg: cell.bgcolor(),
                    bold: cell.bold(),
                    underline: cell.underline(),
                };
            }
        }
        panic!("'{needle}' not found\n{}", self.dump());
    }

    /// Foreground color of a cell.
    pub fn fg_at(&self, row: u16, col: u16) -> Option<vt100::Color> {
        self.parser.screen().cell(row, col).map(vt100::Cell::fgcolor)
    }

    pub fn rows(&self) -> Vec<String> {
        self.parser.screen().rows(0, COLS).map(|r| r.trim_end().to_owned()).collect()
    }

    pub fn cursor(&self) -> (u16, u16) {
        self.parser.screen().cursor_position()
    }

    pub fn cursor_line(&self) -> String {
        self.rows()[self.cursor().0 as usize].clone()
    }

    /// Row directly below the cursor (where the list is).
    pub fn line_below(&self) -> String {
        self.rows().get(self.cursor().0 as usize + 1).cloned().unwrap_or_default()
    }

    pub fn find(&self, needle: &str) -> Option<(u16, u16)> {
        self.rows()
            .iter()
            .enumerate()
            .find_map(|(r, line)| line.find(needle).map(|i| (r as u16, line[..i].chars().count() as u16)))
    }

    /// Is the list entry `needle` (searched below the input row) highlighted?
    pub fn is_inverse(&self, needle: &str) -> bool {
        let below = self.cursor().0 as usize + 1;
        let (r, c) = self
            .rows()
            .iter()
            .enumerate()
            .skip(below)
            .find_map(|(r, line)| line.find(needle).map(|i| (r as u16, line[..i].chars().count() as u16)))
            .unwrap_or_else(|| panic!("'{needle}' not in the list\n{}", self.dump()));
        self.parser.screen().cell(r, c).is_some_and(vt100::Cell::inverse)
    }

    pub fn any_inverse(&self) -> bool {
        (0..ROWS)
            .any(|r| (0..COLS).any(|c| self.parser.screen().cell(r, c).is_some_and(vt100::Cell::inverse)))
    }

    /// Grey = SGR 90 = color index 8 ("bright black").
    pub fn is_grey(&self, row: u16, col: u16) -> bool {
        self.fg_at(row, col) == Some(Idx(8))
    }

    /// The screen as text (cursor shown as ▏) for failure messages.
    pub fn dump(&self) -> String {
        let (cr, cc) = self.cursor();
        let mut out = String::from("── screen ──\n");
        for (r, line) in self.rows().iter().enumerate() {
            let mut l = line.clone();
            if r as u16 == cr {
                let pad = (cc as usize).saturating_sub(l.chars().count());
                l.extend(std::iter::repeat_n(' ', pad));
                let byte = l.char_indices().nth(cc as usize).map_or(l.len(), |(i, _)| i);
                l.insert(byte, '▏');
            }
            let _ = writeln!(out, "│{l}");
        }
        out
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}
