//! Syntax highlighting of the input line, as in fish.
//!
//! A deliberately simple Bash lexer: it recognizes commands, keywords,
//! arguments, options, quoting, expansions (including nested `$(…)`),
//! redirections, separators and comments. Whether a command exists or an
//! argument is a path is decided by a [`Resolver`] – in the Bash module, it
//! asks Bash itself (builtins, functions, aliases) and the PATH.

use crate::theme::Role;

/// A colored section of the line (byte positions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub role: Role,
    /// additionally mark as a valid path (underline)
    pub path: bool,
}

pub trait Resolver {
    /// Does this command exist (builtin, function, alias, program)?
    fn is_command(&self, name: &str) -> bool;
    /// Is the word an existing path or the beginning of one?
    fn is_path(&self, word: &str) -> bool;
}

const KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "case", "esac", "for", "select", "while", "until", "do", "done",
    "function", "time", "coproc", "{", "}", "!", "[[",
];
/// These keywords are followed by another command.
const THEN_COMMAND: &[&str] =
    &["if", "then", "else", "elif", "while", "until", "do", "time", "coproc", "{", "!"];
/// These keywords are followed by a name (variable, word, function name).
const THEN_NAME: &[&str] = &["for", "select", "case", "function"];
/// These commands are followed by another command (options in between allowed).
const PREFIX_COMMANDS: &[&str] =
    &["sudo", "doas", "env", "command", "builtin", "exec", "nohup", "nice", "xargs"];
/// Redirection operators, longest first.
const REDIRECTIONS: &[&str] = &["&>>", "<<<", "<<-", "&>", "<<", "<>", "<&", ">>", ">&", ">|", "<", ">"];

