//! Fuzzy completion like in fish.

use crate::support::*;

#[test]
fn fuzzy_completion_with_a_single_match() {
    let mut t = Term::start("fuzzy1", "");
    t.send("cd doc\t");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "ignoring case\n{}", t.dump());
    t.send(&format!("{CTRL_U}cd ume\t"));
    assert_eq!(t.cursor_line(), "$ cd Documents/", "substring\n{}", t.dump());
    t.send(&format!("{CTRL_U}cd dwn\t"));
    assert_eq!(t.cursor_line(), "$ cd Downloads/", "subsequence\n{}", t.dump());
    t.send(&format!("{CTRL_U}ls --almst\t"));
    assert_eq!(t.cursor_line(), "$ ls --almost-all", "options\n{}", t.dump());
}

#[test]
fn fuzzy_completion_with_several_matches() {
    let mut t = Term::start("fuzzyn", "");
    t.send("cd o\t");
    assert_eq!(t.cursor_line(), "$ cd o", "nothing inserted\n{}", t.dump());
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/", "Music does not match\n{}", t.dump());
    let hit = t.style("o", true);
    assert!(hit.bold && hit.underline, "matched character highlighted\n{}", t.dump());

    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "{}", t.dump());
    assert!(t.is_inverse("Desktop/"));
    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());
    t.send(&format!("{SHIFT_TAB}{SHIFT_TAB}"));
    assert_eq!(t.cursor_line(), "$ cd o", "back to what was typed\n{}", t.dump());
    t.send(&format!("{DOWN}{DOWN}"));
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());
    t.send("\r");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "accepted, not executed\n{}", t.dump());
    assert_eq!(t.line_below(), "", "{}", t.dump());
}

#[test]
fn typing_filters_the_fuzzy_list() {
    let mut t = Term::start("fuzzyfilter", "");
    t.send("cd o\t");
    t.send("w");
    assert_eq!(t.cursor_line(), "$ cd ow", "{}", t.dump());
    assert_eq!(t.line_below(), "Downloads/", "{}", t.dump());
    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Downloads/", "{}", t.dump());
}

#[test]
fn fuzzy_completion_inside_a_directory() {
    let mut t = Term::start("fuzzydir", "");
    t.send("cd Music/m-09\t");
    assert_eq!(t.cursor_line(), "$ cd Music/m-09", "{}", t.dump());
    assert!(t.line_below().starts_with("Album-090/  Album-092/"), "sorted (by column)\n{}", t.dump());
    assert!(t.find("Album-089/").is_none(), "only substring matches\n{}", t.dump());
    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Music/Album-090/", "the directory part stays\n{}", t.dump());
}
