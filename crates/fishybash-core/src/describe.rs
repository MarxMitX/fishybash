//! Descriptions for the list: from `--help` output (options) and from
//! `whatis` (commands). Only the parsing lives here; the Bash module runs the
//! programs.

use std::collections::HashMap;

use crate::ansi;

/// Options and their descriptions from `--help` output, e.g.
///
/// ```text
///   -a, --all                  do not ignore entries starting with .
///       --block-size=SIZE      with -l, scale sizes by SIZE when printing them;
/// ```
///
/// If the description only starts on the next (further indented) line, that
/// line is taken. Only the first line of each description counts.
///
/// Control sequences are removed first: newer GNU coreutils (e.g. 9.11) mark
/// options bold and link them to the manual (OSC 8 hyperlinks).
pub fn parse_help(text: &str) -> HashMap<String, String> {
    let plain: Vec<String> = text.lines().map(ansi::strip).collect();
    let lines: Vec<&str> = plain.iter().map(String::as_str).collect();
    let mut map = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('-') {
            parse_option_line(&lines, i, &mut map);
        } else if (1..=12).contains(&indent(line)) {
            parse_subcommand_line(trimmed, &mut map);
        }
    }
    map
}

/// "-a, --all     description" (the description may be on the next line).
fn parse_option_line(lines: &[&str], i: usize, map: &mut HashMap<String, String>) {
    let line = lines[i];
    let (spec, desc) = split_spec(line.trim_start());
    let desc = if desc.is_empty() {
        match lines.get(i + 1) {
            Some(next) if indent(next) > indent(line) && !next.trim_start().starts_with('-') => next.trim(),
            _ => "",
        }
    } else {
        desc
    };
    if desc.is_empty() {
        return;
    }
    for token in spec.split([',', ' ', '|']) {
        let name = token.trim().split(['=', '[', '<']).next().unwrap_or("");
        if name.len() >= 2 && name.starts_with('-') && name != "--" {
            map.entry(name.to_owned()).or_insert_with(|| desc.to_owned());
        }
    }
}

/// Subcommands: "   add       Add file contents to the index" (git help -a),
/// "    build, b    Compile the current package" (cargo),
/// "  list - list packages based on package names" (apt).
/// The description must be on the same line.
fn parse_subcommand_line(trimmed: &str, map: &mut HashMap<String, String>) {
    let (spec, desc) = match split_spec(trimmed) {
        (spec, desc) if !desc.is_empty() => (spec, desc),
        _ => match trimmed.split_once(" - ") {
            Some((spec, desc)) => (spec.trim(), desc.trim()),
            None => return,
        },
    };
    // first word of each name: "status [PATTERN...]" -> "status" (systemctl)
    let names: Vec<&str> = spec.split(',').map(|n| n.split_whitespace().next().unwrap_or("")).collect();
    let valid = |n: &str| {
        n.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_:.".contains(c))
    };
    if desc.is_empty() || names.is_empty() || !names.iter().all(|n| valid(n)) {
        return;
    }
    for name in names {
        map.entry(name.to_owned()).or_insert_with(|| desc.to_owned());
    }
}

/// Splits "-a, --all     description" into the option part and the
/// description, which starts after at least two spaces or a tab.
fn split_spec(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        let two_spaces = bytes[i] == b' ' && bytes.get(i + 1) == Some(&b' ');
        if two_spaces || bytes[i] == b'\t' {
            return (&s[..i], s[i..].trim());
        }
    }
    (s, "")
}

fn indent(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

/// Short descriptions of commands from `whatis`:
/// "ls (1)               - list directory contents".
///
/// Only manual sections for commands count (1 user commands, 6 games,
/// 8 administration, including suffixes like "1ssl"): `basename (3)` describes
/// the C function, not the command – on systems without a page in section 1
/// (e.g. uutils coreutils) it must not be shown. With several matching
/// sections, the first one counts.
pub fn parse_whatis(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let Some((left, desc)) = line.split_once(" - ") else {
            continue;
        };
        let (name, section) = match left.split_once(" (") {
            Some((name, rest)) => (name.trim(), rest.split(')').next()),
            None => (left.trim(), None),
        };
        let command_section = section.is_none_or(|s| s.starts_with(['1', '6', '8']));
        if command_section && !name.is_empty() && !desc.trim().is_empty() {
            map.entry(name.to_owned()).or_insert_with(|| desc.trim().to_owned());
        }
    }
    map
}

/// Key of an option from a completion candidate (bash-completion appends `=`
/// to options that take an argument).
pub fn option_key(candidate: &str) -> &str {
    candidate.trim_end_matches('=')
}

#[cfg(test)]
mod tests {
    use super::*;

