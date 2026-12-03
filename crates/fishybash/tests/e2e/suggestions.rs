//! The grey suggestion: history, atuin, completion, wrapping, Ctrl-C.

use crate::support::*;

#[test]
fn grey_suggestion_from_history() {
    let mut t = Term::start("ghost", "");
    t.type_slowly("echo he");
    let (row, col) = t.cursor();
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
    assert_eq!(col, 9, "the cursor stays after the typed text\n{}", t.dump());
    assert!(t.is_grey(row, 9), "the suggestion is grey\n{}", t.dump());
    assert!(!t.is_grey(row, 8), "typed text is not grey");

    // cursor not at the end -> no suggestion
    t.send(LEFT);
    assert_eq!(t.cursor_line(), "$ echo he", "{}", t.dump());
    // back to the end -> the suggestion is back
    t.send(RIGHT);
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());

    // arrow right at the end accepts
    t.send(RIGHT);
    let (row, col) = t.cursor();
    assert_eq!(col, 33, "{}", t.dump());
    assert!(!t.is_grey(row, 20), "accepted = no longer grey\n{}", t.dump());

    t.send("\r");
    assert!(t.rows().iter().any(|l| l == "hello-world-in-the-history"), "{}", t.dump());
}

#[test]
fn suggestion_returns_when_a_typo_is_deleted() {
    // Without a match, fishyBash does not search the history again while typing
    // on – but it does after deleting.
    let mut t = Term::start("typo", "");
    t.type_slowly("echo hxy");
    assert_eq!(t.cursor_line(), "$ echo hxy", "{}", t.dump());
    t.send(BACKSPACE);
    t.send(BACKSPACE);
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
}

#[test]
fn long_suggestion_wraps_and_is_cleared() {
    let long = format!("echo {}", "x".repeat(100));
    let mut t = Term::start("wrap", &format!("history -s '{long}'"));
    t.type_slowly("echo x");
    let (row, col) = t.cursor();
    assert_eq!(col, 8, "{}", t.dump());
    assert_eq!(t.rows()[row as usize], format!("$ echo {}", "x".repeat(73)), "{}", t.dump());
    assert_eq!(t.rows()[row as usize + 1], "x".repeat(27), "wrapped\n{}", t.dump());
    assert!(t.is_grey(row + 1, 0), "the wrapped part is grey too\n{}", t.dump());

    t.send(LEFT);
    assert_eq!(t.rows()[row as usize], "$ echo x", "{}", t.dump());
    assert_eq!(t.rows()[row as usize + 1], "", "wrapped part cleared\n{}", t.dump());

    t.send(RIGHT);
    t.send(RIGHT);
    assert_eq!(t.cursor(), (row + 1, 27), "accepted across two rows\n{}", t.dump());
    assert!(!t.is_grey(row + 1, 0));
}

#[test]
fn suggestion_on_a_wrapped_input_line() {
    let typed = format!("echo {}", "y".repeat(80));
    let mut t = Term::start("wrapinput", &format!("history -s '{typed}-end'"));
    t.send(&typed);
    let (row, col) = t.cursor();
    assert_eq!(col, 7, "input wrapped\n{}", t.dump());
    assert_eq!(t.rows()[row as usize], format!("{}-end", "y".repeat(7)), "{}", t.dump());
    assert!(t.is_grey(row, 7));

    // cursor to the start of the line (one row up): the suggestion must go
    t.send("\x01");
    assert_eq!(t.rows()[row as usize], "y".repeat(7), "{}", t.dump());
}

#[test]
fn multiline_history_entry_is_suggested() {
    let mut t = Term::start(
        "multiline",
        "shopt -s cmdhist lithist; history -s $'for i in 1 2\\ndo echo nr$i\\ndone'",
    );
    t.type_slowly("for i");
    let (row, _) = t.cursor();
    assert_eq!(t.rows()[row as usize], "$ for i in 1 2", "{}", t.dump());
    assert_eq!(t.rows()[row as usize + 1], "do echo nr$i", "{}", t.dump());
    assert_eq!(t.rows()[row as usize + 2], "done", "{}", t.dump());
    assert!(t.is_grey(row + 2, 0));

    t.send(RIGHT);
    t.send("\r");
    assert!(t.rows().iter().any(|l| l == "nr2"), "{}", t.dump());
}

#[test]
fn ctrl_c_with_suggestion_leaves_no_residue() {
    let mut t = Term::start("ctrlc", "");
    t.type_slowly("echo he");
    t.send(CTRL_C);
    assert_eq!(t.cursor_line(), "$", "{}", t.dump());
    assert!(t.rows().iter().any(|l| l == "$ echo he^C"), "no grey leftovers\n{}", t.dump());
}

