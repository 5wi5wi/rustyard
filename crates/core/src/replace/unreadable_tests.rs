//! While a receipt cannot be read, `sync` must not act as if its takeovers
//! were gone: no name is added or removed, and only names of readable receipts
//! follow their program. Uninstall still takes out the names of the app it
//! removes, and only those.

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
    let mut r = receipt("eza", "ls", Mode::Redirect);
    r.replaces = all
        .iter()
        .filter(|t| gone.contains(&t.command.as_str()))
        .cloned()
        .collect();
    assert_eq!(r.replaces.len(), gone.len(), "{all:?} without {gone:?}");
    assert_uninstall_of(&r, all, gone);
}

/// The same for `r` as it is, which may not know the names it has in `all`.
fn assert_uninstall_of(r: &Receipt, all: &[Takeover], gone: &[&str]) {
    let case = format!("{:?} in {all:?} without {gone:?}", r.executables);
    let (dir, paths) = paths_in("uninstall-only");
    receipts::save(&paths, r).unwrap();
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let helpers = all
        .iter()
        .filter(|t| t.mode == Mode::Retire && gone.contains(&t.command.as_str()))
        .count();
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

    let message = crate::install::uninstall(r, &paths, false).unwrap().message;

    if gone.is_empty() {
        assert_eq!(message, None, "{case}");
    } else {
        let message = message.unwrap_or_default();
        assert!(
            message.contains("could not be read") && message.contains("other.toml"),
            "{case}: message: {message:?}"
        );
    }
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

/// Nor is one name's helper in the PowerShell script that of a similar name.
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

/// A name can be in the script but in no receipt. Uninstall is the last chance
/// to take it out before its program is gone.
#[test]
fn uninstall_removes_a_leftover_name_its_receipt_does_not_have() {
    let (dir, paths) = paths_in("uninstall-leftover");
    let mut r = receipt("eza", "ls", Mode::Redirect);
    let before = synced(&paths, &r);
    r.replaces.clear();
    receipts::save(&paths, &r).unwrap();
    assert_eq!(sync(&paths).unwrap(), None);
    fs::write(native(&paths), before).unwrap();

    crate::install::uninstall(&r, &paths, false).unwrap();

    for family in FAMILIES {
        let left = fs::read_to_string(generated(&paths, family)).unwrap_or_default();
        assert_eq!(left, "", "{family:?}: `ls` still opens the removed program");
        assert!(!generated(&paths, family).exists(), "{family:?}");
    }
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

#[test]
fn a_profile_that_is_not_utf8_keeps_no_family_from_losing_the_name() {
    const OWN: &str = "# mine\n";
    for broken in FAMILIES {
        let (dir, paths) = paths_in("release-latin1");
        let profiles = FAMILIES.map(|family| Profile {
            family,
            file: dir.join(format!("profile-{family:?}")),
        });
        for p in &profiles {
            fs::write(&p.file, OWN).unwrap();
        }
        let ls = takeover("ls", Mode::Redirect);
        write(&paths, std::slice::from_ref(&ls), &profiles).unwrap();
        let bad = &profiles.iter().find(|p| p.family == broken).unwrap().file;
        let mut latin1 = fs::read(bad).unwrap();
        latin1.extend_from_slice(b"# bl\xe5b\xe6r\n");
        fs::write(bad, &latin1).unwrap();

        let err = release_in(&paths, &[ls], &profiles).expect_err("a profile was left as it was");

        assert!(err.to_string().contains("is not UTF-8 text"), "{broken:?}: {err}");
        for p in &profiles {
            let (family, script) = (p.family, generated(&paths, p.family));
            assert!(
                !script.exists(),
                "{broken:?} is not UTF-8: {family:?} still has the name"
            );
            let expected = if family == broken { &latin1[..] } else { OWN.as_bytes() };
            assert!(
                fs::read(&p.file).unwrap() == expected,
                "{broken:?} is not UTF-8: the profile of {family:?}"
            );
        }
        fs::remove_dir_all(dir).ok();
    }
}

/// Puts a folder with a file in it where the script of `family` goes.
fn block(paths: &Paths, family: Family) -> PathBuf {
    let file = generated(paths, family);
    fs::remove_file(&file).ok();
    fs::create_dir_all(&file).unwrap();
    fs::write(file.join("keep"), "").unwrap();
    file
}

#[test]
fn a_script_that_cannot_be_changed_is_named_and_stops_no_other() {
    let sets: [&[Family]; 4] = [
        &[Family::Sh],
        &[Family::Fish],
        &[Family::PowerShell],
        &[Family::Sh, Family::PowerShell],
    ];
    for blocked in sets {
        for left in [Vec::new(), vec![takeover("cat", Mode::Retire)]] {
            let case = format!("{blocked:?} blocked, {left:?} left");
            let (dir, paths) = paths_in("write-goes-on");
            let profiles = FAMILIES.map(|family| Profile {
                family,
                file: dir.join(format!("profile-{family:?}")),
            });
            for p in &profiles {
                fs::write(&p.file, "# mine\n").unwrap();
            }
            write(&paths, &[takeover("ls", Mode::Redirect)], &profiles).unwrap();
            for family in blocked {
                block(&paths, *family);
            }

            let err = write(&paths, &left, &profiles).expect_err(&case).to_string();

            for p in &profiles {
                let file = generated(&paths, p.family);
                let is_blocked = blocked.contains(&p.family);
                assert_eq!(err.contains(&file.display().to_string()), is_blocked, "{case}: {err}");
                if !is_blocked {
                    let now = fs::read_to_string(&file).unwrap_or_default();
                    let expected = if left.is_empty() {
                        String::new()
                    } else {
                        script(p.family, &left)
                    };
                    assert_eq!(now, expected, "{case}: {:?}", p.family);
                }
                let loads = fs::read_to_string(&p.file).unwrap().contains(MARKER);
                assert_eq!(loads, !left.is_empty(), "{case}: the profile of {:?}", p.family);
            }
            fs::remove_dir_all(dir).ok();
        }
    }
}

/// The one line in a profile loads the names of every app, so nobody may be
/// told to remove it while a script is left.
#[test]
fn a_note_on_a_profile_alone_says_no_name_is_left() {
    for others in [true, false] {
        let (dir, paths) = paths_in("note-profile");
        let eza = receipt("eza", "ls", Mode::Redirect);
        let bat = receipt("bat", "cat", Mode::Retire);
        if others {
            receipts::save(&paths, &bat).unwrap();
        }
        let profile = dir.join(".bashrc");
        let profiles = [Profile {
            family: Family::Sh,
            file: profile.clone(),
        }];
        let both = [eza.replaces.clone(), takeovers(&paths)].concat();
        write(&paths, &both, &profiles).unwrap();
        let mut latin1 = fs::read(&profile).unwrap();
        latin1.extend_from_slice(b"# bl\xe5b\xe6r\n");
        fs::write(&profile, &latin1).unwrap();
        let why = write(&paths, &takeovers(&paths), &profiles).expect_err("the profile is not UTF-8");

        let (left, note) = left_note(&paths, &eza, &why, true);

        let case = format!("others: {others}: {note}");
        assert!(!left, "{case}");
        assert!(note.contains("No old name of eza is left"), "{case}");
        assert!(note.contains(&profile.display().to_string()), "{case}");
        assert!(!note.contains("An old name may be left"), "{case}");
        assert!(!note.contains("lines for eza"), "{case}");
        assert_eq!(note.contains("remove Rustyard's line from it"), !others, "{case}");
        fs::remove_dir_all(dir).ok();
    }
}

/// The last app goes and its script cannot be removed. Without the line in a
/// profile that loads it, no terminal has the name.
#[test]
fn a_script_that_no_profile_loads_leaves_no_name() {
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    for loaded in [false, true] {
        let (dir, paths) = paths_in("note-unloaded");
        let eza = receipt("eza", "ls", Mode::Redirect);
        let profiles = [Profile {
            family,
            file: dir.join("profile"),
        }];
        write(&paths, &eza.replaces, &profiles).unwrap();
        let loads = fs::read(&profiles[0].file).unwrap();
        let script = block(&paths, family);
        let why = write(&paths, &[], &profiles).expect_err("the script is blocked");
        assert!(!profiles[0].file.exists());
        if loaded {
            fs::write(&profiles[0].file, &loads).unwrap();
        }

        let (left, note) = left_note_in(&paths, &eza, &why, false, Some(&profiles));

        let case = format!("loaded: {loaded}: {note}");
        assert_eq!(left, loaded, "{case}");
        assert_eq!(note.contains("An old name may be left"), loaded, "{case}");
        assert_eq!(note.contains("No old name of eza is left"), !loaded, "{case}");
        assert_eq!(note.contains("yourself"), loaded, "{case}");
        assert!(note.contains(&script.display().to_string()), "{case}");
        fs::remove_dir_all(dir).ok();
    }
}

/// bat's name is missing then, and there is no line to remove from any file.
#[test]
fn a_script_that_is_missing_leaves_no_name() {
    for stays in [false, true] {
        let (dir, paths) = paths_in("note-missing");
        receipts::save(&paths, &receipt("bat", "cat", Mode::Redirect)).unwrap();
        let mut rg = receipt("ripgrep", "x", Mode::Redirect);
        rg.replaces.clear();
        let script = native(&paths);
        fs::create_dir_all(script.with_extension(format!("tmp{}", std::process::id()))).unwrap();

        let (left, note) = crate::install::give_back_names(&rg, &paths, stays);

        let note = note.expect("the script could not be written");
        assert!(!script.exists());
        assert!(!left, "{note}");
        assert!(note.contains("No old name of ripgrep is left"), "{note}");
        assert!(note.contains(&script.display().to_string()), "{note}");
        assert!(!note.contains("yourself"), "{note}");
        assert_eq!(note.contains("open Rustyard again"), stays, "{note}");
        fs::remove_dir_all(dir).ok();
    }
}

/// Neither eza's name after its uninstall nor an installed eza's old program
/// reaches a terminal from a script that no profile loads.
#[test]
fn an_outdated_script_counts_only_when_a_profile_loads_it() {
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    let why = Error::new("in use");
    for (stale, profile) in [
        (true, "loads it"),
        (true, "gone"),
        (true, "unreadable"),
        (true, "UTF-16"),
        (true, "another shell's"),
        (false, "loads it"),
        (false, "gone"),
    ] {
        let loaded = !["gone", "another shell's"].contains(&profile);
        let (dir, paths) = paths_in("note-outdated");
        let mut eza = receipt("eza", "ls", Mode::Redirect);
        let mut profiles = [Profile {
            family,
            file: dir.join("profile"),
        }];
        write(&paths, &eza.replaces, &profiles).unwrap();
        let loads = fs::read_to_string(&profiles[0].file).unwrap();
        let removed = if stale {
            eza.clone()
        } else {
            eza.replaces[0].program = "new-eza".into();
            receipts::save(&paths, &eza).unwrap();
            let mut rg = receipt("ripgrep", "x", Mode::Redirect);
            rg.replaces.clear();
            rg
        };
        if profile != "loads it" {
            fs::remove_file(&profiles[0].file).unwrap();
        }
        if profile == "unreadable" {
            fs::create_dir(&profiles[0].file).unwrap();
        }
        if profile == "UTF-16" {
            // As Out-File of Windows PowerShell writes it.
            let wide = format!("\u{feff}{loads}");
            let wide: Vec<u8> = wide.encode_utf16().flat_map(u16::to_le_bytes).collect();
            fs::write(&profiles[0].file, wide).unwrap();
        }
        if profile == "another shell's" {
            fs::write(&profiles[0].file, &loads).unwrap();
            // One without a script here: fish gets one everywhere but on Windows.
            profiles[0].family = if cfg!(windows) {
                Family::Fish
            } else {
                Family::PowerShell
            };
        }

        let (left, note) = left_note_in(&paths, &removed, &why, false, Some(&profiles));

        let case = format!("stale: {stale}, profile {profile}: {note}");
        assert_eq!(left, loaded, "{case}");
        assert_eq!(note.contains("An old name may be left"), loaded, "{case}");
        assert_eq!(note.contains("lines for eza"), stale && loaded, "{case}");
        fs::remove_dir_all(dir).ok();
    }
}

/// The only app's uninstall removes the script, but cannot change the profile
/// that loads it. The end of `self uninstall --apps` takes the line out, or
/// says once that it may be left.
#[test]
fn the_end_of_an_uninstall_of_everything_comes_back_to_a_profile() {
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    for (damaged, freed) in [(false, false), (false, true), (true, false), (true, true)] {
        let (dir, paths) = paths_in("forgotten-profile");
        let eza = receipt("eza", "ls", Mode::Redirect);
        let profiles = [Profile {
            family,
            file: dir.join("profile"),
        }];
        write(&paths, &eza.replaces, &profiles).unwrap();
        if damaged {
            fs::create_dir_all(&paths.receipts).unwrap();
            fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
        }
        let loads = fs::read(&profiles[0].file).unwrap();
        fs::write(&profiles[0].file, [&loads[..], b"# bl\xe5b\xe6r\n"].concat()).unwrap();
        let first = if damaged {
            release_in(&paths, &gone(&paths, &eza), &profiles).map(|_| ())
        } else {
            write(&paths, &[], &profiles)
        };
        let first = first.unwrap_err().to_string();
        assert!(first.contains("is not UTF-8 text"), "{first}");
        if freed {
            fs::write(&profiles[0].file, &loads).unwrap();
        }

        let notes = clear_lines_in(&paths, &[], &[], &profiles);

        let case = format!("damaged: {damaged}, freed: {freed}: {notes:?}");
        assert_eq!(notes.len(), usize::from(!freed), "{case}");
        assert_eq!(profiles[0].file.exists(), !freed, "{case}");
        if !freed {
            assert!(notes[0].contains(&first), "{case}");
            // An app's own note may have said it already.
            assert!(clear_lines_in(&paths, &[], &notes, &profiles).is_empty(), "{case}");
        }
        fs::remove_dir_all(dir).ok();
    }
}

/// A line is left alone while its script is there, or while an installed app
/// has an old name, and a profile without the line is never touched.
#[test]
fn the_end_of_an_uninstall_of_everything_changes_no_other_profile() {
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    for case in ["no line", "a script", "an app with a name"] {
        let (dir, paths) = paths_in("other-profiles");
        let bat = receipt("bat", "cat", Mode::Redirect);
        let profiles = [Profile {
            family,
            file: dir.join("profile"),
        }];
        write(&paths, &bat.replaces, &profiles).unwrap();
        if case == "an app with a name" {
            receipts::save(&paths, &bat).unwrap();
        }
        if case != "a script" {
            fs::remove_file(generated(&paths, family)).unwrap();
        }
        if case == "no line" {
            fs::write(&profiles[0].file, b"# bl\xe5b\xe6r\n").unwrap();
        }
        let before = fs::read(&profiles[0].file).unwrap();

        let notes = clear_lines_in(&paths, &[], &[], &profiles);

        assert!(notes.is_empty(), "{case}: {notes:?}");
        assert_eq!(fs::read(&profiles[0].file).ok(), Some(before), "{case}");
        fs::remove_dir_all(dir).ok();
    }
}

/// Nobody knows whether a profile that cannot be read has the line, so it is
/// only told of when a first try needed to change it.
#[test]
fn the_end_of_an_uninstall_of_everything_tells_of_an_unreadable_profile_only_after_a_try() {
    let (dir, paths) = paths_in("unreadable-profile");
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    let file = dir.join("profile");
    fs::create_dir(&file).unwrap();
    let why = edit_profile(&file, None).unwrap_err().to_string();
    let name = file.display().to_string();
    let profiles = [Profile { family, file }];
    // Another program may have blocked the file in another way by now, and one
    // profile's name can be the start of another's.
    for (first, tried) in [
        (None, false),
        (Some(why.clone()), true),
        (Some(format!("could not write {name}: Access is denied.")), true),
        (
            Some(format!("{name} is not UTF-8 text, so Rustyard left it alone")),
            true,
        ),
        (Some(format!("could not write {name}.ps1: Access is denied.")), false),
    ] {
        let first: Vec<String> = first
            .map(|why| format!("No old name of eza is left, but a file could not be changed: {why}."))
            .into_iter()
            .collect();

        let notes = clear_lines_in(&paths, &first, &[], &profiles);

        assert_eq!(notes.len(), usize::from(tried), "{first:?}: {notes:?}");
        assert!(
            notes.iter().all(|n| n.contains("may be left") && n.contains(&why)),
            "{notes:?}"
        );
    }
    fs::remove_dir_all(dir).ok();
}

/// The app of a damaged receipt may have names, but nothing loads them without
/// the script. Once its receipt reads, the script and the line come back.
#[test]
fn a_cleared_line_comes_back_with_the_names_of_a_repaired_receipt() {
    let (dir, paths) = paths_in("cleared-line");
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    let bat = receipt("bat", "cat", Mode::Redirect);
    let profiles = [Profile {
        family,
        file: dir.join("profile"),
    }];
    write(&paths, &bat.replaces, &profiles).unwrap();
    let before = fs::read(&profiles[0].file).unwrap();
    fs::remove_file(generated(&paths, family)).unwrap();
    fs::create_dir_all(&paths.receipts).unwrap();
    fs::write(paths.receipts.join("bat.toml"), "id = [not toml").unwrap();

    assert!(clear_lines_in(&paths, &[], &[], &profiles).is_empty());

    assert!(!profiles[0].file.exists());
    receipts::save(&paths, &bat).unwrap();
    assert!(behind(&paths), "the next start of Rustyard must see work");
    write(&paths, &takeovers(&paths), &profiles).unwrap();
    assert_eq!(fs::read(&profiles[0].file).ok(), Some(before));
    fs::remove_dir_all(dir).ok();
}

/// Beside a damaged receipt, one app's uninstall says nothing of a profile
/// when there is no script: the app has no name there to give back.
#[test]
fn an_uninstall_without_a_script_says_nothing_of_a_profile() {
    let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
    for case in ["unreadable", "not UTF-8, with the line"] {
        let (dir, paths) = paths_in("no-script");
        let file = dir.join("profile");
        if case == "unreadable" {
            fs::create_dir(&file).unwrap();
        } else {
            fs::write(&file, [MARKER.as_bytes(), b" bl\xe5b\xe6r\n"].concat()).unwrap();
        }
        let eza = receipt("eza", "ls", Mode::Redirect);

        let changed = release_in(&paths, &gone(&paths, &eza), &[Profile { family, file }]);

        assert!(!changed.expect(case));
        fs::remove_dir_all(dir).ok();
    }
}

/// No profile on this computer can load a script of this shell: Windows has no
/// fish, and elsewhere Rustyard leaves PowerShell alone.
#[test]
fn a_note_goes_by_the_profiles_of_this_computer() {
    let (dir, mut paths) = paths_in("note-real-profiles");
    let family = if cfg!(windows) {
        Family::Fish
    } else {
        Family::PowerShell
    };
    let eza = receipt("eza", "ls", Mode::Redirect);
    fs::write(generated(&paths, family), script(family, &eza.replaces)).unwrap();
    for isolated in [true, false] {
        paths.isolated = isolated;

        let (left, note) = left_note(&paths, &eza, &Error::new("in use"), false);

        assert_eq!(left, isolated, "{note}");
    }
    fs::remove_dir_all(dir).ok();
}

/// bat's own receipt is damaged, so its name in the script is not left behind,
/// and no start of Rustyard changes the script before that receipt reads.
#[test]
fn names_of_a_damaged_receipt_are_not_left_behind() {
    let (dir, paths) = paths_in("note-damaged-names");
    synced(&paths, &receipt("bat", "cat", Mode::Redirect));
    fs::write(paths.receipts.join("bat.toml"), "id = [not toml").unwrap();
    let mut rg = receipt("ripgrep", "x", Mode::Redirect);
    rg.replaces.clear();

    let (left, note) = left_note(&paths, &rg, &Error::new("in use"), true);

    assert!(!left, "{note}");
    assert!(!note.contains("open Rustyard again"), "{note}");
    fs::remove_dir_all(dir).ok();
}

/// PowerShell may be off the PATH now and its profile still load the script.
#[cfg(windows)]
#[test]
fn a_note_looks_at_the_profile_of_a_powershell_that_is_not_on_path() {
    let docs = PathBuf::from(r"C:\nowhere\Documents");
    let files: Vec<PathBuf> = profiles_to_check(Some(docs.clone()))
        .into_iter()
        .map(|p| p.file)
        .collect();
    for dir in ["WindowsPowerShell", "PowerShell"] {
        let file = docs.join(dir).join("profile.ps1");
        assert!(files.contains(&file), "{files:?}");
    }
}

/// The script cannot even be read. Once it can, the next start repairs it.
#[test]
fn a_locked_script_is_repaired_at_the_next_start() {
    let (dir, paths) = paths_in("note-locked");
    let eza = receipt("eza", "ls", Mode::Redirect);
    synced(&paths, &eza);
    receipts::delete(&paths, "eza").unwrap();
    let script = native(&paths);
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).share_mode(0).open(&script).unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Two scripts here: only the locked one may say it.
        fs::remove_file(generated(&paths, Family::Fish)).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&script).is_ok() {
            fs::remove_dir_all(dir).ok();
            return; // root reads it anyway
        }
    }

    let (left, note) = left_note(&paths, &eza, &Error::new("in use"), true);
    // No start changes the script while a receipt is damaged.
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let (_, damaged) = left_note(&paths, &eza, &Error::new("in use"), true);

    #[cfg(windows)]
    drop(held);
    assert!(left, "{note}");
    assert!(note.contains("open Rustyard again"), "{note}");
    assert!(!damaged.contains("open Rustyard again"), "{damaged}");
    fs::remove_dir_all(dir).ok();
}

