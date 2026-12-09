//! The helper as it is really run, but for polkit: started as a program
//! and talked to over its input and output, as whoever runs the tests.
//! Nothing here runs as root.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use dhd_core::Control;
use dhd_core::elevated::{Request, ask};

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
            keep_both: true,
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
            keep_both: false,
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
            keep_both: true,
        },
        &control,
    );
    assert!(report.cancelled, "{} copied", report.done.len());
    assert!(report.done.len() < 400);
}
