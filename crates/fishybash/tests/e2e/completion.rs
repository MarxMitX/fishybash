//! TAB completion with a list: unique match, cycling, filtering, capping.

use crate::support::*;

#[test]
fn unique_match_completes_directly() {
    let mut t = Term::start("unique", "");
    t.send("cd Des\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "{}", t.dump());
    assert_eq!(t.line_below(), "", "no list for a unique match\n{}", t.dump());

    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "{}", t.dump());
    assert_eq!(t.line_below(), "Images/    Projects/", "{}", t.dump());
}

#[test]
fn tab_cycles_through_the_same_level() {
    let mut t = Term::start("cycle", "");
    t.send("cd \t");
    assert_eq!(
        (t.cursor_line().as_str(), t.cursor().1),
        ("$ cd", 5),
        "the first TAB inserts nothing\n{}",
        t.dump()
    );
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/  Music/", "{}", t.dump());
    assert!(!t.any_inverse(), "nothing selected yet\n{}", t.dump());

    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "{}", t.dump());
    assert!(t.is_inverse("Desktop/"));

    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "same level, no descending\n{}", t.dump());
    assert!(t.is_inverse("Documents/"));
    assert!(!t.is_inverse("Desktop/"));

    t.send(DOWN);
    assert_eq!(t.cursor_line(), "$ cd Downloads/", "{}", t.dump());
    t.send(SHIFT_TAB);
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());
    t.send(UP);
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "{}", t.dump());

    // Enter only accepts the selection
    t.send("\r");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "not executed\n{}", t.dump());
    assert_eq!(t.line_below(), "", "list closed\n{}", t.dump());

    // a second Enter executes
    t.send("\r");
    t.send("pwd\r");
    assert!(t.rows().iter().any(|l| l.ends_with("-cycle/Desktop")), "{}", t.dump());
}

#[test]
fn cd_offers_only_directories() {
    let mut t = Term::start("dirs", "");
    t.send("cd Desktop/Projects/\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/Projects/", "{}", t.dump());
    assert_eq!(t.line_below(), "", "no files for cd\n{}", t.dump());

    // cross-check: ls gets the files
    t.send(CTRL_U);
    t.send("ls Desktop/Projects/\t");
    assert_eq!(t.line_below(), "meeting.txt  plan.md", "{}", t.dump());
}

#[test]
fn long_list_is_capped_and_scrolls() {
    let mut t = Term::start("long", "");
    t.send("cd Music/\t");
    assert_eq!(t.cursor_line(), "$ cd Music/Album-", "common prefix\n{}", t.dump());
    assert!(t.find("…and 9 more rows").is_some(), "{}", t.dump());

    t.send(&format!("\t{}", DOWN.repeat(11)));
    assert_eq!(t.cursor_line(), "$ cd Music/Album-012/", "{}", t.dump());
    assert!(t.is_inverse("Album-012/"));
    assert!(t.find("rows 5–12 of 17").is_some(), "{}", t.dump());
    assert!(t.find("Album-001/").is_none(), "scrolled out at the top\n{}", t.dump());

    // the height is configurable
    t.send(&format!("{CTRL_U}fishybash rows 3\r"));
    t.send("cd Music/\t");
    assert!(t.find("…and 14 more rows").is_some(), "{}", t.dump());
}

#[test]
fn typing_closes_the_list() {
    let mut t = Term::start("close", "");
    t.send("cd \t");
    assert!(t.find("Documents/").is_some());
    t.send("x");
    assert_eq!(t.cursor_line(), "$ cd x", "{}", t.dump());
    assert_eq!(t.line_below(), "", "{}", t.dump());
}

#[test]
fn list_at_bottom_scrolls_and_ctrl_c_leaves_no_residue() {
    let mut t = Term::start("bottom", "");
    t.send("seq 40\r");
    assert_eq!(t.cursor().0, ROWS - 1, "prompt at the very bottom\n{}", t.dump());

    t.send("cd \t");
    assert_eq!(t.cursor().0, ROWS - 2, "the screen moved up one row\n{}", t.dump());
    assert_eq!(t.cursor_line(), "$ cd", "{}", t.dump());
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/  Music/", "{}", t.dump());

    t.send("\t\t");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());

    t.send(CTRL_C);
    assert_eq!(t.cursor_line(), "$", "{}", t.dump());
    assert!(t.find("Downloads/").is_none(), "no leftovers of the list\n{}", t.dump());
}

#[test]
fn typing_filters_the_open_list() {
    let mut t = Term::start("filter", "");
    t.send("cd \t");
    t.send("Do");
    assert_eq!(t.cursor_line(), "$ cd Do", "{}", t.dump());
    assert_eq!(t.line_below(), "Documents/  Downloads/", "filtered\n{}", t.dump());

    t.send(BACKSPACE); // loosens the filter
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/", "{}", t.dump());

    // TAB selects the first entry of the filtered list
    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Desktop/", "{}", t.dump());
    assert!(t.is_inverse("Desktop/"));
    assert!(t.find("Music/").is_none(), "Music stays filtered out\n{}", t.dump());
    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Documents/", "{}", t.dump());

    // typing with a selection accepts it and closes the list
    t.send("x");
    assert_eq!(t.cursor_line(), "$ cd Documents/x", "{}", t.dump());
    assert_eq!(t.line_below(), "", "{}", t.dump());
}

#[test]
fn filtering_down_to_one_entry_then_tab_completes() {
    let mut t = Term::start("filter1", "");
    t.send("cd \t");
    t.send("Dow");
    assert_eq!(t.line_below(), "Downloads/", "{}", t.dump());
    t.send("\t");
    assert_eq!(t.cursor_line(), "$ cd Downloads/", "{}", t.dump());
    assert_eq!(t.line_below(), "", "{}", t.dump());
}

#[test]
fn space_or_deleting_past_the_start_closes_the_list() {
    let mut t = Term::start("filterclose", "");
    t.send("cd Do\t");
    assert_eq!(t.line_below(), "Documents/  Downloads/", "{}", t.dump());
    t.send(BACKSPACE);
    assert_eq!(t.line_below(), "", "deleted past the start\n{}", t.dump());

    t.send(&format!("{CTRL_U}cd \t"));
    assert!(t.find("Music/").is_some());
    t.send(" ");
    assert_eq!(t.line_below(), "", "a space ends the word\n{}", t.dump());
}
