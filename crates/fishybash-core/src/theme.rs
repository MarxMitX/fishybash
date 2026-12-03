//! Colors and highlighting, modelled on fish (`fish_color_*`,
//! `fish_pager_color_*`).
//!
//! Colors are given as in fish: `blue`, `brred`, `#5fafff`, `normal`, plus
//! `--bold`, `--dim`, `--italic`, `--underline`, `--reverse` and
//! `--background=<color>`. The defaults only use the 16 basic colors so they
//! fit the terminal's color scheme (light or dark).

/// SGR sequence that resets all attributes.
pub const RESET: &str = "\x1b[0m";

macro_rules! roles {
    ($($variant:ident => $name:literal, $default:literal, $doc:literal;)*) => {
        /// All configurable elements.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Role { $(#[doc = $doc] $variant,)* }

        impl Role {
            pub const ALL: &'static [Role] = &[$(Role::$variant,)*];

            /// Name for `fishybash color <name> …`
            pub fn name(self) -> &'static str {
                match self { $(Role::$variant => $name,)* }
            }

            pub fn default_spec(self) -> &'static str {
                match self { $(Role::$variant => $default,)* }
            }

            pub fn description(self) -> &'static str {
                match self { $(Role::$variant => $doc,)* }
            }
        }
    };
}

roles! {
    Command => "command", "blue", "existing commands";
    Keyword => "keyword", "blue", "keywords (if, for, do, …)";
    Error => "error", "brred", "unknown commands";
    Param => "param", "cyan", "arguments";
    Option => "option", "cyan", "options (-a, --all)";
    Quote => "quote", "yellow", "quoted text";
    Operator => "operator", "brcyan", "$variables, $(…), wildcards (*, ?)";
    Escape => "escape", "brcyan", "backslash escapes";
    Redirection => "redirection", "cyan --bold", "redirections (>, <, 2>&1)";
    End => "end", "green", "separators (|, ;, &&, &)";
    Comment => "comment", "red", "comments";
    ValidPath => "valid-path", "--underline", "arguments that are paths (or their beginnings)";
    Autosuggestion => "autosuggestion", "brblack", "grey suggestion";
    PagerPrefix => "pager-prefix", "--bold --underline", "typed part in the list";
    PagerDescription => "pager-description", "yellow", "descriptions in the list";
    PagerSelected => "pager-selected", "--reverse", "selected entry";
    PagerProgress => "pager-progress", "brwhite --background=cyan", "status line of the list";
}

impl Role {
    pub fn from_name(name: &str) -> Option<Role> {
        Role::ALL.iter().copied().find(|r| r.name() == name)
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The current colors: spec (as entered) and the resulting SGR sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    specs: Vec<String>,
    sgr: Vec<String>,
}

impl Default for Theme {
    fn default() -> Self {
        let specs: Vec<String> = Role::ALL.iter().map(|r| r.default_spec().to_owned()).collect();
        let sgr = specs.iter().map(|s| parse_spec(s).expect("default colors are valid")).collect();
        Self { specs, sgr }
    }
}

impl Theme {
    /// SGR sequence for the element ("" = no highlighting).
    pub fn sgr(&self, role: Role) -> &str {
        &self.sgr[role.index()]
    }

    /// The spec the sequence was built from ("cyan --bold").
    pub fn spec(&self, role: Role) -> &str {
        &self.specs[role.index()]
    }

    pub fn set(&mut self, role: Role, spec: &str) -> Result<(), String> {
        let sgr = parse_spec(spec)?;
        self.specs[role.index()] = spec.split_whitespace().collect::<Vec<_>>().join(" ");
        self.sgr[role.index()] = sgr;
        Ok(())
    }