/// Beside a damaged receipt, "that file" must not read as the receipt.
#[test]
fn that_file_in_a_note_is_the_one_that_could_not_be_changed() {
    let (dir, paths) = paths_in("note-that-file");
    fs::create_dir_all(&paths.receipts).unwrap();
    fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
    let eza = receipt("eza", "ls", Mode::Redirect);
    let why = Error::new("could not write profile.ps1: in use");

    let (left, note) = left_note(&paths, &eza, &why, false);

    assert!(!left, "{note}");
    let after = note.split("profile.ps1: in use.").nth(1).expect(&note);
    assert!(after.starts_with(" When nothing blocks that file, "), "{note}");
    assert!(after.contains("other.toml"), "{note}");
    fs::remove_dir_all(dir).ok();
}

/// `self uninstall --apps` has no next start to promise.
#[test]
fn only_a_rustyard_that_stays_is_to_be_opened_again() {
    let (dir, paths) = paths_in("note-stays");
    let eza = receipt("eza", "ls", Mode::Redirect);
    synced(&paths, &eza);
    receipts::delete(&paths, "eza").unwrap();
    let why = Error::new("in use");
    // One script on Windows, two elsewhere.
    let scripts: Vec<String> = FAMILIES
        .iter()
        .map(|f| generated(&paths, *f))
        .filter(|f| f.exists())
        .map(|f| f.display().to_string())
        .collect();
    let by_hand = format!(
        "remove Rustyard's lines for eza from {} yourself",
        scripts.join(" and ")
    );

    for stays in [true, false] {
        let (left, note) = left_note(&paths, &eza, &why, stays);
        assert!(left, "{note}");
        assert_eq!(note.contains("open Rustyard again"), stays, "{note}");
        assert!(note.contains(&by_hand), "{note}");
    }
    fs::remove_dir_all(dir).ok();
}

