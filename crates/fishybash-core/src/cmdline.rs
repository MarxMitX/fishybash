//! Rough analysis of the command line before the word being completed.

/// What is being completed?
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Context {
    /// The first word of a command, i.e. a command name.
    CommandName,
    /// An argument of the given command; `index` counts the non-option
    /// arguments before it (0 = first argument, e.g. a subcommand as in git).
    Argument { command: String, index: usize },
}

/// Words that are followed by another command name.
const PREFIXES: &[&str] = &[
    "sudo", "doas", "env", "command", "builtin", "exec", "time", "nice", "nohup", "if", "then", "else",
    "elif", "do", "while", "until", "!",
];

/// Determines the context from the text before the current word.
///
/// The current simple command starts after the last unquoted `;`, `|`, `&`,
/// `(`, `)`, `{`, `}`, `` ` `` or newline. Leading variable assignments
/// (`LANG=C`) and prefixes like `sudo` are skipped.
pub fn context(before: &str) -> Context {
    let mut start = 0;
    let (mut single, mut double, mut escaped) = (false, false, false);
    for (i, c) in before.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if !single => escaped = true,
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            ';' | '|' | '&' | '(' | ')' | '{' | '}' | '`' | '\n' if !single && !double => {
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }

    let mut tokens = before[start..].split_whitespace().peekable();
    while let Some(&t) = tokens.peek() {
        if is_assignment(t) {
            tokens.next();
        } else if PREFIXES.contains(&t) {
            tokens.next();
            while tokens.peek().is_some_and(|o| o.starts_with('-')) {
                tokens.next(); // options of the prefix, e.g. "nice -n"
            }
        } else {
            break;
        }
    }
    match tokens.next() {
        None => Context::CommandName,
        Some(cmd) => Context::Argument {
            command: cmd.to_owned(),
            index: tokens.filter(|t| !t.starts_with('-')).count(),
        },
    }
}

/// Splits the text up to the cursor into (before, current word). The word
/// starts after the last unquoted whitespace or separator.
pub fn split_word(text: &str) -> (&str, &str) {
    let mut start = 0;
    let (mut single, mut double, mut escaped) = (false, false, false);
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if !single => escaped = true,
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            c if !single && !double && (c.is_whitespace() || ";|&()<>`".contains(c)) => {
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    text.split_at(start)
}

fn is_assignment(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Command whose argument is completed (None = command name).
    fn cmd(before: &str) -> Option<String> {
        match context(before) {
            Context::Argument { command, .. } => Some(command),
            Context::CommandName => None,
        }
    }

    fn index(before: &str) -> Option<usize> {
        match context(before) {
            Context::Argument { index, .. } => Some(index),
            Context::CommandName => None,
        }
    }

    #[test]
    fn first_word_is_a_command_name() {
        for before in ["", "  ", "ls | ", "make && ", "LANG=C ", "sudo ", "echo $("] {
            assert_eq!(context(before), Context::CommandName, "{before:?}");
        }
    }

    #[test]
    fn later_words_are_arguments() {
        assert_eq!(cmd("ls ").as_deref(), Some("ls"));
        assert_eq!(cmd("ls -l ").as_deref(), Some("ls"));
        assert_eq!(cmd("sudo apt ").as_deref(), Some("apt"));
        assert_eq!(cmd("LANG=C sort ").as_deref(), Some("sort"));
        assert_eq!(cmd("cat x | grep ").as_deref(), Some("grep"));
        assert_eq!(cmd("nice -n 5 ").as_deref(), Some("5"), "simple heuristic");
    }

    #[test]
    fn argument_index_skips_options() {
        assert_eq!(index("git "), Some(0));
        assert_eq!(index("git -p "), Some(0));
        assert_eq!(index("git checkout "), Some(1));
        assert_eq!(index("cargo build --release "), Some(1));
    }

    #[test]
    fn split_word_at_last_unquoted_break() {
        assert_eq!(split_word("ls --al"), ("ls ", "--al"));
        assert_eq!(split_word("ls "), ("ls ", ""));
        assert_eq!(split_word("gi"), ("", "gi"));
        assert_eq!(split_word("cd My\\ Do"), ("cd ", "My\\ Do"));
        assert_eq!(split_word("echo a|gr"), ("echo a|", "gr"));
    }

    #[test]
    fn separators_inside_quotes_do_not_count() {
        assert_eq!(cmd("echo 'a;b' ").as_deref(), Some("echo"));
        assert_eq!(cmd("echo \"a|b\" ").as_deref(), Some("echo"));
        assert_eq!(cmd("echo a\\;b ").as_deref(), Some("echo"));
    }
}
