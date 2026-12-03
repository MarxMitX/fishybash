//! Colors for files and directories in the list: like `ls` (LS_COLORS), like
//! eza, or none (`fishybash file-colors ls|eza|off`).
//!
//! For eza, eza itself is asked (`eza --color=always`). That way the colors
//! match exactly, including EZA_COLORS, LS_COLORS, theme.yml and eza's own
//! file types (images, archives, source code, build files …).

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use fishybash_core::lscolors::{FileKind, LsColors};
use fishybash_core::{ansi, names};

use crate::process;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileColors {
    Ls,
    Eza,
    Off,
}

impl FileColors {
    pub fn name(self) -> &'static str {
        match self {
            FileColors::Ls => "ls",
            FileColors::Eza => "eza",
            FileColors::Off => "off",
        }
    }
}

/// Only ask eza for lists of manageable size.
const MAX_EZA: usize = 2000;
const TIMEOUT: Duration = Duration::from_millis(500);

/// Color (SGR) for every candidate. `names` are the display names, `kinds`
/// the file types (if known).
pub fn colors(
    keys: &[Vec<u8>],
    names: &[String],
    kinds: &[Option<FileKind>],
    mode: FileColors,
) -> Vec<Option<String>> {
    let eza = match mode {
        FileColors::Off => return vec![None; keys.len()],
        FileColors::Eza => eza_colors(keys).unwrap_or_default(),
        FileColors::Ls => HashMap::new(),
    };
    let ls = LsColors::parse(&std::env::var("LS_COLORS").unwrap_or_default());
    keys.iter()
        .zip(names)
        .zip(kinds)
        .map(|((key, name), kind)| eza.get(key).cloned().or_else(|| kind.and_then(|k| ls.style(k, name))))
        .collect()
}

/// Asks eza for the candidates' colors (path -> SGR).
fn eza_colors(keys: &[Vec<u8>]) -> Option<HashMap<Vec<u8>, String>> {
    if keys.is_empty() || keys.len() > MAX_EZA {
        return None;
    }
    let eza = process::find_in_path("eza")?;
    // eza does not know "~": pass expanded paths, then map the results back
    let home = process::home();
    let paths: Vec<String> =
        keys.iter().map(|k| names::expand_tilde(k, home.as_deref()).to_string_lossy().into_owned()).collect();
    let out = run_eza(&eza, &["--no-quotes", "--icons=never"], &paths)
        // older eza versions do not know --no-quotes/--icons
        .or_else(|| run_eza(&eza, &[], &paths))?;
    let lines: Vec<_> = out.lines().map(ansi::styled_chars).collect();
    Some(
        keys.iter()
            .zip(&paths)
            .filter_map(|(k, p)| ansi::eza_style(&lines, p).map(|s| (k.clone(), s)))
            .collect(),
    )
}

fn run_eza(eza: &Path, extra: &[&str], paths: &[String]) -> Option<String> {
    let mut args = vec!["--color=always", "--oneline", "--list-dirs"];
    args.extend_from_slice(extra);
    args.push("--");
    args.extend(paths.iter().map(String::as_str));
    process::output(eza, &args, TIMEOUT).filter(|o| !o.is_empty())
}

/// Is eza installed (in the shell's PATH)?
pub fn eza_available() -> bool {
    process::find_in_path("eza").is_some()
}