    pub fn reset(&mut self, role: Role) {
        self.set(role, role.default_spec()).expect("default colors are valid");
    }
}

/// Converts a fish-style color spec into an SGR sequence
/// ("" for `normal` or an empty spec).
pub fn parse_spec(spec: &str) -> Result<String, String> {
    let mut codes: Vec<String> = Vec::new();
    for word in spec.split_whitespace() {
        match word {
            "normal" => {}
            "--bold" | "-o" => codes.push("1".into()),
            "--dim" | "-d" => codes.push("2".into()),
            "--italic" | "-i" => codes.push("3".into()),
            "--underline" | "-u" => codes.push("4".into()),
            "--reverse" | "-r" => codes.push("7".into()),
            w => match w.strip_prefix("--background=") {
                Some(bg) => codes.push(color(bg, true)?),
                None => codes.push(color(w, false)?),
            },
        }
    }
    Ok(if codes.is_empty() { String::new() } else { format!("\x1b[{}m", codes.join(";")) })
}

fn color(name: &str, background: bool) -> Result<String, String> {
    const NAMES: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
    let name = match name {
        "grey" | "gray" => "brblack",
        "purple" => "magenta",
        n => n,
    };
    let base = if background { 40 } else { 30 };
    if let Some(i) = NAMES.iter().position(|n| *n == name) {
        return Ok((base + i).to_string());
    }
    if let Some(i) = name.strip_prefix("br").and_then(|n| NAMES.iter().position(|x| *x == n)) {
        return Ok((base + 60 + i).to_string());
    }
    let hex = name.strip_prefix('#').unwrap_or(name);
    if (hex.len() == 6 || hex.len() == 3) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let digits: Vec<u8> = hex.chars().map(|c| c.to_digit(16).unwrap_or(0) as u8).collect();
        let (r, g, b) = if hex.len() == 3 {
            (digits[0] * 17, digits[1] * 17, digits[2] * 17)
        } else {
            (digits[0] * 16 + digits[1], digits[2] * 16 + digits[3], digits[4] * 16 + digits[5])
        };
        return Ok(format!("{};2;{r};{g};{b}", if background { 48 } else { 38 }));
    }
    Err(format!("unknown color '{name}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_colors_and_modifiers() {
        assert_eq!(parse_spec("blue").unwrap(), "\x1b[34m");
        assert_eq!(parse_spec("brred").unwrap(), "\x1b[91m");
        assert_eq!(parse_spec("cyan --bold").unwrap(), "\x1b[36;1m");
        assert_eq!(parse_spec("brwhite --background=cyan").unwrap(), "\x1b[97;46m");
        assert_eq!(parse_spec("--underline").unwrap(), "\x1b[4m");
        assert_eq!(parse_spec("normal").unwrap(), "");
        assert_eq!(parse_spec("grey").unwrap(), "\x1b[90m");
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_spec("#5fafff").unwrap(), "\x1b[38;2;95;175;255m");
        assert_eq!(parse_spec("f00").unwrap(), "\x1b[38;2;255;0;0m");
        assert_eq!(parse_spec("--background=#000000").unwrap(), "\x1b[48;2;0;0;0m");
    }

    #[test]
    fn unknown_colors_are_rejected() {
        assert!(parse_spec("pink").is_err());
        assert!(parse_spec("--background=xyz").is_err());
    }

    #[test]
    fn theme_set_and_reset() {
        let mut t = Theme::default();
        assert_eq!(t.sgr(Role::Command), "\x1b[34m");
        t.set(Role::Command, "green   --bold").unwrap();
        assert_eq!(t.sgr(Role::Command), "\x1b[32;1m");
        assert_eq!(t.spec(Role::Command), "green --bold");
        assert!(t.set(Role::Command, "nope").is_err());
        assert_eq!(t.spec(Role::Command), "green --bold", "an invalid spec changes nothing");
        t.reset(Role::Command);
        assert_eq!(t.spec(Role::Command), "blue");
    }

    #[test]
    fn every_role_has_a_unique_name() {
        for r in Role::ALL {
            assert_eq!(Role::from_name(r.name()), Some(*r));
        }
    }
}
