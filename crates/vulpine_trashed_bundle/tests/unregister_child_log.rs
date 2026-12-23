//! The child that unregisters a trashed app writes its own line to the login items log. It keeps the rules `append_log`
//! keeps: a link anywhere on the way is refused, what is missing is made, and no control or direction character is
//! written.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::Command;

use vulpine_trashed_bundle::{unregister_command, Plan, When, LABELS, LOG};

/// A trashed app under `root` whose executable is `script`, with an escape sequence and a direction character in its name.
fn app(root: &Path, script: &str) -> Plan {
    let plan = Plan::for_app(LABELS[0], root.join("Vulpine\u{1b}[2J\u{202e} Gateway.app"));
    fs::create_dir_all(plan.unregister.parent().unwrap()).unwrap();
    fs::write(&plan.unregister, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&plan.unregister, fs::Permissions::from_mode(0o755)).unwrap();
    plan
}

fn run(plan: &Plan, home: &Path) {
    let argv = unregister_command(plan, When::Dragged, home);
    let status = Command::new(&argv[0]).args(&argv[1..]).status().unwrap();
    assert!(status.success());
}

/// Neither the home nor the log is there at first: both are made, and the next line is appended.
#[test]
fn the_line_is_clean_and_a_missing_log_is_made() {
    let root = tempdir("clean");
    let home = root.join("home");
    let log = home.join(LOG);
    run(
        &app(
            &root,
            r"printf '\033\n\033[31mok\007 \342\200\256x\nmore\n'",
        ),
        &home,
    );
    run(&app(&root, "true"), &home);
    let text = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text:?}");
    let want = format!(" {} dragged unregister=[31mok ???x app=", LABELS[0]);
    assert!(lines[0].contains(&want), "{text:?}");
    assert!(lines[0].ends_with("/Vulpine[2J Gateway.app"), "{text:?}");
    assert!(lines[1].contains(" unregister=none app="), "{text:?}");
    let mode = fs::metadata(&log).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // `append_log` cuts a line at 4096 bytes; here the answer is cut.
    let long = r#"awk 'BEGIN {while (i++ < 9000) printf "a"}'"#;
    run(&app(&root, long), &home);
    let text = fs::read_to_string(&log).unwrap();
    let last = text.lines().last().unwrap();
    assert_eq!(last.matches('a').count() / 1024, 1, "{}", last.len());
    assert!(last.len() < 4096, "{}", last.len());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_link_on_the_way_to_the_log_is_refused() {
    let root = tempdir("links");
    let plan = app(&root, "echo ok");
    let on_the_way = ["", "Library", "Library/Logs", "Library/Logs/Vulpine", LOG];
    for (nth, at) in on_the_way.into_iter().enumerate() {
        // A link to something, then a link to nothing.
        for there in [true, false] {
            let case = root.join(format!("case-{nth}-{there}"));
            let (home, target) = (case.join("home"), case.join("elsewhere"));
            let link = if at.is_empty() {
                home.clone()
            } else {
                home.join(at)
            };
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            match (there, at == LOG) {
                (true, true) => fs::write(&target, "").unwrap(),
                (true, false) => fs::create_dir(&target).unwrap(),
                (false, _) => {}
            }
            symlink(&target, &link).unwrap();
            run(&plan, &home);
            assert_eq!(target.exists(), there, "{at:?}: the link's target was made");
            if there && at == LOG {
                assert_eq!(fs::read_to_string(&target).unwrap(), "", "{at:?}");
            } else if there {
                assert_eq!(fs::read_dir(&target).unwrap().count(), 0, "{at:?}");
            }
        }
    }
    fs::remove_dir_all(&root).unwrap();
}

fn tempdir(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("vulpine-child-{name}-{}", std::process::id()));
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    root
}