pub fn highlight(line: &str, resolver: &dyn Resolver) -> Vec<Span> {
    let mut lx = Lexer { s: line, pos: 0, spans: Vec::new(), r: resolver };
    lx.commands(None);
    let mut spans = lx.spans;
    spans.sort_by_key(|s| s.start);
    // merge adjacent identical sections
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for s in spans {
        match merged.last_mut() {
            Some(last) if last.end == s.start && last.role == s.role && last.path == s.path => {
                last.end = s.end
            }
            _ => merged.push(s),
        }
    }
    merged
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Expect {
    Command,
    Name,
    Args,
}

/// A word that was read.
struct Word {
    start: usize,
    end: usize,
    /// without quoting (for the command and path checks)
    plain: String,
    /// contains $… or `…` (value only known at run time)
    expanded: bool,
    /// contains * or ?
    glob: bool,
    /// parts with their own color; `None` = already emitted (nested)
    parts: Vec<(usize, usize, Option<Role>)>,
}

struct Lexer<'a> {
    s: &'a str,
    pos: usize,
    spans: Vec<Span>,
    r: &'a dyn Resolver,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.pos..].chars().next()
    }

    fn starts(&self, pat: &str) -> bool {
        self.s[self.pos..].starts_with(pat)
    }

    fn push(&mut self, start: usize, end: usize, role: Role, path: bool) {
        if start < end {
            self.spans.push(Span { start, end, role, path });
        }
    }

    /// Reads commands up to the end of the line or up to `close` (not consumed).
    fn commands(&mut self, close: Option<char>) {
        let mut expect = Expect::Command;
        let mut in_allowed = false; // "in" may follow for/select/case
        let mut after_prefix = false; // after sudo & co.: options, then a command
        let mut depth = 0usize; // open "(" within this level
        while let Some(c) = self.peek() {
            let start = self.pos;
            if Some(c) == close && (c != ')' || depth == 0) {
                return;
            }
            match c {
                ' ' | '\t' => self.pos += 1,
                '<' | '>' if self.starts("<(") || self.starts(">(") => {
                    // process substitution <(…) counts as an argument
                    self.substitution(2, ')');
                    expect = if expect == Expect::Command { Expect::Args } else { expect };
                }
                '\n' | ';' | '|' | '&' | '(' | ')' if !self.starts("&>") => {
                    let len = ["&&", "||", ";;&", ";;", ";&", "|&"]
                        .iter()
                        .find(|op| self.starts(op))
                        .map_or(1, |op| op.len());
                    self.pos += len;
                    self.push(start, self.pos, Role::End, false);
                    match c {
                        '(' => depth += 1,
                        ')' => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                    expect = if c == ')' { Expect::Args } else { Expect::Command };
                    in_allowed = false;
                    after_prefix = false;
                }
                '#' => {
                    let end = self.s[self.pos..].find('\n').map_or(self.s.len(), |i| self.pos + i);
                    self.push(start, end, Role::Comment, false);
                    self.pos = end;
                }
                _ if self.redirection().is_some() => {
                    let len = self.redirection().unwrap_or(1);
                    self.pos += len;
                    let mut has_target = false;
                    if self.s[start..self.pos].ends_with('&') {
                        // >&2, <&-: the target belongs to the operator
                        while self.peek().is_some_and(|d| d.is_ascii_digit() || d == '-') {
                            self.pos += 1;
                            has_target = true;
                        }
                    }
                    self.push(start, self.pos, Role::Redirection, false);
                    if !has_target {
                        while self.peek().is_some_and(|d| d == ' ' || d == '\t') {
                            self.pos += 1;
                        }
                        if self.peek().is_some_and(|d| !"\n;|&()<>#".contains(d)) {
                            let w = self.word(close);
                            let path = self.path_like(&w);
                            self.fill(&w, Role::Param, path);
                        }
                    }
                }
                _ => {
                    let w = self.word(close);
                    let raw = &self.s[w.start..w.end];
                    let literal = !w.expanded && w.parts.is_empty();
                    let (role, path) = match expect {
                        Expect::Command if is_assignment(raw) => (Role::Param, false),
                        Expect::Command if literal && KEYWORDS.contains(&raw) => {
                            expect = if THEN_COMMAND.contains(&raw) {
                                Expect::Command
                            } else if THEN_NAME.contains(&raw) {
                                in_allowed = raw != "function";
                                Expect::Name
                            } else {
                                Expect::Args
                            };
                            (Role::Keyword, false)
                        }
                        Expect::Command if after_prefix && raw.starts_with('-') => (Role::Option, false),
                        Expect::Command => {
                            let known = w.expanded || self.r.is_command(&w.plain);
                            after_prefix = PREFIX_COMMANDS.contains(&w.plain.as_str());
                            expect = if after_prefix { Expect::Command } else { Expect::Args };
                            (if known { Role::Command } else { Role::Error }, false)
                        }
                        Expect::Name => {
                            expect = Expect::Args;
                            (Role::Param, false)
                        }
                        Expect::Args if literal && in_allowed && raw == "in" => {
                            in_allowed = false;
                            (Role::Keyword, false)
                        }
                        Expect::Args if literal && raw == "]]" => (Role::Keyword, false),
                        Expect::Args if raw.starts_with('-') => (Role::Option, false),
                        Expect::Args => (Role::Param, self.path_like(&w)),
                    };
                    self.fill(&w, role, path);
                }
            }
        }
    }

    /// Length of a redirection operator at the current position (with a leading fd number).
    fn redirection(&self) -> Option<usize> {
        let rest = &self.s[self.pos..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        REDIRECTIONS.iter().find(|op| rest[digits..].starts_with(*op)).map(|op| digits + op.len())
    }

    fn path_like(&self, w: &Word) -> bool {
        !w.expanded && !w.glob && !w.plain.is_empty() && self.r.is_path(&w.plain)
    }

    /// Emits the parts of the word with their own color, the rest in `role`.
    fn fill(&mut self, w: &Word, role: Role, path: bool) {
        let mut at = w.start;
        for &(s, e, part) in &w.parts {
            self.push(at, s, role, path);
            if let Some(r) = part {
                self.push(s, e, r, false);
            }
            at = e;
        }
        self.push(at, w.end, role, path);
    }

    /// Reads a word up to unquoted whitespace or a metacharacter.
    fn word(&mut self, close: Option<char>) -> Word {
        let mut w = Word {
            start: self.pos,
            end: self.pos,
            plain: String::new(),
            expanded: false,
            glob: false,
            parts: Vec::new(),
        };
        while let Some(c) = self.peek() {
            if Some(c) == close {
                break;
            }
            match c {
                ' ' | '\t' | '\n' | ';' | '|' | '&' | '(' | ')' | '<' | '>' => break,
                '\\' => {
                    let s = self.pos;
                    self.pos += 1;
                    if let Some(n) = self.peek() {
                        self.pos += n.len_utf8();
                        w.plain.push(n);
                    }
                    w.parts.push((s, self.pos, Some(Role::Escape)));
                }
                '\'' => {
                    let s = self.pos;
                    self.pos += 1;
                    let end = self.s[self.pos..].find('\'').map_or(self.s.len(), |i| self.pos + i);
                    w.plain.push_str(&self.s[self.pos..end]);
                    self.pos = (end + 1).min(self.s.len());
                    w.parts.push((s, self.pos, Some(Role::Quote)));
                }
                '"' => {
                    self.pos += 1;
                    self.double_quoted(&mut w, self.pos - 1);
                }
                '$' => self.dollar(&mut w),
                '`' => {
                    self.substitution_parts(&mut w, 1, '`');
                }
                '*' | '?' => {
                    w.parts.push((self.pos, self.pos + 1, Some(Role::Operator)));
                    w.plain.push(c);
                    w.glob = true;
                    self.pos += 1;
                }
                _ => {
                    w.plain.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
        w.end = self.pos;
        w
    }

    /// Content of "…" from the current position (opening " at `open`).
    fn double_quoted(&mut self, w: &mut Word, open: usize) {
        let mut seg = open;
        loop {
            match self.peek() {
                None => break,
                Some('"') => {
                    self.pos += 1;
                    break;
                }
                Some('\\') => {
                    let next = self.s[self.pos + 1..].chars().next();
                    if next.is_some_and(|n| "\"\\$`\n".contains(n)) {
                        w.parts.push((seg, self.pos, Some(Role::Quote)));
                        let s = self.pos;
                        self.pos += 1 + next.map_or(0, char::len_utf8);
                        w.parts.push((s, self.pos, Some(Role::Escape)));
                        w.plain.extend(next);
                        seg = self.pos;
                    } else {
                        w.plain.push('\\');
                        self.pos += 1;
                    }
                }
                Some('$') => {
                    w.parts.push((seg, self.pos, Some(Role::Quote)));
                    self.dollar(w);
                    seg = self.pos;
                }
                Some('`') => {
                    w.parts.push((seg, self.pos, Some(Role::Quote)));
                    self.substitution_parts(w, 1, '`');
                    seg = self.pos;
                }
                Some(c) => {
                    w.plain.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
        w.parts.push((seg, self.pos, Some(Role::Quote)));
    }

    /// $NAME, ${…}, $(…), $((…)), $'…', $"…", $?, $1 …
    fn dollar(&mut self, w: &mut Word) {
        let s = self.pos;
        w.expanded = true;
        if self.starts("$((") {
            let end = self.s[self.pos + 3..].find("))").map_or(self.s.len(), |i| self.pos + 3 + i + 2);
            self.pos = end;
            w.parts.push((s, end, Some(Role::Operator)));
        } else if self.starts("$(") {
            self.substitution_parts(w, 2, ')');
        } else if self.starts("${") {
            let mut depth = 0;
            let mut end = self.s.len();
            for (i, c) in self.s[self.pos..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = self.pos + i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            self.pos = end;
            w.parts.push((s, end, Some(Role::Operator)));
        } else if self.starts("$'") {
            self.pos += 2;
            while let Some(c) = self.peek() {
                self.pos += c.len_utf8();
                if c == '\\' {
                    self.pos += self.peek().map_or(0, char::len_utf8);
                } else if c == '\'' {
                    break;
                }
            }
            w.parts.push((s, self.pos, Some(Role::Quote)));
        } else if self.starts("$\"") {
            self.pos += 2;
            self.double_quoted(w, s);
        } else {
            self.pos += 1;
            match self.peek() {
                Some(c) if c.is_ascii_digit() || "?$!#*@-".contains(c) => self.pos += 1,
                Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                    while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                        self.pos += 1;
                    }
                }
                _ => {}
            }
            w.parts.push((s, self.pos, Some(Role::Operator)));
        }
    }

    /// `$(` … `)` or `` ` `` … `` ` `` inside a word: opener and closer as
    /// operators, the content as a command line of its own.
    fn substitution_parts(&mut self, w: &mut Word, open_len: usize, close: char) {
        let (start, inner, end, closed) = self.substitution(open_len, close);
        let content_end = if closed { end - 1 } else { end };
        w.parts.push((start, inner, Some(Role::Operator)));
        w.parts.push((inner, content_end, None));
        if closed {
            w.parts.push((content_end, end, Some(Role::Operator)));
        }
        w.expanded = true;
    }

    /// Opener of length `open_len`, content as a command line of its own,
    /// closer `close`. Returns (start, content start, end, closer found).
    /// For process substitution `<(…)`, opener and closer are emitted right
    /// away because they are not part of a word.
    fn substitution(&mut self, open_len: usize, close: char) -> (usize, usize, usize, bool) {
        let start = self.pos;
        self.pos += open_len;
        let inner = self.pos;
        let process_subst = self.s[start..].starts_with("<(") || self.s[start..].starts_with(">(");
        if process_subst {
            self.push(start, inner, Role::Operator, false);
        }
        self.commands(Some(close));
        let closed = self.peek() == Some(close);
        if closed {
            self.pos += 1;
            if process_subst {
                self.push(self.pos - 1, self.pos, Role::Operator, false);
            }
        }
        (start, inner, self.pos, closed)
    }
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let name = name.strip_suffix('+').unwrap_or(name); // a+=b
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use Role::*;

    struct Fake;
    impl Resolver for Fake {
        fn is_command(&self, name: &str) -> bool {
            ["echo", "ls", "grep", "sudo", "cat", "date"].contains(&name)
        }
        fn is_path(&self, word: &str) -> bool {
            ["/etc", "/et", "Desktop/", "~/x"].contains(&word)
        }
    }

    /// (text, role, path) for all sections except whitespace.
    fn roles(line: &str) -> Vec<(String, Role, bool)> {
        highlight(line, &Fake)
            .into_iter()
            .map(|s| (line[s.start..s.end].to_owned(), s.role, s.path))
            .filter(|(t, _, _)| !t.trim().is_empty())
            .collect()
    }

    fn r(t: &str, role: Role) -> (String, Role, bool) {
        (t.to_owned(), role, false)
    }

    #[test]
    fn command_and_arguments() {
        assert_eq!(roles("echo hello -n"), vec![r("echo", Command), r("hello", Param), r("-n", Option)]);
        assert_eq!(roles("ech"), vec![r("ech", Error)]);
    }

    #[test]
    fn separators_start_new_commands() {
        assert_eq!(
            roles("ls | grepx a && cat; date &"),
            vec![
                r("ls", Command),
                r("|", End),
                r("grepx", Error),
                r("a", Param),
                r("&&", End),
                r("cat", Command),
                r(";", End),
                r("date", Command),
                r("&", End),
            ]
        );
    }

    #[test]
    fn quotes_variables_and_escapes() {
        assert_eq!(
            roles(r#"echo 'a b' "x $HOME y" \$z"#),
            vec![
                r("echo", Command),
                r("'a b'", Quote),
                r("\"x ", Quote),
                r("$HOME", Operator),
                r(" y\"", Quote),
                r("\\$", Escape),
                r("z", Param),
            ]
        );
        assert_eq!(roles("echo 'open"), vec![r("echo", Command), r("'open", Quote)]);
    }

    #[test]
    fn command_substitution_is_highlighted_inside() {
        assert_eq!(
            roles("echo $(date -u) x"),
            vec![
                r("echo", Command),
                r("$(", Operator),
                r("date", Command),
                r("-u", Option),
                r(")", Operator),
                r("x", Param)
            ]
        );
        assert_eq!(
            roles("echo `nope`"),
            vec![r("echo", Command), r("`", Operator), r("nope", Error), r("`", Operator)]
        );
    }

    #[test]
    fn redirections_and_comments() {
        assert_eq!(
            roles("ls > /etc 2>&1 # comment"),
            vec![
                r("ls", Command),
                r(">", Redirection),
                ("/etc".into(), Param, true),
                r("2>&1", Redirection),
                r("# comment", Comment),
            ]
        );
    }

    #[test]
    fn keywords_and_loops() {
        assert_eq!(
            roles("for i in a; do echo $i; done"),
            vec![
                r("for", Keyword),
                r("i", Param),
                r("in", Keyword),
                r("a", Param),
                r(";", End),
                r("do", Keyword),
                r("echo", Command),
                r("$i", Operator),
                r(";", End),
                r("done", Keyword),
            ]
        );
        assert_eq!(roles("if ls; then x; fi")[0], r("if", Keyword));
        assert_eq!(roles("if ls; then x; fi")[4], r("x", Error));
    }

    #[test]
    fn prefixes_assignments_and_paths() {
        assert_eq!(roles("sudo -E ls"), vec![r("sudo", Command), r("-E", Option), r("ls", Command)]);
        assert_eq!(roles("LANG=C ls"), vec![r("LANG=C", Param), r("ls", Command)]);
        assert_eq!(
            roles("cat /et Desktop/ nope ~/x"),
            vec![
                r("cat", Command),
                ("/et".into(), Param, true),
                ("Desktop/".into(), Param, true),
                r("nope", Param),
                ("~/x".into(), Param, true),
            ]
        );
        assert_eq!(roles("ls *.txt"), vec![r("ls", Command), r("*", Operator), r(".txt", Param)]);
    }

    #[test]
    fn spans_cover_the_line_without_overlap() {
        let line = r#"x=1 echo "$(ls "a b")" | grep -v 'q' > out # c"#;
        let spans = highlight(line, &Fake);
        for pair in spans.windows(2) {
            assert!(pair[0].end <= pair[1].start, "{spans:?}");
        }
        assert!(spans.last().is_some_and(|s| s.end == line.len()));
    }

    #[test]
    fn unicode_does_not_panic() {
        let _ = highlight("echo 'naïve café' 日本 $(ls é", &Fake);
    }
}