#[test]
fn suggestion_from_completion_when_history_has_none() {
    let mut t = Term::start("compsug", "");
    t.type_slowly("cd Mu");
    let (row, _) = t.cursor();
    assert_eq!(t.cursor_line(), "$ cd Music/", "{}", t.dump());
    assert!(!t.is_grey(row, 6) && t.is_grey(row, 7), "only \"sic/\" is grey\n{}", t.dump());

    t.send(RIGHT);
    t.wait(300); // idle: new suggestion for "Music/"
    assert_eq!(t.cursor_line(), "$ cd Music/Album-", "common prefix\n{}", t.dump());
    assert!(t.is_grey(row, 11));

    t.send(&format!("{CTRL_U}fishybash complete-suggestions off\r"));
    t.type_slowly("cd Mu");
    assert_eq!(t.cursor_line(), "$ cd Mu", "switched off\n{}", t.dump());
}

#[test]
fn slow_completions_are_skipped_for_suggestions() {
    let mut t =
        Term::start("slow", "_slowcmd() { sleep 0.4; COMPREPLY=(result); }; complete -F _slowcmd slowcmd");
    t.type_slowly("slowcmd r");
    t.wait(600);
    assert_eq!(t.cursor_line(), "$ slowcmd result", "first time: the suggestion comes\n{}", t.dump());

    t.send(&format!("{CTRL_U}fishybash\r"));
    assert!(t.find("(too slow) for: slowcmd").is_some(), "{}", t.dump());

    t.type_slowly("slowcmd r");
    t.wait(600);
    assert_eq!(t.cursor_line(), "$ slowcmd r", "skipped afterwards\n{}", t.dump());

    // TAB still completes, of course (takes 0.4 s)
    t.send("\t");
    t.wait(700);
    assert_eq!(t.cursor_line(), "$ slowcmd result", "{}", t.dump());
}

/// rc lines: atuin active as after `atuin init bash`, with its own test data
/// in the test's HOME (the real history stays untouched).
fn atuin_rc() -> Option<String> {
    let dir = real_atuin_dir()?;
    Some(format!(
        "export PATH='{}':$PATH ATUIN_SESSION=0193a0b1c2d37e8f9a0b1c2d3e4f5a6b\n\
         _a() {{ local id; id=$(atuin history start -- \"$1\" 2>/dev/null); \
                 atuin history end --exit \"${{2:-0}}\" -- \"$id\" >/dev/null 2>&1; }}\n\
         _a 'echo hello-from-atuin'\n\
         _a 'git wrong' 1\n\
         _a 'make home'\n\
         (cd Desktop && _a 'make desktop')",
        dir.display()
    ))
}

fn suggestion_for(t: &mut Term, typed: &str) -> String {
    t.send(CTRL_U);
    t.type_slowly(typed);
    t.wait(300);
    t.cursor_line()
}

#[test]
fn atuin_is_the_history_source_when_active() {
    let Some(rc) = atuin_rc() else {
        eprintln!("atuin missing – test skipped");
        return;
    };
    let mut t = Term::start("atuin", &rc);
    suggestion_for(&mut t, "warm"); // warm up the first atuin query in a fresh HOME
    assert_eq!(suggestion_for(&mut t, "echo h"), "$ echo hello-from-atuin", "atuin, not Bash\n{}", t.dump());
    let (row, _) = t.cursor();
    assert!(t.is_grey(row, 8), "{}", t.dump());
    assert_eq!(suggestion_for(&mut t, "git w"), "$ git w", "never failed commands\n{}", t.dump());
    assert_eq!(suggestion_for(&mut t, "make "), "$ make home", "current directory first\n{}", t.dump());

    t.send(&format!("{CTRL_U}cd Desktop\r"));
    assert_eq!(suggestion_for(&mut t, "make "), "$ make desktop", "{}", t.dump());

    t.send(&format!("{CTRL_U}fishybash\r"));
    assert!(t.find("suggestions from: atuin (auto)").is_some(), "{}", t.dump());

    // switch to Bash's history
    t.send("fishybash history bash\r");
    assert_eq!(suggestion_for(&mut t, "echo h"), "$ echo hello-world-in-the-history", "{}", t.dump());
}

#[test]
fn emptied_line_is_not_looked_up() {
    // An atuin that only records what it is asked for.
    let rc = r#"mkdir -p ~/bin
printf '#!/bin/sh\nfor a; do q=$a; done\necho "[$q]" >>~/atuin.log\n' >~/bin/atuin
chmod +x ~/bin/atuin
export PATH=~/bin:$PATH ATUIN_SESSION=test"#;
    let mut t = Term::start("emptied", rc);
    t.type_quickly(&format!("ec{CTRL_U}")); // Ctrl-U before Readline goes idle
    t.type_slowly("ls");
    let log = std::fs::read_to_string(t.home.join("atuin.log")).unwrap_or_default();
    assert!(log.contains("[ls]"), "atuin is asked:\n{log}");
    assert!(!log.contains("[]"), "but not for the emptied line:\n{log}");
}

#[test]
fn bash_history_without_atuin_session() {
    // atuin installed, but not recording this shell -> Bash's history
    let mut t = Term::start("noatuin", "");
    t.send("fishybash\r");
    assert!(t.find("suggestions from: bash history (auto)").is_some(), "{}", t.dump());
    assert_eq!(suggestion_for(&mut t, "echo h"), "$ echo hello-world-in-the-history", "{}", t.dump());
}
