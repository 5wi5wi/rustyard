//! A profile is never left empty or half written: the new text goes to a
//! temp file that replaces the real one, or, when no temp file can be made,
//! a backup is kept before writing in place.

use super::*;
use std::io::Write;

/// Every name in `dir`, sorted.
fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn temp_name(file: &Path) -> String {
    format!(
        "{}.rustyard-tmp{}",
        file.file_name().unwrap().to_string_lossy(),
        std::process::id()
    )
}

fn bak_of(file: &Path) -> PathBuf {
    let mut s = file.as_os_str().to_owned();
    s.push(".rustyard-bak");
    PathBuf::from(s)
}

#[test]
fn new_text_replaces_the_profile_and_leaves_nothing_else() {
    let dir = crate::archive::tests::temp_dir("profile-write");
    let file = dir.join("rc");
    fs::write(&file, "export A=1\nlonger old text that is cut\n").unwrap();

    write_profile(&file, b"export B=2\n").unwrap();

    assert_eq!(fs::read(&file).unwrap(), b"export B=2\n");
    assert_eq!(names_in(&dir), ["rc"]);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_failed_write_keeps_the_original_and_no_temp() {
    let dir = crate::archive::tests::temp_dir("profile-fail");
    let file = dir.join("rc");
    let original = b"export A=1\nalias ls='ls --color'\n";
    fs::write(&file, original).unwrap();

    let r = write_profile_with(&file, |f| {
        f.write_all(b"export B=")?;
        Err(std::io::Error::other("disk full"))
    });

    assert!(r.is_err());
    assert_eq!(fs::read(&file).unwrap(), original);
    assert_eq!(names_in(&dir), ["rc"]);
    fs::remove_dir_all(dir).ok();
}

#[test]
fn no_temp_file_means_a_backup_first_and_it_is_kept() {
    let dir = crate::archive::tests::temp_dir("profile-bak");
    let file = dir.join("rc");
    fs::write(&file, "original\n").unwrap();
    // A directory where the temp file would go.
    fs::create_dir(dir.join(temp_name(&file))).unwrap();

    write_profile(&file, b"first\n").unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"first\n");
    assert_eq!(fs::read(bak_of(&file)).unwrap(), b"original\n");

    // The backup holds the user's own text; a later write never replaces it.
    write_profile(&file, b"second\n").unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"second\n");
    assert_eq!(fs::read(bak_of(&file)).unwrap(), b"original\n");
    fs::remove_dir_all(dir).ok();
}

#[cfg(unix)]
#[test]
fn a_symlinked_profile_stays_a_link_and_its_target_gets_the_line() {
    let dir = crate::archive::tests::temp_dir("profile-link");
    let home = dir.join("home");
    let dotfiles = dir.join("dotfiles");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&dotfiles).unwrap();
    let target = dotfiles.join("zshrc");
    let original = "export A=1\n";
    fs::write(&target, original).unwrap();
    let link = home.join(".zshrc");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let line = load_line(Family::Sh, &dir.join("x.sh"));
    edit_profile(&link, Some(&line)).unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), format!("{original}{line}\n"));
    assert_eq!(names_in(&home), [".zshrc"]);
    assert_eq!(names_in(&dotfiles), ["zshrc"]);
    fs::remove_dir_all(dir).ok();
}

#[cfg(unix)]
#[test]
fn the_profile_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::archive::tests::temp_dir("profile-mode");
    let dotfiles = dir.join("dotfiles");
    fs::create_dir_all(&dotfiles).unwrap();
    let target = dotfiles.join("bashrc");
    fs::write(&target, "export A=1\n").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    let link = dir.join(".bashrc");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    edit_profile(&link, Some(&load_line(Family::Sh, &dir.join("x.sh")))).unwrap();

    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "{mode:o}");
    fs::remove_dir_all(dir).ok();
}

#[cfg(windows)]
#[test]
fn a_hidden_profile_can_be_edited_and_stays_hidden() {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    let dir = crate::archive::tests::temp_dir("profile-hidden");
    let file = dir.join("profile.ps1");
    let original = "Set-PSReadLineOption -EditMode Emacs\r\n";
    fs::write(&file, original).unwrap();
    let ok = std::process::Command::new("attrib")
        .arg("+h")
        .arg(&file)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    assert_ne!(fs::metadata(&file).unwrap().file_attributes() & HIDDEN, 0);

    let line = load_line(Family::PowerShell, &dir.join("x.ps1"));
    edit_profile(&file, Some(&line)).unwrap();

    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with(original), "{text}");
    assert_eq!(text.matches(MARKER).count(), 1, "{text}");
    assert_ne!(fs::metadata(&file).unwrap().file_attributes() & HIDDEN, 0);
    assert_eq!(names_in(&dir), ["profile.ps1"]);
    fs::remove_dir_all(dir).ok();
}

