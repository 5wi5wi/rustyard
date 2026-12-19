//! While a receipt cannot be read, `sync` must not act as if its takeovers
//! were gone: nothing generated is written or removed. Uninstall still takes
//! out the names of the app it removes, and only those.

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

fn assert_left_alone(paths: &Paths, before: &[u8]) {
    let msg = sync(paths).unwrap();
    let msg = msg.expect("sync must say receipts could not be read");
    assert!(msg.contains("could not be read"), "message: {msg}");
    let script = native(paths);
    assert!(script.exists(), "sync removed {}", script.display());
    assert_eq!(fs::read(script).unwrap(), before, "sync rewrote the script");
}

#[test]
fn a_garbled_receipt_keeps_its_takeover() {
    let (dir, paths) = paths_in("replace-garbled");
    let before = synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    fs::write(paths.receipts.join("eza.toml"), "id = [not toml").unwrap();
    assert_left_alone(&paths, &before);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn an_empty_receipt_from_a_torn_write_keeps_its_takeover() {
    let (dir, paths) = paths_in("replace-torn");
    let before = synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    fs::write(paths.receipts.join("eza.toml"), b"").unwrap();
    assert_left_alone(&paths, &before);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn an_unreadable_other_receipt_stops_every_change() {
    let (dir, paths) = paths_in("replace-other");
    let before = synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    // A change that would rewrite the script if sync went ahead.
    receipts::save(&paths, &receipt("eza", "dir", Mode::Retire)).unwrap();
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    assert_left_alone(&paths, &before);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn good_receipts_sync_as_before() {
    let (dir, paths) = paths_in("replace-good");
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    receipts::save(&paths, &receipt("bat", "cat", Mode::Retire)).unwrap();
    assert_eq!(sync(&paths).unwrap(), None);
    let text = fs::read_to_string(native(&paths)).unwrap();
    assert!(text.contains("ls") && text.contains("cat"), "script: {text}");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn the_note_names_the_unreadable_receipt() {
    let (dir, paths) = paths_in("replace-names");
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let msg = sync(&paths).unwrap().expect("sync must say receipts could not be read");
    assert!(msg.contains("could not be read"), "message: {msg}");
    assert!(msg.contains("other.toml"), "the note must name the file: {msg}");
    assert!(!msg.contains("eza.toml"), "a good receipt is not unreadable: {msg}");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn uninstall_with_an_unreadable_receipt_tells_the_user() {
    let (dir, paths) = paths_in("uninstall-unreadable");
    let r = receipt("eza", "ls", Mode::Redirect);
    synced(&paths, &r);
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();

    let removal = crate::install::uninstall(&r, &paths, false).unwrap();

    let message = removal.message.unwrap_or_default();
    assert!(
        message.contains("could not be read") && message.contains("other.toml"),
        "uninstall did not say which receipt could not be read: {message:?}"
    );
    fs::remove_dir_all(dir).ok();
}

const FAMILIES: [Family; 3] = [Family::Sh, Family::Fish, Family::PowerShell];

fn takeover(command: &str, mode: Mode) -> Takeover {
    receipt("any", command, mode).replaces.remove(0)
}

/// Whether a line of a generated script belongs to `command`.
fn is_for(family: Family, line: &str, command: &str) -> bool {
    match family {
        Family::Sh => line.starts_with(&format!("alias {command}=")),
        Family::Fish => line.starts_with(&format!("function {command};")),
        Family::PowerShell => {
            line.starts_with(&format!("Set-Alias -Name '{command}' "))
                || (line.starts_with("function global:__rustyard_retired_")
                    && line.contains(&format!("Write-Host '{command} has been replaced.")))
        }
    }
}

/// Writes every family's script with `all`, uninstalls an app that had taken
/// over `gone` while another receipt is unreadable, and checks that each
/// script lost the lines of `gone` and not one byte more.
fn assert_uninstall_removes_only(all: &[Takeover], gone: &[&str]) {
    let case = format!("{all:?} without {gone:?}");
    let (dir, paths) = paths_in("uninstall-only");
    let mut r = receipt("eza", "ls", Mode::Redirect);
    r.replaces = all
        .iter()
        .filter(|t| gone.contains(&t.command.as_str()))
        .cloned()
        .collect();
    assert_eq!(r.replaces.len(), gone.len(), "{case}");
    receipts::save(&paths, &r).unwrap();
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let helpers = r.replaces.iter().filter(|t| t.mode == Mode::Retire).count();
    let kept = FAMILIES.map(|family| {
        let before = script(family, all);
        fs::write(generated(&paths, family), &before).unwrap();
        let kept: String = before
            .split_inclusive('\n')
            .filter(|l| !gone.iter().any(|c| is_for(family, l, c)))
            .collect();
        let dropped = before.lines().count() - kept.lines().count();
        let expected = gone.len() + if family == Family::PowerShell { helpers } else { 0 };
        assert_eq!(dropped, expected, "{case}: {family:?}: the test misread the script");
        kept
    });

    let removal = crate::install::uninstall(&r, &paths, false).unwrap();

    let message = removal.message.unwrap_or_default();
    assert!(
        message.contains("could not be read") && message.contains("other.toml"),
        "{case}: message: {message:?}"
    );
    for (family, kept) in FAMILIES.into_iter().zip(kept) {
        let file = generated(&paths, family);
        if all.len() == gone.len() {
            assert!(!file.exists(), "{case}: {family:?}: a script without names was left");
            continue;
        }
        let after = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{case}: {family:?}: {e}"));
        assert_eq!(after, kept, "{case}: {family:?}");
    }
    fs::remove_dir_all(dir).ok();
}

/// What `rustyard self uninstall --apps` does. No later start is left to
/// clean up, so the uninstalls themselves must.
#[test]
fn uninstalling_everything_beside_an_unreadable_receipt_leaves_no_old_name() {
    let (dir, paths) = paths_in("uninstall-everything");
    receipts::save(&paths, &receipt("bat", "cat", Mode::Retire)).unwrap();
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();

    let readable = receipts::load_all(&paths);
    assert_eq!(readable.len(), 2);
    for r in readable {
        crate::install::uninstall(&r, &paths, false).unwrap();
    }
    crate::self_install::uninstall(&paths).unwrap();

    for family in FAMILIES {
        let left = fs::read_to_string(generated(&paths, family)).unwrap_or_default();
        assert_eq!(left, "", "{family:?}: the apps are gone, yet their old names are not");
        assert!(!generated(&paths, family).exists(), "{family:?}");
    }
    fs::remove_dir_all(dir).ok();
}

#[test]
fn uninstall_beside_an_unreadable_receipt_removes_only_its_own_name() {
    for gone in [Mode::Redirect, Mode::Retire] {
        for other in [Mode::Redirect, Mode::Retire] {
            let (ls, cat) = (takeover("ls", gone), takeover("cat", other));
            assert_uninstall_removes_only(&[ls.clone(), cat.clone()], &["ls"]);
            assert_uninstall_removes_only(&[cat, ls], &["ls"]);
        }
    }
}

#[test]
fn uninstall_beside_an_unreadable_receipt_removes_all_its_own_names() {
    let all = [
        takeover("ls", Mode::Redirect),
        takeover("cat", Mode::Retire),
        takeover("dir", Mode::Retire),
    ];
    assert_uninstall_removes_only(&all, &["ls", "dir"]);
}

#[test]
fn uninstall_beside_an_unreadable_receipt_removes_a_script_with_no_name_left() {
    for mode in [Mode::Redirect, Mode::Retire] {
        assert_uninstall_removes_only(&[takeover("ls", mode)], &["ls"]);
    }
}

#[test]
fn uninstall_tells_a_name_from_one_it_is_part_of() {
    for (one, two) in [("l", "ls"), ("s", "ls"), ("python3", "python3.11"), ("g", "g++")] {
        for mode in [Mode::Redirect, Mode::Retire] {
            let all = [takeover(one, mode), takeover(two, mode)];
            assert_uninstall_removes_only(&all, &[one]);
            assert_uninstall_removes_only(&all, &[two]);
        }
    }
}

/// The helpers in the PowerShell script are numbered: 1 is not 10.
#[test]
fn uninstall_tells_a_retired_names_helper_from_one_with_a_longer_number() {
    let all: Vec<Takeover> = (0..12)
        .map(|i| takeover(&format!("old-{i}-name"), Mode::Retire))
        .collect();
    assert_uninstall_removes_only(&all, &["old-1-name"]);
}

#[test]
fn uninstall_beside_an_unreadable_receipt_writes_no_script_that_was_not_there() {
    let (dir, paths) = paths_in("uninstall-native-only");
    let r = receipt("eza", "ls", Mode::Redirect);
    receipts::save(&paths, &receipt("bat", "cat", Mode::Redirect)).unwrap();
    synced(&paths, &r);
    fs::write(paths.receipts.join("bat.toml"), "id = [not toml").unwrap();

    crate::install::uninstall(&r, &paths, false).unwrap();

    for family in FAMILIES {
        let file = generated(&paths, family);
        assert_eq!(file.exists(), is_native(family), "{family:?}");
        if file.exists() {
            let expected = script(family, &[takeover("cat", Mode::Redirect)]);
            assert_eq!(fs::read_to_string(file).unwrap(), expected, "{family:?}");
        }
    }
    fs::remove_dir_all(dir).ok();
}

/// Rustyard versions before uninstall removed the names itself left them in
/// the script.
#[test]
fn names_left_by_uninstall_are_behind_once_every_receipt_reads() {
    let (dir, paths) = paths_in("behind-uninstall");
    let r = receipt("eza", "ls", Mode::Redirect);
    let before = synced(&paths, &r);
    let other = paths.receipts.join("other.toml");
    fs::write(&other, "id = [not toml").unwrap();
    crate::install::uninstall(&r, &paths, false).unwrap();
    fs::write(native(&paths), before).unwrap();
    assert!(
        !behind(&paths),
        "sync would change nothing while a receipt is unreadable"
    );

    fs::remove_file(&other).unwrap();
    assert!(behind(&paths), "`ls` still opens the removed program");

    assert_eq!(sync(&paths).unwrap(), None);
    let left = fs::read_to_string(native(&paths)).unwrap_or_default();
    assert!(!left.contains("eza"), "script: {left}");
    assert!(!behind(&paths), "sync brought everything in line");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn behind_is_whether_the_script_differs_from_the_receipts() {
    let (dir, paths) = paths_in("behind-normal");
    assert!(!behind(&paths), "an empty home has nothing to do");
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    assert!(!behind(&paths), "just synced");

    receipts::save(&paths, &receipt("bat", "cat", Mode::Retire)).unwrap();
    assert!(behind(&paths), "`cat` is in a receipt but not in the script");
    assert_eq!(sync(&paths).unwrap(), None);
    assert!(!behind(&paths), "synced again");
    fs::remove_dir_all(dir).ok();
}

/// Puts a file where the receipts folder was, so it exists but cannot be
/// listed on any platform.
fn make_unlistable(paths: &Paths) {
    fs::remove_dir_all(&paths.receipts).unwrap();
    fs::write(&paths.receipts, b"not a folder").unwrap();
    let kind = fs::read_dir(&paths.receipts).unwrap_err().kind();
    assert_eq!(kind, std::io::ErrorKind::NotADirectory);
}

#[test]
fn a_receipts_folder_that_cannot_be_listed_is_unreadable() {
    let (dir, paths) = paths_in("unlistable-unreadable");
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    make_unlistable(&paths);
    assert!(
        !receipts::unreadable(&paths).is_empty(),
        "a folder that cannot be listed looks like no receipts"
    );
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_receipts_folder_that_cannot_be_listed_keeps_every_takeover() {
    let (dir, paths) = paths_in("unlistable-sync");
    let before = synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    make_unlistable(&paths);
    let msg = sync(&paths);
    let script = native(&paths);
    assert!(script.exists(), "sync removed {}", script.display());
    assert!(fs::read(script).unwrap() == before, "sync rewrote the script");
    let msg = msg.unwrap().expect("sync must say receipts could not be read");
    assert!(msg.contains("could not be read"), "message: {msg}");
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_receipts_folder_that_cannot_be_listed_is_not_behind() {
    let (dir, paths) = paths_in("unlistable-behind");
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    make_unlistable(&paths);
    assert!(
        !behind(&paths),
        "sync would change nothing while the folder cannot be listed"
    );
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_missing_receipts_folder_has_no_unreadable_receipts() {
    let (dir, paths) = paths_in("missing-receipts");
    synced(&paths, &receipt("eza", "ls", Mode::Redirect));
    fs::remove_dir_all(&paths.receipts).unwrap();
    assert!(receipts::unreadable(&paths).is_empty());
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_profile_keeps_the_load_line_until_the_last_name_goes() {
    const ABOVE: &str = "# mine\r\nexport A=1\n";
    const BELOW: &str = "\n# also mine\r\nexport B=2";
    for family in FAMILIES {
        let (dir, paths) = paths_in("release-profile");
        let file = dir.join("profile");
        fs::write(&file, ABOVE).unwrap();
        let profiles = [Profile {
            family,
            file: file.clone(),
        }];
        let (ls, cat) = (takeover("ls", Mode::Redirect), takeover("cat", Mode::Retire));
        write(&paths, &[ls.clone(), cat.clone()], &profiles).unwrap();
        let line = load_line(family, &generated(&paths, family));
        let loaded = format!("{ABOVE}{line}\n{BELOW}");
        fs::write(&file, &loaded).unwrap();

        release_in(&paths, &[ls], &profiles).unwrap();
        assert!(
            generated(&paths, family).exists(),
            "{family:?}: `cat` is still taken over"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), loaded, "{family:?}");

        release_in(&paths, &[cat], &profiles).unwrap();
        assert!(!generated(&paths, family).exists(), "{family:?}");
        let own = format!("{ABOVE}{BELOW}");
        assert_eq!(fs::read_to_string(&file).unwrap(), own, "{family:?}");
        fs::remove_dir_all(dir).ok();
    }
}
