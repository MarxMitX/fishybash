//! Activation via eval "$(fishybash init bash)".

use crate::support::*;

#[test]
fn eval_init_activates_fishybash_from_build_dir() {
    let cli = cli_path();
    let _ = so_path(); // makes sure libfishybash.so sits next to the program
    let init = format!(r#"eval "$('{}' init bash)""#, cli.display());
    let mut t = Term::start_raw("init", &init);
    t.send("fishybash\r");
    assert!(t.find(&format!("fishyBash {}: active", env!("CARGO_PKG_VERSION"))).is_some(), "{}", t.dump());
    t.send("cd \t");
    assert_eq!(t.line_below(), "Desktop/    Documents/  Downloads/  Music/", "{}", t.dump());

    // sourcing again (e.g. `. ~/.bashrc`): no error message, stays active
    t.send(&format!("{CTRL_U}{init}; echo \"status:$?\"\r"));
    assert!(t.rows().iter().any(|l| l == "status:0"), "{}", t.dump());
    assert!(!t.rows().iter().any(|l| l.contains("could not load")), "{}", t.dump());
    t.send("fishybash init bash\r");
    assert!(t.find("# fishyBash is already loaded").is_some(), "the builtin answers\n{}", t.dump());
}

#[test]
fn eval_init_finds_library_in_installed_layout() {
    // as after ./install.sh:  <prefix>/bin/fishybash  +  <prefix>/lib/fishybash/libfishybash.so
    let prefix = std::env::temp_dir().join(format!("fishybash-e2e-{}-prefix", std::process::id()));
    let _ = std::fs::remove_dir_all(&prefix);
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    std::fs::create_dir_all(prefix.join("lib/fishybash")).unwrap();
    std::fs::copy(cli_path(), prefix.join("bin/fishybash")).unwrap();
    std::fs::copy(so_path(), prefix.join("lib/fishybash/libfishybash.so")).unwrap();

    let out = std::process::Command::new(prefix.join("bin/fishybash")).arg("lib-path").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        prefix.join("lib/fishybash/libfishybash.so").display().to_string()
    );

    let mut t = Term::start_raw(
        "installed",
        &format!(r#"PATH="{}/bin:$PATH"; eval "$(fishybash init bash)""#, prefix.display()),
    );
    t.send("fishybash\r");
    assert!(t.find(&format!("fishyBash {}: active", env!("CARGO_PKG_VERSION"))).is_some(), "{}", t.dump());
    t.type_slowly("echo he");
    assert_eq!(t.cursor_line(), "$ echo hello-world-in-the-history", "{}", t.dump());
    drop(t);
    let _ = std::fs::remove_dir_all(&prefix);
}
