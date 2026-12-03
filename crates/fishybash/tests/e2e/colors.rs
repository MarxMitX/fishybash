//! Colors: syntax highlighting of the input and colors in the list (ls, eza).

use crate::support::*;

#[test]
fn input_is_highlighted_like_fish() {
    let mut t = Term::start("hl", "");
    t.send("echo hello -n | grepx 'a b' $HOME > /etc # comment");
    assert_eq!(fg(&t, "echo"), Idx(4), "command blue\n{}", t.dump());
    assert_eq!(fg(&t, "hello"), Idx(6), "argument cyan");
    assert_eq!(fg(&t, "-n"), Idx(6), "option cyan");
    assert_eq!(fg(&t, "|"), Idx(2), "separator green");
    assert_eq!(fg(&t, "grepx"), Idx(9), "unknown command red");
    assert_eq!(fg(&t, "'a b'"), Idx(3), "quote yellow");
    assert_eq!(fg(&t, "$HOME"), Idx(14), "variable bright cyan");
    let redir = t.style(">", false);
    assert_eq!((redir.fg, redir.bold), (Idx(6), true), "redirection cyan bold");
    let path = t.style("/etc", false);
    assert_eq!((path.fg, path.underline), (Idx(6), true), "path underlined");
    assert_eq!(fg(&t, "# comment"), Idx(1), "comment red");
    assert_eq!(t.cursor_line(), "$ echo hello -n | grepx 'a b' $HOME > /etc # comment", "text unchanged");
}

#[test]
fn command_turns_blue_once_it_exists() {
    let mut t = Term::start("hlcmd", "");
    t.type_slowly("ech");
    assert_eq!(fg(&t, "ech"), Idx(9), "{}", t.dump());
    t.type_slowly("o");
    assert_eq!(fg(&t, "echo"), Idx(4), "{}", t.dump());
}

#[test]
fn highlight_survives_wrapping_and_editing() {
    let mut t = Term::start("hlwrap", "");
    t.send(&format!("echo {}", "z".repeat(90)));
    let (row, _) = t.cursor();
    assert_eq!(t.rows()[row as usize], "z".repeat(17), "{}", t.dump());
    assert_eq!(t.fg_at(row, 0), Some(Idx(6)), "the wrapped row is colored too\n{}", t.dump());

    // insert at the front: "echo" becomes the unknown command "xecho"
    t.send("\x01x");
    assert_eq!(t.rows()[row as usize - 1], format!("$ xecho {}", "z".repeat(72)), "{}", t.dump());
    assert_eq!(fg(&t, "xecho"), Idx(9), "{}", t.dump());
}

#[test]
fn colored_prompt_is_supported() {
    let mut t = Term::start("hlprompt", r"PS1='\[\e[32m\]me\[\e[0m\] $ '");
    t.type_slowly("echo hi");
    assert_eq!(t.cursor_line(), "me $ echo hi", "{}", t.dump());
    assert_eq!(fg(&t, "echo"), Idx(4), "{}", t.dump());
    assert_eq!(fg(&t, "me"), Idx(2), "the prompt keeps its color");
}

#[test]
fn list_highlights_typed_part_and_uses_ls_colors() {
    let mut t = Term::start("hlpager", "export LS_COLORS='di=01;34'");
    t.send("cd Do\t");
    let typed = t.style("Documents/", true);
    assert_eq!((typed.fg, typed.bold, typed.underline), (Idx(4), true, true), "typed part\n{}", t.dump());
    let rest = t.style("cuments/", true);
    assert_eq!((rest.fg, rest.underline), (Idx(4), false), "directory color from LS_COLORS");

    t.send(&format!("{CTRL_U}cd Music/\t"));
    let status = t.style("…and 9 more rows", true);
    assert_eq!((status.fg, status.bg), (Idx(15), Idx(6)), "status line like fish\n{}", t.dump());
}

#[test]
fn colors_are_configurable() {
    let mut t = Term::start("hlconf", "");
    t.send("fishybash color command green --bold\r");
    t.send("echo");
    let s = t.style("echo", false);
    assert_eq!((s.fg, s.bold), (Idx(2), true), "{}", t.dump());

    t.send(&format!("{CTRL_U}fishybash color command reset\r"));
    t.send("echo");
    assert_eq!(fg(&t, "echo"), Idx(4), "{}", t.dump());

    t.send(&format!("{CTRL_U}fishybash color command pink\r"));
    assert!(t.find("unknown color 'pink'").is_some(), "{}", t.dump());

    t.send("fishybash highlight off\r");
    t.send("echo");
    assert_eq!(fg(&t, "echo"), Plain, "switched off\n{}", t.dump());

    t.send(&format!("{CTRL_U}fishybash color\r"));
    assert!(t.find("pager-selected").is_some(), "{}", t.dump());
}

#[test]
fn no_color_disables_syntax_highlighting() {
    let mut t = Term::start("nocolor", "export NO_COLOR=1");
    t.type_slowly("echo he");
    let (row, _) = t.cursor();
    assert_eq!(fg(&t, "echo"), Plain, "{}", t.dump());
    assert!(t.is_grey(row, 9), "the suggestion stays grey");
}

#[test]
fn eza_colors_for_files() {
    if !has("eza") {
        eprintln!("eza missing – test skipped");
        return;
    }
    let mut t = Term::start(
        "eza",
        "mkdir -p Downloads/eza && touch Downloads/eza/{image.png,archive.tar.gz,Cargo.toml,text.txt}",
    );
    t.send("fishybash file-colors eza\r");
    t.send("ls Downloads/eza/\t");
    assert_eq!(t.style("image.png", true).fg, Idx(5), "images purple like in eza\n{}", t.dump());
    assert_eq!(t.style("archive.tar.gz", true).fg, Idx(1), "archives red");
    let cargo = t.style("Cargo.toml", true);
    assert_eq!((cargo.fg, cargo.bold, cargo.underline), (Idx(3), true, true), "build file");
    assert_eq!(t.style("text.txt", true).fg, Plain);

    // default (ls) without LS_COLORS: uncolored
    t.send(&format!("{CTRL_U}fishybash file-colors ls\r"));
    t.send("ls Downloads/eza/\t");
    assert_eq!(t.style("image.png", true).fg, Plain, "{}", t.dump());
    t.send(&format!("{CTRL_U}fishybash\r"));
    assert!(t.find("file colors: ls").is_some(), "{}", t.dump());
}
