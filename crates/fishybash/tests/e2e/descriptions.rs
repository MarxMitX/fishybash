//! Descriptions in the list: options, commands, subcommands, variables.

use fishybash_core::describe;

use crate::support::*;

#[test]
fn options_get_descriptions_from_help() {
    // The wording depends on the installed ls (GNU or uutils coreutils), so
    // only check that both options got a description, in yellow.
    let mut t = Term::start("descopt", "");
    t.send("ls --al\t");
    let (r, c) = t.find("--all  (").unwrap_or_else(|| panic!("{}", t.dump()));
    assert!(t.find("--almost-all  (").is_some(), "{}", t.dump());
    assert_eq!(t.fg_at(r, c + 7), Some(vt100::Color::Idx(3)), "description yellow\n{}", t.dump());
}

/// What this system's `whatis` says about the command `basename` (only
/// manual sections for commands, as fishyBash reads it).
fn whatis_basename() -> Option<String> {
    let out =
        std::process::Command::new("whatis").args(["--", "basename"]).env("LANG", "C.UTF-8").output().ok()?;
    describe::parse_whatis(&String::from_utf8_lossy(&out.stdout)).remove("basename")
}

#[test]
fn commands_get_descriptions_from_whatis() {
    let mut t = Term::start("desccmd", "");
    t.send("basen\t");
    match whatis_basename() {
        // e.g. GNU coreutils: "strip directory and suffix from filenames"
        Some(desc) => {
            let start: String = desc.chars().take(15).collect();
            assert!(t.find(&format!("basename  ({start}")).is_some(), "{}", t.dump());
        }
        // e.g. uutils coreutils: no page in section 1 (only basename(3) for C)
        None => assert!(t.find("basename  (").is_none(), "no description\n{}", t.dump()),
    }

    // Bash's job control keeps working after whatis was started
    t.send(&format!("{CTRL_U}sleep 0.2 & wait $!; echo \"job:$?\"\r"));
    t.wait(400);
    assert!(t.rows().iter().any(|l| l == "job:0"), "{}", t.dump());

    t.send("fishybash descriptions off\r");
    t.send("basen\t");
    assert!(t.find("basename  (").is_none(), "switched off\n{}", t.dump());
}

#[test]
fn git_subcommands_get_descriptions() {
    let mut t = Term::start("descgit", "");
    t.send("git sta\t");
    assert!(t.find("status  (Show the working tree status)").is_some(), "{}", t.dump());
}

#[test]
fn variables_show_their_value() {
    let mut t = Term::start("descvar", "");
    t.send("echo $HOST\t");
    assert!(t.find("$HOSTTYPE  (x86_64)").is_some(), "{}", t.dump());
}
