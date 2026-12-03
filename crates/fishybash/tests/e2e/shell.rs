//! Interplay with Bash: other bindings, vi mode, read -e, pasting, unloading, errors.

use crate::support::*;

#[test]
fn previous_key_bindings_are_chained() {
    // Like atuin: arrow up is bound to a macro before fishyBash is loaded.
    let mut t = Term::start("chain", r#"bind '"\e[A": "MACRO-UP"'"#);
    t.send(UP);
    assert_eq!(t.cursor_line(), "$ MACRO-UP", "without a list: the old binding\n{}", t.dump());

    t.send(CTRL_U);
    t.send("cd \t\t\t");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());
    t.send(UP);
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "with a list: navigation\n{}", t.dump());
}

#[test]
fn works_in_vi_mode() {
    let mut t = Term::start("vi", "set -o vi");
    t.type_slowly("echo he");
    let (row, _) = t.cursor();
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
    assert!(t.is_grey(row, 9), "{}", t.dump());
    t.send(RIGHT);
    assert_eq!(t.cursor().1, 33, "accepted\n{}", t.dump());

    t.send(&format!("{CTRL_U}cd \t"));
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/  Music/", "{}", t.dump());
    t.send(&format!("\t{DOWN}"));
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());

    // ESC -> command mode: list closes; Enter executes
    t.send("\x1b");
    t.wait(700);
    assert_eq!(t.line_below(), "", "{}", t.dump());
    t.send("\r");
    t.send("pwd\r");
    assert!(t.rows().iter().any(|l| l.ends_with("-vi/Documents")), "{}", t.dump());
}

#[test]
fn read_e_is_left_alone() {
    let mut t = Term::start("reade", "");
    t.send("read -e -p '> ' x; echo \"[$x]\"\r");
    t.type_slowly("echo he");
    let (row, _) = t.cursor();
    assert_eq!(t.cursor_line(), "> echo he", "no suggestion in read -e\n{}", t.dump());
    assert!(!t.is_grey(row, 9));
    t.send("\r");
    assert!(t.rows().iter().any(|l| l == "[echo he]"), "{}", t.dump());
}

#[test]
fn other_accept_line_bindings_clear_the_suggestion() {
    // Like atuin: accept-line is also bound to another key sequence.
    let mut t = Term::start("accept", r#"bind '"\C-xa": accept-line'"#);
    t.type_slowly("echo he");
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
    t.send("\x18a");
    assert!(t.rows().iter().any(|l| l == "$ echo he"), "executed without grey leftovers\n{}", t.dump());
    assert!(t.rows().iter().any(|l| l == "he"), "{}", t.dump());

    // after unloading, Readline's accept-line is bound there again
    t.send("enable -d fishybash\r");
    t.send("echo gone\x18a");
    assert!(t.rows().iter().any(|l| l == "gone"), "{}", t.dump());
}

#[test]
fn bracketed_paste_still_works() {
    let mut t = Term::start("paste", "");
    t.send("\x1b[200~echo pasted; echo second\x1b[201~");
    assert_eq!(t.cursor_line(), "$ echo pasted; echo second", "{}", t.dump());
    t.send("\r");
    assert!(t.rows().iter().any(|l| l == "second"), "{}", t.dump());

    // Ctrl-C on a line without a suggestion still cancels
    t.send("unfinished");
    t.send(CTRL_C);
    assert_eq!(t.cursor_line(), "$", "{}", t.dump());
}

#[test]
fn unload_restores_readline_and_reload_works() {
    let mut t = Term::start("unload", "");
    t.send("fishybash\r");
    assert!(t.find(&format!("fishyBash {}: active", env!("CARGO_PKG_VERSION"))).is_some(), "{}", t.dump());

    t.send("enable -d fishybash\r");
    t.send("cd \t");
    assert_eq!(t.line_below(), "", "Readline default: the first TAB shows nothing\n{}", t.dump());
    t.send("\t");
    assert!(t.find("Documents/").is_some(), "the second TAB lists\n{}", t.dump());
    assert!(!t.any_inverse(), "no fishyBash list\n{}", t.dump());

    t.send(&format!("{CTRL_U}{UP}"));
    assert_eq!(t.cursor_line(), "$ enable -d fishybash", "arrow up = history\n{}", t.dump());

    t.send(&format!("{CTRL_U}enable -f '{}' fishybash\r", so_path().display()));
    t.send("cd \t\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "active again after reloading\n{}", t.dump());
    assert!(t.is_inverse("Desktop/"));
}

#[test]
fn internal_error_disables_fishybash_but_shell_survives() {
    let mut t = Term::start("panic", "");
    t.send("fishybash __panic\r");
    if t.find("usage: fishybash").is_some() {
        return; // release build: the test command does not exist there
    }
    assert!(t.find("fishybash: internal error").is_some(), "{}", t.dump());

    t.send("fishybash\r");
    assert!(t.find(&format!("fishyBash {}: inactive", env!("CARGO_PKG_VERSION"))).is_some(), "{}", t.dump());

    // Readline behaves as without fishyBash again
    t.send("cd \t");
    assert_eq!(t.line_below(), "", "{}", t.dump());
    assert!(!t.any_inverse(), "{}", t.dump());

    t.send(&format!("{CTRL_U}echo shell-alive\r"));
    assert!(t.rows().iter().any(|l| l == "shell-alive"), "{}", t.dump());
}