    const LS_HELP: &str = "\
Usage: ls [OPTION]... [FILE]...
List information about the FILEs (the current directory by default).

Mandatory arguments to long options are mandatory for short options too.
  -a, --all                  do not ignore entries starting with .
  -A, --almost-all           do not list implied . and ..
      --block-size=SIZE      with -l, scale sizes by SIZE when printing them;
                             e.g., '--block-size=M'; see SIZE format below
  -c                         with -lt: sort by, and show, ctime (time of last
      --color[=WHEN]         color the output WHEN; more info below
      --a-very-long-option-name-without-room
                             description on the next line
  - not an option, just a list item
";

    #[test]
    fn options_with_descriptions() {
        let m = parse_help(LS_HELP);
        assert_eq!(m["-a"], "do not ignore entries starting with .");
        assert_eq!(m["--all"], "do not ignore entries starting with .");
        assert_eq!(m["--block-size"], "with -l, scale sizes by SIZE when printing them;");
        assert_eq!(m["-c"], "with -lt: sort by, and show, ctime (time of last");
        assert_eq!(m["--color"], "color the output WHEN; more info below");
        assert_eq!(m["--a-very-long-option-name-without-room"], "description on the next line");
        assert!(!m.contains_key("-"), "a list bullet is not an option");
    }

    #[test]
    fn whatis_lines() {
        let m = parse_whatis(
            "ls (1)               - list directory contents\n\
             gitxyz: nothing appropriate.\n\
             printf (1)           - format and print data\n\
             printf (3)           - formatted output conversion\n",
        );
        assert_eq!(m["ls"], "list directory contents");
        assert_eq!(m["printf"], "format and print data");
        assert!(!m.contains_key("gitxyz"));
    }

    #[test]
    fn whatis_ignores_sections_that_are_not_commands() {
        // Ubuntu 26.04 (uutils coreutils): no page in section 1 for basename
        let m = parse_whatis(
            "basenc: nothing appropriate.\n\
             basename (3)         - parse pathname components\n\
             openssl (1ssl)       - OpenSSL command line program\n\
             mount (8)            - mount a filesystem\n\
             time (2)             - get time in seconds\n\
             time (1)             - run programs and summarize system resource usage\n",
        );
        assert!(!m.contains_key("basename"), "{m:?}");
        assert_eq!(m["openssl"], "OpenSSL command line program");
        assert_eq!(m["mount"], "mount a filesystem");
        assert_eq!(m["time"], "run programs and summarize system resource usage");
    }

    #[test]
    fn options_in_clap_style_help() {
        // uutils coreutils (Ubuntu 26.04): description on the following line,
        // values as <VALUE> or [=<VALUE>]
        let help = "\
Options:
      --help
          Print help information.
  -a, --all
          Do not ignore hidden files (files with names that start with '.').
  -A, --almost-all
          In a directory, do not ignore all file names that start with '.',
          only ignore '.' and '..'.
      --block-size <BLOCK_SIZE>
          scale sizes by BLOCK_SIZE when printing them
      --color[=<color>]
          Color output based on file type. [possible values: always, auto, never]
";
        let m = parse_help(help);
        assert_eq!(m["--all"], "Do not ignore hidden files (files with names that start with '.').");
        assert_eq!(m["-A"], "In a directory, do not ignore all file names that start with '.',");
        assert_eq!(m["--block-size"], "scale sizes by BLOCK_SIZE when printing them");
        assert_eq!(m["--color"], "Color output based on file type. [possible values: always, auto, never]");
        assert!(m.keys().all(|k| k.starts_with('-')), "description lines are not subcommands: {m:?}");
    }

    #[test]
    fn option_key_drops_trailing_equals() {
        assert_eq!(option_key("--block-size="), "--block-size");
        assert_eq!(option_key("-a"), "-a");
    }

    #[test]
    fn subcommands_from_help_listings() {
        let m = parse_help(
            "usage: git [-v | --version] <command> [<args>]\n\
             \n\
             Main Porcelain Commands\n   \
             add                     Add file contents to the index\n   \
             cherry-pick             Apply the changes introduced by some existing commits\n\
             \n\
             Commands:\n    \
             build, b    Compile the current package\n  \
             list - list packages based on package names\n  \
             status [PATTERN...|PID...]          Show runtime status of one or more units\n  \
             See also some text\n",
        );
        assert_eq!(m["add"], "Add file contents to the index");
        assert_eq!(m["cherry-pick"], "Apply the changes introduced by some existing commits");
        assert_eq!(m["build"], "Compile the current package");
        assert_eq!(m["b"], "Compile the current package");
        assert_eq!(m["list"], "list packages based on package names");
        assert_eq!(m["status"], "Show runtime status of one or more units");
        assert!(!m.contains_key("See"), "running text is not a subcommand");
    }

    #[test]
    fn options_with_hyperlinks_and_bold() {
        // GNU coreutils 9.11: option names bold and linked to the manual
        let help = "  \x1b]8;;https://www.gnu.org/software/coreutils/manual/coreutils.html#ls-a\x1b\\\
                    \x1b[1m-a, --all\x1b[0m\x1b]8;;\x1b\\\n\
                    \x20        do not ignore entries starting with .\n\
                    \x20 \x1b[1m-A, --almost-all\x1b[0m    do not list implied . and ..\n";
        let m = parse_help(help);
        assert_eq!(m["--all"], "do not ignore entries starting with .");
        assert_eq!(m["-a"], "do not ignore entries starting with .");
        assert_eq!(m["--almost-all"], "do not list implied . and ..");
    }

    #[test]
    fn continuation_lines_are_not_subcommands() {
        let m = parse_help(LS_HELP);
        assert!(m.keys().all(|k| k.starts_with('-')), "{m:?}");
    }
}