/// `apply` puts the receipts back and writes again, which must leave a
/// profile that Rustyard was not in as it was, line endings and all.
#[test]
fn a_profile_gets_no_line_for_a_script_that_failed() {
    for family in FAMILIES {
        for own in ["", "# mine", "# mine\n", "# mine\r\n# more"] {
            let (dir, paths) = paths_in("no-line");
            block(&paths, family);
            let file = dir.join("profile");
            fs::write(&file, own).unwrap();
            let profiles = [Profile {
                family,
                file: file.clone(),
            }];
            for names in [&[takeover("ls", Mode::Redirect)][..], &[]] {
                write(&paths, names, &profiles).expect_err("the script is blocked");
                let now = fs::read_to_string(&file).unwrap();
                assert_eq!(now, own, "{family:?}, {} names", names.len());
            }
            fs::remove_dir_all(dir).ok();
        }
    }
}

/// The temp file is nothing the user knows or can free.
#[test]
fn a_script_whose_temp_file_fails_is_still_the_one_named() {
    let (dir, paths) = paths_in("names-script");
    let r = receipt("eza", "ls", Mode::Redirect);
    synced(&paths, &r);
    let script = native(&paths);
    let tmp = script.with_extension(format!("tmp{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();

    let err = sync(&paths).unwrap_err().to_string();

    assert!(err.contains(&script.display().to_string()), "{err}");
    fs::remove_dir_all(dir).ok();
}

/// Unlike after an uninstall, nothing is gone yet when these fail.
#[test]
fn apply_and_restore_still_fail_when_the_script_cannot_be_changed() {
    let (dir, paths) = paths_in("failure-stays");
    let mut r = receipt("eza", "ls", Mode::Redirect);
    r.executables = vec![paths.bin.join("eza")];
    synced(&paths, &r);
    let file = block(&paths, if cfg!(windows) { Family::PowerShell } else { Family::Sh });
    let file = file.display().to_string();
    let manifest = "name = \"eza\"\nrepository = \"https://github.com/a/eza\"\nbinaries = [\"eza\"]";
    let app = App {
        manifest: crate::manifest::Manifest::parse(manifest, "eza").unwrap(),
        meta: Default::default(),
    };

    let err = apply(&paths, &app, &["dir".to_string()], Mode::Redirect).unwrap_err();
    assert!(err.to_string().contains(&file), "{err}");
    let kept = receipts::load(&paths, "eza").unwrap().replaces;
    assert_eq!(kept.len(), 1, "the old choice is put back: {kept:?}");
    assert_eq!(kept[0].command, "ls");

    let err = restore(&paths, "eza").unwrap_err();
    assert!(err.to_string().contains(&file), "{err}");
    fs::remove_dir_all(dir).ok();
}

/// Programs whose paths each shell must quote; in the last, the name itself.
fn awkward_programs() -> Vec<String> {
    [
        "it's here/eza",
        "a $HOME `b/eza",
        "l’app ‘x’/eza",
        r"back\slash/eza",
        "apps/it's $e`z’a b",
    ]
    .map(|p| {
        if cfg!(windows) {
            format!(r"C:\{}.exe", p.replace('/', r"\"))
        } else {
            format!("/{p}")
        }
    })
    .into()
}

/// A program beside `program`, named `prefix` and then the same.
fn beside(program: &str, prefix: &str) -> String {
    let path = Path::new(program);
    let name = path.file_name().unwrap().to_string_lossy();
    path.with_file_name(format!("{prefix}{name}"))
        .to_string_lossy()
        .into_owned()
}

fn opens(command: &str, mode: Mode, program: &str) -> Takeover {
    Takeover {
        command: command.into(),
        mode,
        program: program.into(),
    }
}

/// An app with these programs that took over `replaces`, as far as it knows.
fn app(id: &str, programs: &[&str], replaces: &[Takeover]) -> Receipt {
    Receipt {
        executables: programs.iter().map(PathBuf::from).collect(),
        replaces: replaces.to_vec(),
        ..receipt(id, "ls", Mode::Redirect)
    }
}

#[test]
fn sync_beside_an_unreadable_receipt_moves_only_names_already_there() {
    use Mode::{Redirect, Retire};
    const BY_HAND: &str = "# kept by hand\r\n";
    for old in awkward_programs() {
        let (dir, paths) = paths_in("sync-moves");
        let new = beside(&old, "new-");
        // `cat` and `less` open the old program too, but no readable receipt
        // has them; `ll` is in the receipt and not in the script.
        let script_with = |family, program: &str| {
            let all = [
                opens("cat", Redirect, &old),
                opens("ls", Redirect, program),
                opens("less", Retire, &old),
                opens("dir", Retire, program),
            ];
            script(family, &all) + BY_HAND
        };
        let names = [
            opens("ls", Redirect, &new),
            opens("dir", Retire, &new),
            opens("ll", Redirect, &new),
        ];
        receipts::save(&paths, &app("eza", &[&new], &names)).unwrap();
        fs::write(paths.receipts.join("bat.toml"), "id = [not toml").unwrap();
        for family in FAMILIES {
            fs::write(generated(&paths, family), script_with(family, &old)).unwrap();
        }

        for time in ["first", "second"] {
            let note = sync(&paths).unwrap().expect("sync must say receipts could not be read");
            assert!(
                note.contains("could not be read") && note.contains("bat.toml"),
                "{note}"
            );
            for family in FAMILIES {
                let after = fs::read_to_string(generated(&paths, family)).unwrap();
                assert_eq!(after, script_with(family, &new), "{old}: {family:?}, {time} sync");
            }
        }
        fs::remove_dir_all(dir).ok();
    }
}

#[test]
fn uninstall_removes_the_names_that_open_its_programs() {
    for program in awkward_programs() {
        let second = beside(&program, "second-");
        let path = Path::new(&program);
        let elsewhere = path.parent().unwrap().join("elsewhere").join(path.file_name().unwrap());
        for spelled_like_it in [Mode::Redirect, Mode::Retire] {
            let own = [
                opens("ls", Mode::Redirect, &program),
                opens("dir", Mode::Retire, &program),
                opens("ll", Mode::Redirect, &second),
                opens("tree", Mode::Retire, &second),
            ];
            let others = [
                opens("eza", spelled_like_it, &beside(&program, "bat-")),
                opens("cat", Mode::Redirect, &format!("{program}-old")),
                opens("more", Mode::Redirect, &elsewhere.to_string_lossy()),
                opens("less", Mode::Retire, &beside(&program, "my-")),
            ];
            let all: Vec<Takeover> = others.iter().zip(&own).flat_map(|(o, t)| [o, t]).cloned().collect();
            let gone = ["ls", "dir", "ll", "tree"];
            // It knows none of its names, or one whose program has moved since.
            let moved = opens("ls", Mode::Redirect, &beside(&program, "new-"));
            for known in [&[][..], &[moved]] {
                let r = app("eza", &[&program, &second], known);
                assert_uninstall_of(&r, &all, &gone);
                assert_uninstall_of(&r, &own, &gone);
                // Nothing of it is there, so nothing is said or changed.
                assert_uninstall_of(&r, &others, &[]);
            }
        }
    }
}

/// A retired name's line has only the file stem of its program, so it reads the
/// same for two programs called `eza`. The readable receipt tells whose it is.
#[test]
fn uninstall_keeps_a_retired_name_of_another_app_whose_program_is_called_the_same() {
    let [own, others] = ["one", "two"].map(|d| {
        if cfg!(windows) {
            format!(r"C:\apps\{d}\eza.exe")
        } else {
            format!("/apps/{d}/eza")
        }
    });
    let ls = opens("ls", Mode::Retire, &own);
    let cat = opens("cat", Mode::Retire, &others);
    for all in [[ls.clone(), cat.clone()], [cat.clone(), ls]] {
        let (dir, paths) = paths_in("uninstall-same-stem");
        let r = app("eza", &[&own], &[]);
        receipts::save(&paths, &r).unwrap();
        receipts::save(&paths, &app("fork", &[&others], std::slice::from_ref(&cat))).unwrap();
        fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();
        for family in FAMILIES {
            fs::write(generated(&paths, family), script(family, &all)).unwrap();
        }

        crate::install::uninstall(&r, &paths, false).unwrap();

        for family in FAMILIES {
            let left = fs::read_to_string(generated(&paths, family)).unwrap_or_default();
            let has = |command: &str| left.lines().any(|l| is_for(family, l, command));
            assert!(has("cat"), "{family:?}: the other app's name is gone: {left}");
            assert!(!has("ls"), "{family:?}: the removed app's name is left: {left}");
        }
        fs::remove_dir_all(dir).ok();
    }
}

/// An app installed again over its own damaged receipt has no names in the
/// new one. Then another receipt goes bad, so `sync` cannot clean up.
#[test]
fn uninstall_of_an_app_reinstalled_over_its_damaged_receipt_leaves_no_old_name() {
    let [eza, bat] = ["eza-", "bat-"].map(|prefix| beside(&awkward_programs()[0], prefix));
    for mode in [Mode::Redirect, Mode::Retire] {
        for sync_between in [false, true] {
            let case = format!("{mode:?}, sync between: {sync_between}");
            let (dir, paths) = paths_in("uninstall-reinstalled");
            let cat = opens("cat", mode, &bat);
            receipts::save(&paths, &app("bat", &[&bat], std::slice::from_ref(&cat))).unwrap();
            synced(&paths, &app("eza", &[&eza], &[opens("ls", mode, &eza)]));
            fs::write(paths.receipts.join("eza.toml"), "id = [not toml").unwrap();
            if sync_between {
                sync(&paths).unwrap();
            }
            let again = app("eza", &[&eza], &[]);
            receipts::save(&paths, &again).unwrap();
            fs::write(paths.receipts.join("bat.toml"), "id = [not toml").unwrap();

            let message = crate::install::uninstall(&again, &paths, false).unwrap().message;

            let family = if cfg!(windows) { Family::PowerShell } else { Family::Sh };
            let left = fs::read_to_string(native(&paths)).unwrap();
            assert_eq!(left, script(family, &[cat]), "{case}");
            let message = message.unwrap_or_default();
            assert!(message.contains("could not be read"), "{case}: message: {message:?}");
            fs::remove_dir_all(dir).ok();
        }
    }
}

#[test]
fn the_error_names_every_profile_that_was_left_as_it_was() {
    const OWN: &str = "# mine\n";
    // Two profiles a family, as with bash and zsh; those in `bad` are not UTF-8.
    for bad in [[0, 1], [1, 2], [0, 5], [4, 5]] {
        let (dir, paths) = paths_in("release-two-bad");
        let profiles: Vec<Profile> = (0..6)
            .map(|i| Profile {
                family: FAMILIES[i / 2],
                file: dir.join(format!("profile-{i}")),
            })
            .collect();
        for p in &profiles {
            fs::write(&p.file, OWN).unwrap();
        }
        let ls = takeover("ls", Mode::Redirect);
        write(&paths, std::slice::from_ref(&ls), &profiles).unwrap();
        for i in bad {
            let mut latin1 = fs::read(&profiles[i].file).unwrap();
            latin1.extend_from_slice(b"# bl\xe5b\xe6r\n");
            fs::write(&profiles[i].file, latin1).unwrap();
        }

        let err = release_in(&paths, &[ls], &profiles).expect_err("two profiles were left as they were");

        let err = err.to_string();
        for (i, p) in profiles.iter().enumerate() {
            let named = err.contains(&p.file.display().to_string());
            assert_eq!(named, bad.contains(&i), "{bad:?} are bad, profile {i}: {err}");
            if !bad.contains(&i) {
                let text = fs::read_to_string(&p.file).unwrap();
                assert_eq!(text, OWN, "{bad:?} are bad, profile {i}");
            }
        }
        fs::remove_dir_all(dir).ok();
    }
}

const RETIRED: [&str; 3] = ["g++", "python3.11", "x-y"];

#[test]
fn a_retired_names_helper_is_called_by_the_name() {
    let text = script(Family::PowerShell, &RETIRED.map(|c| takeover(c, Mode::Retire)));
    for c in RETIRED {
        for start in [
            format!("function global:__rustyard_retired_{c} {{ Write-Host '{c} has been replaced."),
            format!("Set-Alias -Name '{c}' -Value '__rustyard_retired_{c}' "),
        ] {
            let lines = text.lines().filter(|l| l.starts_with(&start)).count();
            assert_eq!(lines, 1, "lines that start with {start}: {text}");
        }
    }
}

#[cfg(windows)]
#[test]
fn powershell_runs_the_helpers_of_retired_names() {
    let dir = crate::archive::tests::temp_dir("replace-helpers");
    let file = dir.join("replace.ps1");
    let retired = RETIRED.map(|c| takeover(c, Mode::Retire));
    fs::write(&file, script(Family::PowerShell, &retired)).unwrap();
    let mut load = format!(". {}", ps_quote(&file.to_string_lossy()));
    for c in RETIRED {
        load.push_str(&format!("; {c} some args; (Get-Alias '{c}').Definition"));
    }
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-NoExit", "-Command", &load])
        .stdin(std::process::Stdio::null())
        .env_remove("PSModulePath")
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    for c in RETIRED {
        for line in [
            format!("{c} has been replaced. Use eza instead."),
            format!("__rustyard_retired_{c}"),
        ] {
            assert!(said.lines().any(|l| l.trim_end() == line), "no line {line:?}: {said}");
        }
    }
    fs::remove_dir_all(dir).ok();
}

/// One retired name as Rustyard wrote it when the helpers were numbered.
fn numbered(i: usize, new: &str) -> String {
    format!(
        "function global:__rustyard_retired_{i} {{ Write-Host 'old-{i} has been replaced. Use {new} instead.' }}\n\
         Set-Alias -Name 'old-{i}' -Value '__rustyard_retired_{i}' -Option AllScope -Scope Global -Force\n"
    )
}

/// Twelve retired names: `old-1` and `old-3` for eza, the rest for bat.
#[test]
fn a_script_with_numbered_helpers_is_still_understood() {
    const HEADER: &str = "\u{feff}# Generated by Rustyard\n";
    let program = if cfg!(windows) { r"C:\apps\eza.exe" } else { "/apps/eza" };
    let moved = beside(program, "new-");
    let names = |program: &str| ["old-1", "old-3"].map(|c| opens(c, Mode::Retire, program));
    let is_own = |i: &usize| [1, 3].contains(i);
    let others = || (0..12).filter(|i| !is_own(i)).map(|i| numbered(i, "bat"));
    let home = |r: &Receipt| {
        let (dir, paths) = paths_in("numbered");
        receipts::save(&paths, r).unwrap();
        fs::write(paths.receipts.join("bat.toml"), "id = [not toml").unwrap();
        let all: String = (0..12)
            .map(|i| numbered(i, if is_own(&i) { "eza" } else { "bat" }))
            .collect();
        let file = generated(&paths, Family::PowerShell);
        fs::write(&file, HEADER.to_string() + &all).unwrap();
        (dir, paths, file)
    };

    // Uninstall, by the names in the receipt and by the program alone.
    for known in [&names(program)[..], &[]] {
        let r = app("eza", &[program], known);
        let (dir, paths, file) = home(&r);
        crate::install::uninstall(&r, &paths, false).unwrap();
        let expected = HEADER.to_string() + &others().collect::<String>();
        assert_eq!(fs::read_to_string(file).unwrap(), expected, "known: {known:?}");
        fs::remove_dir_all(dir).ok();
    }

    // Sync may call the helpers of the names it moves either way.
    let (dir, paths, file) = home(&app("eza", &[&moved], &names(&moved)));
    assert!(sync(&paths).unwrap().is_some(), "sync must say what it could not read");
    let after = fs::read_to_string(file).unwrap();
    for pair in others() {
        assert!(after.contains(&pair), "not eza's, yet gone: {pair}from: {after}");
    }
    let rest_of = |start: String| -> Vec<&str> { after.lines().filter_map(|l| l.strip_prefix(&start)).collect() };
    for c in ["old-1", "old-3"] {
        let targets = rest_of(format!("Set-Alias -Name '{c}' -Value '"));
        assert_eq!(targets.len(), 1, "{c}: {after}");
        let helper = targets[0].split_once('\'').unwrap().0;
        let says = format!("Write-Host '{c} has been replaced. Use new-eza instead.' }}");
        assert_eq!(rest_of(format!("function global:{helper} {{ ")), [says], "{c}: {after}");
    }
    assert_eq!(after.lines().count(), 1 + 12 * 2, "a line was left or lost: {after}");
    fs::remove_dir_all(dir).ok();
}
