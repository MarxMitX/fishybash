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

#[test]
fn resizing_does_not_repeat_a_multi_line_prompt() {
    // Readline redraws only the last prompt line after SIGWINCH; with a custom
    // redisplay function it would print the whole prompt again each time.
    let mut t = Term::start("resize", r"PS1='top-line\n$ '");
    t.type_slowly("echo he");
    for (rows, cols) in [(ROWS, 70), (ROWS - 2, 60), (ROWS, COLS)] {
        t.resize(rows, cols);
    }
    let tops = t.rows().iter().filter(|l| l.contains("top-line")).count();
    assert_eq!(tops, 1, "prompt repeated\n{}", t.dump());
    let (row, _) = t.cursor();
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
    assert!(t.is_grey(row, 9), "suggestion still grey\n{}", t.dump());
    assert_eq!(t.rows()[row as usize - 1], "top-line", "{}", t.dump());

    // with an open list
    t.send(&format!("{CTRL_U}cd \t"));
    t.resize(ROWS, 70);
    t.resize(ROWS, COLS);
    let tops = t.rows().iter().filter(|l| l.contains("top-line")).count();
    assert_eq!(tops, 1, "prompt repeated\n{}", t.dump());
    assert_eq!(t.cursor_line(), "$ cd", "{}", t.dump());
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/  Music/", "{}", t.dump());
}

/// Starts Bash with a two-line prompt, types a command, scribbles over the
/// upper prompt line and resizes. `setup` runs before loading fishyBash,
/// `command` after. Returns the upper line afterwards.
fn upper_line_after_resize(name: &str, setup: &str, command: &str) -> String {
    let mut t = Term::start(name, &format!("PS1='top-line\\n$ '\n{setup}"));
    if !command.is_empty() {
        t.send(&format!("{command}\r"));
    }
    t.type_slowly("echo he");
    let row = t.cursor().0;
    t.scribble(row - 1, "garbage");
    t.resize(ROWS, 70);
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
    let rows = t.rows();
    let tops =
        rows[row as usize - 1..].iter().filter(|l| l.contains("top-line") || l.contains("garbage")).count();
    assert_eq!(tops, 1, "upper line exactly once\n{}", t.dump());
    t.rows()[t.cursor().0 as usize - 1].clone()
}

#[test]
fn resize_redraws_the_whole_prompt_by_default() {
    assert_eq!(upper_line_after_resize("resize-full", "", ""), "top-line");
}

#[test]
fn resize_redraw_last_keeps_the_upper_lines() {
    assert_eq!(upper_line_after_resize("resize-last", "", "fishybash resize-redraw last"), "garbage");
}

#[test]
fn resize_leaves_upper_lines_to_kitty_and_ghostty() {
    // Their shell integration marks the prompt and erases it on resize itself.
    let marked = r"PS1='\[\e]133;A\a\]top-line\n$ '";
    let kitty = format!("KITTY_WINDOW_ID=1\n{marked}");
    assert_eq!(upper_line_after_resize("resize-kitty", &kitty, ""), "garbage");
    let ghostty = format!("TERM_PROGRAM=ghostty\n{marked}");
    assert_eq!(upper_line_after_resize("resize-ghostty", &ghostty, ""), "garbage");
    // without the marks (integration off), fishyBash redraws everything
    assert_eq!(upper_line_after_resize("resize-kitty-plain", "KITTY_WINDOW_ID=1", ""), "top-line");
}

#[test]
fn resize_in_tmux_leaves_no_copies_in_its_history() {
    // With the prompt at the top of the screen, "clear to the end of the
    // screen" at the top left corner makes tmux push the screen into its
    // history (scroll-on-clear): each resize would leave a copy there.
    if !has("tmux") {
        eprintln!("tmux not installed – skipped");
        return;
    }
    let dir = std::env::temp_dir().join(format!("fishybash-e2e-{}-tmux", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rc = dir.join("rc");
    std::fs::write(
        &rc,
        format!("PS1='top-line\\n$ '\nHISTFILE=/dev/null\nenable -f '{}' fishybash\n", so_path().display()),
    )
    .unwrap();
    let socket = format!("fishybash-e2e-{}", std::process::id());
    let tmux = |args: &[&str]| {
        let out = std::process::Command::new("tmux")
            .args(["-L", &socket, "-f", "/dev/null"])
            .args(args)
            .output()
            .expect("start tmux");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    let shell = format!("env -i PATH=/usr/bin:/bin TERM=tmux-256color bash --rcfile '{}' -i", rc.display());
    tmux(&["new-session", "-d", "-x", "80", "-y", "15", &shell]);
    tmux(&["set", "-g", "window-size", "manual"]);
    pause(800);
    tmux(&["send-keys", "clear", "Enter"]);
    pause(300);
    tmux(&["send-keys", "echo hi"]);
    pause(300);
    for (x, y) in [("70", "15"), ("50", "14"), ("80", "15"), ("60", "12"), ("80", "15")] {
        tmux(&["resize-window", "-x", x, "-y", y]);
        pause(250);
    }
    let all = tmux(&["capture-pane", "-p", "-S", "-", "-E", "-"]);
    tmux(&["kill-server"]);
    let _ = std::fs::remove_dir_all(&dir);
    let copies = all.lines().filter(|l| l.contains("top-line")).count();
    assert_eq!(copies, 1, "prompt copies in tmux's history:\n{all}");
    assert!(all.contains("$ echo hi"), "{all}");
}
