//! Once the app is on disk, an unreadable receipt of another app never fails
//! the install. Old names that could not be moved are a note on a finished one.

use super::*;
use crate::manifest::Manifest;
use crate::registry::Meta;
use crate::replace::{self, Mode, Takeover};

/// Isolated, so `sync` never touches the profiles of whoever runs the tests.
fn paths_in(tag: &str) -> (Cleanup, Paths) {
    let dir = crate::archive::tests::temp_dir(tag);
    let paths = Paths {
        isolated: true,
        ..Paths::under(dir.clone())
    };
    (Cleanup(dir), paths)
}

fn app() -> App {
    let manifest = "name = \"Tool\"\nrepository = \"https://github.com/a/tool\"\nbinaries = [\"tool\"]";
    App {
        manifest: Manifest::parse(manifest, "tool").unwrap(),
        meta: Meta::default(),
    }
}

/// `program` is what is installed; `ls` still opens `old-tool`.
fn receipt(paths: &Paths, version: &str, program: &str) -> Receipt {
    Receipt {
        id: "tool".into(),
        name: "Tool".into(),
        version: version.into(),
        method: Method::Managed { format: Format::Zip },
        source: "https://example.com/tool.zip".into(),
        verification: Verification::PublisherChecksum,
        installed_at: 1,
        files: Vec::new(),
        executables: vec![paths.bin.join(program)],
        launch: None,
        gui: false,
        replaces: vec![Takeover {
            command: "ls".into(),
            mode: Mode::Redirect,
            program: paths.bin.join("old-tool").to_string_lossy().into_owned(),
        }],
        copies: Default::default(),
        sha256: None,
    }
}

fn script(paths: &Paths) -> String {
    let name = if cfg!(windows) { "replace.ps1" } else { "replace.sh" };
    fs::read_to_string(paths.data.join(name)).unwrap_or_default()
}

/// Version 1 is installed and `ls` opens it.
fn installed_before(paths: &Paths) {
    receipts::save(paths, &receipt(paths, "1.0.0", "old-tool")).unwrap();
    assert_eq!(replace::sync(paths).unwrap(), None);
    assert!(script(paths).contains("old-tool"), "script: {}", script(paths));
}

#[test]
fn an_unreadable_other_receipt_does_not_fail_a_finished_update() {
    let (_home, paths) = paths_in("finish-unreadable");
    installed_before(&paths);
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();

    let done = finish(&paths, receipt(&paths, "2.0.0", "new-tool"), &app())
        .expect("the app is on disk, so the update did not fail");

    assert_eq!(done.receipt.version, "2.0.0");
    let saved = receipts::load(&paths, "tool").unwrap();
    assert_eq!(saved.version, "2.0.0");
    assert!(
        saved.replaces[0].program.contains("new-tool"),
        "the saved takeover must follow the program: {:?}",
        saved.replaces
    );
    let script = script(&paths);
    assert!(
        script.contains("new-tool") && !script.contains("old-tool"),
        "script: {script}"
    );
    assert_eq!(done.note, None, "nothing was left behind");
}

#[test]
fn a_finished_update_moves_the_old_names_to_the_new_program() {
    let (_home, paths) = paths_in("finish-good");
    installed_before(&paths);

    let done = finish(&paths, receipt(&paths, "2.0.0", "new-tool"), &app()).unwrap();

    assert_eq!(done.note, None);
    assert_eq!(done.receipt.version, "2.0.0");
    assert_eq!(receipts::load(&paths, "tool").unwrap().version, "2.0.0");
    let script = script(&paths);
    assert!(
        script.contains("new-tool") && !script.contains("old-tool"),
        "script: {script}"
    );
}

/// Every receipt reads, but the script that moves the names cannot be written.
#[test]
fn a_failed_sync_does_not_fail_a_finished_update() {
    let (_home, paths) = paths_in("finish-sync-fails");
    installed_before(&paths);
    assert_eq!(replace::unreadable_note(&paths), None, "every receipt must read here");
    assert_a_failed_sync_is_a_note(&paths);
}

#[test]
fn a_failed_sync_beside_an_unreadable_receipt_does_not_fail_a_finished_update() {
    let (_home, paths) = paths_in("finish-sync-fails-unreadable");
    installed_before(&paths);
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    assert_a_failed_sync_is_a_note(&paths);
}

fn assert_a_failed_sync_is_a_note(paths: &Paths) {
    // A file cannot replace a directory with something in it, on any platform.
    let name = if cfg!(windows) { "replace.ps1" } else { "replace.sh" };
    let in_the_way = paths.data.join(name);
    fs::remove_file(&in_the_way).unwrap();
    fs::create_dir(&in_the_way).unwrap();
    fs::write(in_the_way.join("keep"), "").unwrap();
    assert!(replace::sync(paths).is_err(), "sync itself must fail here");

    let done = finish(paths, receipt(paths, "2.0.0", "new-tool"), &app())
        .expect("the app is on disk and its receipt is saved, so the update did not fail");

    assert_eq!(done.receipt.version, "2.0.0");
    let saved = receipts::load(paths, "tool").unwrap();
    assert_eq!(saved.version, "2.0.0");
    assert!(
        saved.replaces[0].program.contains("new-tool"),
        "the saved takeover must follow the program: {:?}",
        saved.replaces
    );
    let note = done.note.expect("the old names were left behind, which must be said");
    assert!(note.contains("old names could not be moved"), "note: {note}");
}

#[test]
fn an_install_over_a_torn_receipt_keeps_it_and_says_so() {
    let (_home, paths) = paths_in("finish-torn");
    fs::create_dir_all(&paths.receipts).unwrap();
    fs::write(paths.receipts.join("tool.toml"), "").unwrap();
    let fresh = Receipt {
        replaces: Vec::new(),
        ..receipt(&paths, "2.0.0", "new-tool")
    };

    let done = finish(&paths, fresh, &app()).unwrap();

    let bad = paths.receipts.join("tool.toml.bad");
    assert!(bad.exists(), "the torn receipt was written over without a copy");
    let note = done.note.expect("keeping the old receipt must be said");
    assert!(note.contains(&bad.display().to_string()), "note: {note}");
    assert_eq!(receipts::load(&paths, "tool").unwrap().version, "2.0.0");
}

/// The fresh receipt has no names, so the script must not have them either:
/// uninstall would not know to take them out.
#[test]
fn an_install_over_a_torn_receipt_gives_back_its_old_names() {
    let (_home, paths) = paths_in("finish-torn-names");
    installed_before(&paths);
    fs::write(paths.receipts.join("tool.toml"), "").unwrap();
    let fresh = Receipt {
        replaces: Vec::new(),
        ..receipt(&paths, "2.0.0", "new-tool")
    };
    let assert_no_name = |when: &str| {
        for name in ["replace.sh", "replace.fish", "replace.ps1"] {
            let left = fs::read_to_string(paths.data.join(name)).unwrap_or_default();
            assert!(!left.contains("old-tool"), "{when}: {name} still has `ls`: {left}");
        }
    };

    let done = finish(&paths, fresh, &app()).unwrap();

    let note = done.note.expect("keeping the old receipt must be said");
    assert!(note.contains("tool.toml.bad"), "note: {note}");
    assert_no_name("after the install");

    fs::write(paths.receipts.join("other.toml"), "").unwrap();
    uninstall(&done.receipt, &paths, false).unwrap();
    assert_no_name("after the uninstall");
}
