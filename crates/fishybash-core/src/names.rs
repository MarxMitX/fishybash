//! File system information and display names for completion candidates.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::lscolors::FileKind;

/// What fishyBash needs to know about a file candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    /// Kind of the entry itself (for the color, as with `ls`).
    pub kind: FileKind,
    /// Is it a directory, following symlinks? (for the trailing "/")
    pub is_dir: bool,
}

/// Inspects a candidate (relative to the shell's current directory, `~`
/// allowed). Only symlinks need a second lookup.
pub fn file_info(candidate: &[u8], home: Option<&Path>) -> Option<FileInfo> {
    let path = expand_tilde(candidate, home);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    let ft = meta.file_type();
    let kind = if ft.is_symlink() {
        FileKind::Symlink
    } else if ft.is_dir() {
        FileKind::Dir
    } else if ft.is_fifo() {
        FileKind::Fifo
    } else if ft.is_socket() {
        FileKind::Socket
    } else if ft.is_block_device() {
        FileKind::BlockDevice
    } else if ft.is_char_device() {
        FileKind::CharDevice
    } else if meta.permissions().mode() & 0o111 != 0 {
        FileKind::Executable
    } else {
        FileKind::File
    };
    let is_dir = match kind {
        FileKind::Dir => true,
        FileKind::Symlink => std::fs::metadata(&path).is_ok_and(|m| m.is_dir()),
        _ => false,
    };
    Some(FileInfo { kind, is_dir })
}

/// Is the candidate a directory (following symlinks)?
pub fn is_dir(candidate: &[u8], home: Option<&Path>) -> bool {
    std::fs::metadata(expand_tilde(candidate, home)).is_ok_and(|m| m.is_dir())
}

/// Text of a candidate for the list.
///
/// For file names, only the last path component is shown, as Readline does,
/// and directories get a `/` ("Desktop/Projects" -> "Projects/"). Other
/// candidates stay as they are – except for a trailing space that some
/// completions (e.g. git) add.
pub fn display_name(candidate: &[u8], filenames: bool, is_dir: bool) -> String {
    let text = String::from_utf8_lossy(candidate);
    if !filenames {
        return text.trim_end().to_owned();
    }
    let base = last_component(&text);
    if base.is_empty() {
        "/".into()
    } else if is_dir {
        format!("{base}/")
    } else {
        base.to_owned()
    }
}

/// Last path component without trailing "/" ("Desktop/Projects/" -> "Projects").
pub fn last_component(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Replaces a leading `~` or `~/…` with `home`.
pub fn expand_tilde(c: &[u8], home: Option<&Path>) -> PathBuf {
    match (c, home) {
        ([b'~'], Some(h)) => h.to_path_buf(),
        ([b'~', b'/', rest @ ..], Some(h)) => h.join(OsStr::from_bytes(rest)),
        _ => PathBuf::from(OsStr::from_bytes(c)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn fixture() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fishybash-names-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Desktop/Projects")).unwrap();
        std::fs::write(dir.join("Desktop/notes.txt"), "").unwrap();
        let _ = std::os::unix::fs::symlink(dir.join("Desktop"), dir.join("link"));
        dir
    }

    #[test]
    fn file_info_follows_symlinks_only_for_is_dir() {
        let d = fixture();
        let p = |rel: &str| d.join(rel).into_os_string().into_vec();
        let dir = file_info(&p("Desktop/Projects"), None).unwrap();
        assert_eq!((dir.kind, dir.is_dir), (FileKind::Dir, true));
        let file = file_info(&p("Desktop/notes.txt"), None).unwrap();
        assert_eq!((file.kind, file.is_dir), (FileKind::File, false));
        let link = file_info(&p("link"), None).unwrap();
        assert_eq!((link.kind, link.is_dir), (FileKind::Symlink, true));
        assert_eq!(file_info(&p("missing"), None), None);
        assert!(file_info(b"~/Desktop", Some(&d)).is_some_and(|i| i.is_dir), "~ is expanded");
    }

    #[test]
    fn filenames_show_last_component_and_mark_directories() {
        assert_eq!(display_name(b"Desktop/Projects", true, true), "Projects/");
        assert_eq!(display_name(b"Desktop/notes.txt", true, false), "notes.txt");
        assert_eq!(display_name(b"Desktop/", true, true), "Desktop/");
        assert_eq!(display_name(b"/", true, true), "/");
    }

    #[test]
    fn non_filenames_are_shown_verbatim() {
        assert_eq!(display_name(b"checkout", false, false), "checkout");
        assert_eq!(display_name(b"a/b", false, false), "a/b");
        assert_eq!(display_name(b"status ", false, false), "status");
    }

    #[test]
    fn last_component_of_paths() {
        assert_eq!(last_component("Music/Album-"), "Album-");
        assert_eq!(last_component("Desktop/"), "Desktop");
        assert_eq!(last_component("a"), "a");
        assert_eq!(last_component("/"), "");
    }
}
