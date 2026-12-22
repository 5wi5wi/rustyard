//! `restore` must not claim the original opens again when `sync` would
//! change nothing because a receipt could not be read.

use super::*;
use crate::assets::Format;
use crate::receipts::Verification;

/// Isolated, so `sync` never touches the profiles of whoever runs the tests.
fn paths_in(tag: &str) -> (PathBuf, Paths) {
    let dir = crate::archive::tests::temp_dir(tag);
    let paths = Paths {
        isolated: true,
        ..Paths::under(dir.clone())
    };
    (dir, paths)
}

fn native(paths: &Paths) -> PathBuf {
    generated(paths, if cfg!(windows) { Family::PowerShell } else { Family::Sh })
}

fn receipt(id: &str, command: &str, mode: Mode) -> Receipt {
    let program = if cfg!(windows) { r"C:\apps\eza.exe" } else { "/apps/eza" };
    Receipt {
        id: id.into(),
        name: id.into(),
        version: "1.0.0".into(),
        method: Method::Managed { format: Format::Zip },
        source: "https://example.com/eza.zip".into(),
        verification: Verification::PublisherChecksum,
        installed_at: 1,
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: false,
        replaces: vec![Takeover {
            command: command.into(),
            mode,
            program: program.into(),
        }],
        copies: Default::default(),
        sha256: None,
    }
}

/// Saves a receipt with a takeover and syncs; returns the script's bytes.
fn synced(paths: &Paths, r: &Receipt) -> Vec<u8> {
    receipts::save(paths, r).unwrap();
    assert_eq!(sync(paths).unwrap(), None);
    let script = native(paths);
    assert!(script.exists(), "sync wrote no {}", script.display());
    fs::read(script).unwrap()
}

#[test]
fn restore_with_an_unreadable_receipt_fails_and_changes_nothing() {
    let (dir, paths) = paths_in("restore-unreadable");
    let before = synced(&paths, &receipt("a-id", "ls", Mode::Redirect));
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let msg = restore(&paths, "a-id").unwrap_err().to_string();
    assert!(msg.contains("could not be read"), "message: {msg}");
    assert_eq!(
        receipts::load(&paths, "a-id").unwrap().replaces.len(),
        1,
        "restore dropped the takeover from the receipt"
    );
    let script = native(&paths);
    assert!(script.exists(), "restore removed {}", script.display());
    assert_eq!(fs::read(script).unwrap(), before, "restore rewrote the script");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn apply_with_an_unreadable_receipt_fails_and_changes_nothing() {
    let (dir, paths) = paths_in("apply-unreadable");
    let r = receipt("eza", "ls", Mode::Redirect);
    let before = synced(&paths, &r);
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let manifest = "name = \"eza\"\nrepository = \"https://github.com/a/eza\"\nbinaries = [\"eza\"]";
    let app = App {
        manifest: crate::manifest::Manifest::parse(manifest, "eza").unwrap(),
        meta: Default::default(),
    };
    let msg = apply(&paths, &app, &["cat".to_string()], Mode::Redirect)
        .unwrap_err()
        .to_string();
    assert!(msg.contains("could not be read"), "message: {msg}");
    assert_eq!(receipts::load(&paths, "eza").unwrap(), r, "apply changed the receipt");
    assert_eq!(fs::read(native(&paths)).unwrap(), before, "apply rewrote the script");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn restore_with_good_receipts_opens_the_original_again() {
    let (dir, paths) = paths_in("restore-good");
    synced(&paths, &receipt("a-id", "ls", Mode::Redirect));
    let msg = restore(&paths, "a-id").unwrap();
    assert!(msg.contains("opens the original again"), "message: {msg}");
    let script = native(&paths);
    assert!(!script.exists(), "no takeovers left, yet {} remains", script.display());
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_restore_while_powershell_answers_is_not_undone() {
    let (dir, paths) = paths_in("restore-during-sync");
    synced(&paths, &receipt("a-id", "ls", Mode::Redirect));
    let file = dir.join("profile.ps1");
    let profile = || Profile {
        family: Family::PowerShell,
        file: file.clone(),
    };
    let (during, there) = (paths.clone(), profile());
    let there = std::cell::Cell::new(Some(there));
    let restored_meanwhile: Allowed = Box::new(move || {
        let mut r = receipts::load(&during, "a-id").unwrap();
        r.replaces.clear();
        receipts::save(&during, &r).unwrap();
        sync_with(&during, vec![(there.take().unwrap(), Box::new(|| true))]).unwrap();
        true
    });
    sync_with(&paths, vec![(profile(), restored_meanwhile)]).unwrap();
    assert!(!generated(&paths, Family::PowerShell).exists(), "the script came back");
    assert!(!file.exists(), "the profile line came back");
    fs::remove_dir_all(dir).ok();
}
