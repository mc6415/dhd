//! The helper as it is really run, but for polkit: started as a program
//! and talked to over its input and output, as whoever runs the tests.
//! Nothing here runs as root.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use dhd_core::Control;
use dhd_core::elevated::{Request, ask};
use dhd_core::ops::Clash;

fn helper() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dhd-root"))
}

#[test]
fn the_helper_copies_moves_renames_makes_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a b.txt"), "a").unwrap();
    fs::write(root.join("café.txt"), "c").unwrap();
    fs::create_dir(root.join("into")).unwrap();

    let control = Control::new();
    let report = ask(
        helper(),
        &Request::Copy {
            sources: vec![root.join("a b.txt"), root.join("café.txt")],
            dest: root.join("into"),
            clash: Clash::KeepBoth,
            begun: Vec::new(),
        },
        &control,
    );
    assert!(report.is_clean(), "{:?}", report.failed);
    assert_eq!(
        report.done,
        [root.join("into/a b.txt"), root.join("into/café.txt")]
    );
    assert_eq!(report.made, report.done);
    assert_eq!(control.items_done(), 2, "it said how far it got");
    assert_eq!(fs::read_to_string(root.join("into/café.txt")).unwrap(), "c");

    // The name is taken: left alone when told to skip.
    let report = ask(
        helper(),
        &Request::Move {
            sources: vec![root.join("a b.txt")],
            dest: root.join("into"),
            clash: Clash::Skip,
            begun: Vec::new(),
        },
        &Control::new(),
    );
    assert_eq!(report.skipped, [root.join("a b.txt")]);
    assert!(root.join("a b.txt").exists());

    let report = ask(
        helper(),
        &Request::Rename {
            path: root.join("a b.txt"),
            name: "renamed.txt".to_string(),
        },
        &Control::new(),
    );
    assert_eq!(
        report.moved,
        [(root.join("a b.txt"), root.join("renamed.txt"))]
    );
    assert!(root.join("renamed.txt").is_file());

    let report = ask(
        helper(),
        &Request::Create {
            parent: root.join("into"),
            name: "new folder".to_string(),
            folder: true,
        },
        &Control::new(),
    );
    assert_eq!(report.done, [root.join("into/new folder")]);
    assert!(root.join("into/new folder").is_dir());

    let report = ask(
        helper(),
        &Request::Delete(vec![root.join("into"), root.join("missing")]),
        &Control::new(),
    );
    assert_eq!(report.done, [root.join("into")]);
    assert!(!root.join("into").exists());
    // What went wrong comes back with the path it went wrong for.
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].0, root.join("missing"));
    assert!(
        root.join("renamed.txt").exists(),
        "and nothing else was touched"
    );
}

#[test]
fn the_helper_takes_no_arguments() {
    let output = helper().arg("/etc/passwd").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn a_stopped_operation_says_it_was_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let sources: Vec<PathBuf> = (0..400)
        .map(|n| {
            let path = root.join(format!("file-{n}"));
            fs::write(&path, vec![0u8; 256 * 1024]).unwrap();
            path
        })
        .collect();
    fs::create_dir(root.join("into")).unwrap();
    // Stopped before it began: the helper is told as soon as it has the
    // request, and gives up at the next file.
    let control = Control::new();
    control.cancel();
    let report = ask(
        helper(),
        &Request::Copy {
            sources,
            dest: root.join("into"),
            clash: Clash::KeepBoth,
            begun: Vec::new(),
        },
        &control,
    );
    assert!(report.cancelled, "{} copied", report.done.len());
    assert!(report.done.len() < 400);
}

#[test]
fn a_paused_operation_waits_in_the_helper_and_goes_on() {
    use std::sync::Arc;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let sources: Vec<PathBuf> = (0..200)
        .map(|n| {
            let path = root.join(format!("file-{n}"));
            fs::write(&path, vec![0u8; 256 * 1024]).unwrap();
            path
        })
        .collect();
    fs::create_dir(root.join("into")).unwrap();
    // Paused before it began: the helper is told as soon as it has the
    // request, and waits at the next file.
    let control = Arc::new(Control::new());
    control.pause();
    let made = |root: &std::path::Path| fs::read_dir(root.join("into")).unwrap().count();
    let watching = std::thread::spawn({
        let (control, root) = (control.clone(), root.clone());
        move || {
            std::thread::sleep(Duration::from_millis(400));
            let then = made(&root);
            std::thread::sleep(Duration::from_millis(400));
            let later = made(&root);
            control.resume();
            (then, later)
        }
    });
    let report = ask(
        helper(),
        &Request::Copy {
            sources,
            dest: root.join("into"),
            clash: Clash::KeepBoth,
            begun: Vec::new(),
        },
        &control,
    );
    let (then, later) = watching.join().unwrap();
    assert_eq!(then, later, "it went on while paused");
    assert!(then < 200, "it was done before it could be paused");
    assert!(
        report.is_clean() && !report.cancelled,
        "{:?}",
        report.failed
    );
    assert_eq!(report.done.len(), 200);
}

#[test]
fn the_helper_replaces_finishes_what_was_begun_and_moves_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("into/thing")).unwrap();
    fs::create_dir_all(root.join("from/thing")).unwrap();
    fs::write(root.join("from/hosts"), "newer").unwrap();
    fs::write(root.join("into/hosts"), "older").unwrap();
    fs::write(root.join("from/thing/a"), "aaa").unwrap();
    fs::write(root.join("from/thing/b"), "bb").unwrap();
    // The first try, as the user, got as far as one file of the folder.
    fs::write(root.join("into/thing/a"), "aaa").unwrap();

    // Told to replace, it does, and says what went. What was begun is
    // gone on with where it is, not begun again beside itself.
    let report = ask(
        helper(),
        &Request::Copy {
            sources: vec![root.join("from/hosts")],
            dest: root.join("into"),
            clash: Clash::Replace,
            begun: vec![(root.join("from/thing"), root.join("into/thing"))],
        },
        &Control::new(),
    );
    assert!(report.is_clean(), "{:?}", report.failed);
    assert_eq!(report.replaced, [root.join("into/hosts")]);
    assert_eq!(
        fs::read_to_string(root.join("into/hosts")).unwrap(),
        "newer"
    );
    assert_eq!(fs::read_to_string(root.join("into/thing/b")).unwrap(), "bb");
    assert!(!root.join("into/thing (1)").exists());
    assert_eq!(
        report.done,
        [root.join("into/thing"), root.join("into/hosts")]
    );

    // A move, and the way back from it.
    let report = ask(
        helper(),
        &Request::Move {
            sources: vec![root.join("from/thing")],
            dest: root.join("into"),
            clash: Clash::KeepBoth,
            begun: Vec::new(),
        },
        &Control::new(),
    );
    assert_eq!(
        report.moved,
        [(root.join("from/thing"), root.join("into/thing (1)"))]
    );
    let back: Vec<_> = report
        .moved
        .iter()
        .map(|(was, now)| (now.clone(), was.clone()))
        .collect();
    let report = ask(helper(), &Request::MoveBack(back), &Control::new());
    assert!(report.is_clean(), "{:?}", report.failed);
    assert_eq!(
        report.moved,
        [(root.join("into/thing (1)"), root.join("from/thing"))]
    );
    assert!(root.join("from/thing/a").is_file());
    assert!(!root.join("into/thing (1)").exists());
}