/// Runs `icacls` on `dir` with `args`; true when it succeeded.
#[cfg(windows)]
fn icacls(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("icacls")
        .arg(dir)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Root ignores file modes, so tests that rely on them cannot run as root.
#[cfg(unix)]
fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(windows)]
#[test]
fn a_folder_that_refuses_new_files_still_gets_the_profile_written_in_place() {
    let dir = crate::archive::tests::temp_dir("profile-nocreate");
    let file = dir.join("rc");
    fs::write(&file, "old\n").unwrap();
    // Everyone may not add files to the folder; the profile itself stays writable.
    assert!(icacls(&dir, &["/deny", "*S-1-1-0:(WD)"]));

    let r = write_profile(&file, b"new\n").map_err(|e| e.to_string());
    let bytes = fs::read(&file);

    let restored = icacls(&dir, &["/remove:d", "*S-1-1-0"]);
    fs::remove_dir_all(&dir).ok();

    assert!(restored, "could not remove the deny entry on {}", dir.display());
    assert_eq!(r, Ok(()));
    assert_eq!(bytes.unwrap(), b"new\n");
}

#[cfg(unix)]
#[test]
fn a_read_only_folder_still_gets_the_profile_written_in_place() {
    use std::os::unix::fs::PermissionsExt;
    if is_root() {
        eprintln!("skipped: root ignores file modes");
        return;
    }
    let dir = crate::archive::tests::temp_dir("profile-rodir");
    let file = dir.join("rc");
    fs::write(&file, "old\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();

    let r = write_profile(&file, b"new\n").map_err(|e| e.to_string());
    let bytes = fs::read(&file);

    let restored = fs::set_permissions(&dir, fs::Permissions::from_mode(0o755));
    fs::remove_dir_all(&dir).ok();

    restored.unwrap();
    assert_eq!(r, Ok(()));
    assert_eq!(bytes.unwrap(), b"new\n");
}

#[test]
fn a_profile_that_cannot_be_written_errors_with_its_name_and_stays_unchanged() {
    let dir = crate::archive::tests::temp_dir("profile-rofile");
    let file = dir.join("rc");
    let original = b"export A=1\n";
    fs::write(&file, original).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if is_root() {
            eprintln!("skipped: root ignores file modes");
            fs::remove_dir_all(&dir).ok();
            return;
        }
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
    }
    #[cfg(not(unix))]
    {
        let mut p = fs::metadata(&file).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&file, p).unwrap();
    }

    let r = write_profile(&file, b"export B=2\n").map_err(|e| e.to_string());
    let bytes = fs::read(&file);
    let names = names_in(&dir);

    // Make everything in the folder writable again so it can be removed.
    for e in fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).ok();
        }
        #[cfg(not(unix))]
        if let Ok(m) = fs::metadata(&path) {
            let mut p = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            fs::set_permissions(&path, p).ok();
        }
    }
    fs::remove_dir_all(&dir).ok();

    let err = r.expect_err("writing a read-only profile should fail");
    assert_eq!(bytes.unwrap(), original);
    assert_eq!(names, ["rc"]);
    assert!(err.contains("rc"), "error does not name the profile: {err}");
}

/// True when `names` holds a leftover temp file.
fn has_temp(names: &[String]) -> bool {
    names.iter().any(|n| n.contains(".rustyard-tmp"))
}

#[test]
fn a_hard_linked_profile_keeps_every_name_in_step() {
    let dir = crate::archive::tests::temp_dir("profile-hardlink");
    let dotfiles = dir.join("dotfiles");
    fs::create_dir_all(&dotfiles).unwrap();
    let repo_copy = dotfiles.join("profile.ps1");
    fs::write(&repo_copy, "old\n").unwrap();
    let link = dir.join("profile.ps1");
    fs::hard_link(&repo_copy, &link).unwrap();

    let r = write_profile(&link, b"new\n").map_err(|e| e.to_string());
    let via_link = fs::read_to_string(&link);
    let via_repo = fs::read_to_string(&repo_copy);
    let names = names_in(&dir);
    let dot_names = names_in(&dotfiles);
    fs::remove_dir_all(&dir).ok();

    assert_eq!(r, Ok(()));
    assert_eq!(via_link.unwrap(), "new\n");
    assert_eq!(via_repo.unwrap(), "new\n", "the other name lost the link");
    assert!(!has_temp(&names), "temp file left: {names:?}");
    assert!(!has_temp(&dot_names), "temp file left: {dot_names:?}");
}

#[cfg(windows)]
#[test]
fn a_profile_that_may_not_be_deleted_is_written_in_place() {
    let dir = crate::archive::tests::temp_dir("profile-nodelete");
    let file = dir.join("profile.ps1");
    fs::write(&file, "old\n").unwrap();
    // Everyone may write the profile but neither delete it nor delete it from the folder.
    let denied_file = icacls(&file, &["/deny", "*S-1-1-0:(DE)"]);
    let denied_dir = icacls(&dir, &["/deny", "*S-1-1-0:(DC)"]);

    let r = write_profile(&file, b"new\n").map_err(|e| e.to_string());
    let bytes = fs::read(&file);
    let names = names_in(&dir);

    let restored_file = icacls(&file, &["/remove:d", "*S-1-1-0"]);
    let restored_dir = icacls(&dir, &["/remove:d", "*S-1-1-0"]);
    fs::remove_dir_all(&dir).ok();

    assert!(denied_file && denied_dir, "could not set the deny entries");
    assert!(
        restored_file && restored_dir,
        "could not remove the deny entries on {}",
        dir.display()
    );
    assert_eq!(r, Ok(()), "dir {names:?}");
    assert_eq!(bytes.unwrap(), b"new\n");
    assert!(!has_temp(&names), "temp file left: {names:?}");
}
