//! Colors for files and directories as with `ls` (environment variable LS_COLORS).

use std::collections::HashMap;

/// Kind of a file system entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Dir,
    Symlink,
    Executable,
    File,
    Fifo,
    Socket,
    BlockDevice,
    CharDevice,
}

#[derive(Debug, Clone, Default)]
pub struct LsColors {
    /// "di" -> "01;34" etc.
    types: HashMap<String, String>,
    /// ".tar" -> "01;31" (from "*.tar=01;31")
    suffixes: Vec<(String, String)>,
}

impl LsColors {
    pub fn parse(spec: &str) -> Self {
        let mut colors = Self::default();
        for entry in spec.split(':') {
            let Some((key, value)) = entry.split_once('=') else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            match key.strip_prefix('*') {
                Some(suffix) => colors.suffixes.push((suffix.to_ascii_lowercase(), value.to_owned())),
                None => {
                    colors.types.insert(key.to_owned(), value.to_owned());
                }
            }
        }
        colors
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty() && self.suffixes.is_empty()
    }

    /// SGR sequence for an entry (name without path), as `ls` would choose it.
    pub fn style(&self, kind: FileKind, name: &str) -> Option<String> {
        let key = match kind {
            FileKind::Dir => "di",
            FileKind::Symlink => "ln",
            FileKind::Fifo => "pi",
            FileKind::Socket => "so",
            FileKind::BlockDevice => "bd",
            FileKind::CharDevice => "cd",
            FileKind::Executable => "ex",
            FileKind::File => "fi",
        };
        if kind != FileKind::File {
            if let Some(v) = self.types.get(key) {
                return Some(sgr(v));
            }
            if kind != FileKind::Executable {
                return None;
            }
        }
        let name = name.trim_end_matches('/').to_ascii_lowercase();
        self.suffixes
            .iter()
            .filter(|(suffix, _)| name.ends_with(suffix.as_str()))
            .max_by_key(|(suffix, _)| suffix.len())
            .map(|(_, v)| sgr(v))
            .or_else(|| self.types.get("fi").map(|v| sgr(v)))
    }
}

fn sgr(value: &str) -> String {
    format!("\x1b[{value}m")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = "rs=0:di=01;34:ln=01;36:ex=01;32:*.tar=01;31:*.tar.gz=01;35:*.md=00;33:fi=";

    #[test]
    fn kinds_and_suffixes() {
        let c = LsColors::parse(SPEC);
        assert_eq!(c.style(FileKind::Dir, "Desktop/").as_deref(), Some("\x1b[01;34m"));
        assert_eq!(c.style(FileKind::Symlink, "link").as_deref(), Some("\x1b[01;36m"));
        assert_eq!(c.style(FileKind::Executable, "run.sh").as_deref(), Some("\x1b[01;32m"));
        assert_eq!(c.style(FileKind::File, "a.tar").as_deref(), Some("\x1b[01;31m"));
        assert_eq!(c.style(FileKind::File, "a.TAR.GZ").as_deref(), Some("\x1b[01;35m"), "longest suffix");
        assert_eq!(c.style(FileKind::File, "plan.md").as_deref(), Some("\x1b[00;33m"));
        assert_eq!(c.style(FileKind::File, "notes.txt"), None, "fi= is empty");
        assert_eq!(c.style(FileKind::Fifo, "p"), None);
    }

    #[test]
    fn empty_spec() {
        assert!(LsColors::parse("").is_empty());
    }
}
