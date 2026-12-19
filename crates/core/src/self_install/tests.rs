use super::*;
use crate::archive::tests::temp_dir;
use crate::paths::Paths;
#[cfg(windows)]
use crate::start_menu;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The registry and the user PATH, in memory.
#[derive(Debug, Default, Clone, PartialEq)]
struct Fake {
    entry: Option<Vec<(&'static str, Value)>>,
    path: String,
    path_writes: usize,
    /// `%NAME%` variables `expand` knows; none by default.
    vars: Vec<(String, String)>,
}

impl Fake {
    fn with_path(path: &str) -> Fake {
        Fake {
            path: path.to_owned(),
            ..Fake::default()
        }
    }
}

impl System for Fake {
    fn set_uninstall_entry(&mut self, values: &[(&'static str, Value)]) -> crate::Result<()> {
        self.entry = Some(values.to_vec());
        Ok(())
    }

    fn remove_uninstall_entry(&mut self) -> crate::Result<()> {
        self.entry = None;
        Ok(())
    }

    fn user_path(&self) -> crate::Result<String> {
        Ok(self.path.clone())
    }

    fn set_user_path(&mut self, value: &str) -> crate::Result<()> {
        self.path = value.to_owned();
        self.path_writes += 1;
        Ok(())
    }

    fn expand(&self, entry: &str) -> String {
        self.expand_vars(entry)
    }
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "rustyard.exe" } else { "rustyard" }
}

/// A fresh home and a downloaded Rustyard that holds `content`.
fn setup(tag: &str, content: &[u8]) -> (PathBuf, Paths, PathBuf) {
    let dir = temp_dir(tag);
    let paths = Paths::under(dir.join("home"));
    let download = dir.join("Downloads").join("rustyard-zip");
    std::fs::create_dir_all(&download).unwrap();
    let from = download.join(exe_name());
    std::fs::write(&from, content).unwrap();
    (dir, paths, from)
}

fn home_text(paths: &Paths) -> String {
    paths.own_home.to_string_lossy().into_owned()
}

fn as_map(values: &[(&'static str, Value)]) -> BTreeMap<&'static str, Value> {
    values.iter().cloned().collect()
}

fn text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn entries(path: &str) -> Vec<&str> {
    path.split(';').filter(|e| !e.is_empty()).collect()
}

#[test]
fn own_home_is_programs_rustyard_under_the_root() {
    let paths = Paths::under(PathBuf::from("/r"));
    assert_eq!(paths.own_home, PathBuf::from("/r").join("Programs").join("Rustyard"));
}

#[test]
fn detected_own_home_ends_in_programs_rustyard() {
    let paths = Paths::detect().unwrap();
    assert!(paths.own_home.ends_with(Path::new("Programs").join("Rustyard")));
}

#[test]
fn installed_exe_is_in_own_home() {
    let paths = Paths::under(PathBuf::from("/r"));
    assert_eq!(installed_exe(&paths), paths.own_home.join(exe_name()));
}

#[test]
fn the_installed_copy_is_known() {
    let paths = Paths::under(PathBuf::from("/r"));
    assert!(is_installed_copy(&paths, &installed_exe(&paths)));
}

#[test]
fn other_copies_are_not_the_installed_one() {
    let paths = Paths::under(PathBuf::from("/r"));
    for exe in [
        PathBuf::from("/r").join("Downloads").join(exe_name()),
        PathBuf::from("/r").join("Temp").join("rustyard.zip").join(exe_name()),
        PathBuf::from("/r")
            .join("Programs")
            .join("Rustyard-old")
            .join(exe_name()),
        PathBuf::from("/r").join(exe_name()),
    ] {
        assert!(!is_installed_copy(&paths, &exe), "{}", exe.display());
    }
}

#[cfg(windows)]
#[test]
fn installed_copy_folder_ignores_case_on_windows() {
    let paths = Paths::under(PathBuf::from(r"C:\Users\u\AppData\Local"));
    assert!(is_installed_copy(
        &paths,
        Path::new(r"C:\USERS\u\appdata\LOCAL\programs\RUSTYARD\rustyard.exe")
    ));
}

#[cfg(windows)]
#[test]
fn copies_in_downloads_or_temp_are_not_installed_on_windows() {
    let paths = Paths::under(PathBuf::from(r"C:\Users\u\AppData\Local"));
    for exe in [
        r"C:\Users\u\Downloads\rustyard.exe",
        r"C:\Users\u\AppData\Local\Temp\Temp1_rustyard-x86_64-pc-windows-msvc.zip\rustyard.exe",
        r"C:\Users\u\AppData\Local\Temp\rustyard.exe",
        r"C:\Users\u\AppData\Local\Programs\Rustyard\sub\rustyard.exe",
    ] {
        assert!(!is_installed_copy(&paths, Path::new(exe)), "{exe}");
    }
}

#[test]
fn uninstall_entry_has_exactly_these_values() {
    let paths = Paths::under(PathBuf::from("/r"));
    let exe = installed_exe(&paths).to_string_lossy().into_owned();
    let values = uninstall_entry(&paths, "1.2.3", 4321);
    assert_eq!(values.len(), 11, "no name twice");
    let quoted = format!("\"{exe}\" self uninstall");
    let want: BTreeMap<&'static str, Value> = [
        ("DisplayName", text("Rustyard")),
        ("DisplayVersion", text("1.2.3")),
        ("Publisher", text("Rustyard")),
        ("InstallLocation", text(&home_text(&paths))),
        ("UninstallString", text(&quoted)),
        ("QuietUninstallString", text(&quoted)),
        ("DisplayIcon", text(&exe)),
        ("URLInfoAbout", text("https://rustyard.store")),
        ("NoModify", Value::Number(1)),
        ("NoRepair", Value::Number(1)),
        ("EstimatedSize", Value::Number(4321)),
    ]
    .into_iter()
    .collect();
    assert_eq!(as_map(&values), want);
}

#[test]
fn uninstall_entry_quotes_a_path_with_spaces() {
    let paths = Paths::under(PathBuf::from("/Users/Ola Nordmann/AppData/Local"));
    let exe = installed_exe(&paths).to_string_lossy().into_owned();
    let values = as_map(&uninstall_entry(&paths, "0.1.0", 1));
    assert_eq!(values["UninstallString"], text(&format!("\"{exe}\" self uninstall")));
}

const DIR: &str = r"C:\Users\u\AppData\Local\Programs\Rustyard";

#[test]
fn with_dir_appends() {
    assert_eq!(
        with_dir(r"C:\Windows", DIR).unwrap(),
        Some(format!(r"C:\Windows;{DIR}"))
    );
}

#[test]
fn with_dir_on_an_empty_path() {
    assert_eq!(with_dir("", DIR).unwrap(), Some(DIR.to_owned()));
}

#[test]
fn with_dir_after_a_trailing_separator() {
    assert_eq!(
        with_dir(r"C:\Windows;", DIR).unwrap(),
        Some(format!(r"C:\Windows;{DIR};"))
    );
}

#[test]
fn with_dir_when_already_there_ignoring_case_and_slash() {
    for path in [
        DIR.to_owned(),
        format!(r"C:\Windows;{DIR}"),
        format!(r"C:\Windows;{}", DIR.to_uppercase()),
        format!(r"{DIR}\;C:\Windows"),
        format!(r"C:\Windows;{}\", DIR.to_lowercase()),
    ] {
        assert_eq!(with_dir(&path, DIR).unwrap(), None, "{path}");
    }
}

#[test]
fn with_dir_refuses_a_semicolon() {
    assert!(with_dir(r"C:\Windows", r"C:\a;b").is_err());
}

#[test]
fn without_dir_removes_it_and_keeps_the_rest() {
    let path = format!(r"C:\Windows;{DIR};%USERPROFILE%\bin");
    assert_eq!(
        without_dir(&path, DIR),
        Some(r"C:\Windows;%USERPROFILE%\bin".to_owned())
    );
}

#[test]
fn without_dir_ignores_case_and_trailing_slash() {
    let path = format!(r"{}\;C:\Windows;{}", DIR.to_uppercase(), DIR.to_lowercase());
    assert_eq!(without_dir(&path, DIR), Some(r"C:\Windows".to_owned()));
}

#[test]
fn without_dir_keeps_unexpanded_variables() {
    let path = format!(r"%USERPROFILE%\.cargo\bin;{DIR};%LOCALAPPDATA%\x");
    assert_eq!(
        without_dir(&path, DIR),
        Some(r"%USERPROFILE%\.cargo\bin;%LOCALAPPDATA%\x".to_owned())
    );
}

#[test]
fn without_dir_on_an_empty_path() {
    assert_eq!(without_dir("", DIR), None);
}

#[test]
fn without_dir_when_it_is_the_only_entry() {
    assert_eq!(without_dir(DIR, DIR), Some(String::new()));
}

#[test]
fn without_dir_when_it_is_not_there() {
    assert_eq!(without_dir(r"C:\Windows;C:\Tools", DIR), None);
    assert_eq!(without_dir(r"C:\Windows;;C:\Tools", DIR), None);
}

#[test]
fn without_dir_takes_only_its_own_separator() {
    assert_eq!(
        without_dir(&format!(r"C:\a;;{DIR};;C:\b"), DIR),
        Some(r"C:\a;;;C:\b".to_owned())
    );
    assert_eq!(without_dir(&format!(r"{DIR};C:\a"), DIR), Some(r"C:\a".to_owned()));
    assert_eq!(without_dir(&format!(r"C:\a;{DIR}"), DIR), Some(r"C:\a".to_owned()));
    assert_eq!(
        without_dir(&format!(r"C:\a;{DIR};C:\b"), DIR),
        Some(r"C:\a;C:\b".to_owned())
    );
    assert_eq!(
        without_dir(&format!(r"C:\a;;C:\b;{DIR};"), DIR),
        Some(r"C:\a;;C:\b;".to_owned())
    );
    assert_eq!(without_dir(DIR, DIR), Some(String::new()));
}

#[test]
fn install_copies_rustyard_into_its_home() {
    let (dir, paths, from) = setup("self-install-copy", b"new rustyard");
    let mut sys = Fake::with_path(r"C:\Windows");
    let installed = install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(installed.exe, installed_exe(&paths));
    assert_eq!(std::fs::read(installed_exe(&paths)).unwrap(), b"new rustyard");
    assert!(from.exists(), "the download stays where it was");
    assert!(!installed.steps.is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn install_sets_the_uninstall_entry() {
    let (dir, paths, from) = setup("self-install-entry", b"x");
    let mut sys = Fake::default();
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let mut got = as_map(&sys.entry.expect("an uninstall entry"));
    assert!(matches!(got.remove("EstimatedSize"), Some(Value::Number(_))));
    let mut want = as_map(&uninstall_entry(&paths, "1.2.3", 0));
    want.remove("EstimatedSize");
    assert_eq!(got, want);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn install_adds_its_home_to_the_user_path() {
    let (dir, paths, from) = setup("self-install-path", b"x");
    let mut sys = Fake::with_path(r"C:\Windows;%USERPROFILE%\bin");
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path, format!(r"C:\Windows;%USERPROFILE%\bin;{}", home_text(&paths)));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn install_leaves_the_path_alone_when_home_is_on_it() {
    let (dir, paths, from) = setup("self-install-on-path", b"x");
    let path = format!(r"C:\Windows;{}", home_text(&paths).to_uppercase());
    let mut sys = Fake::with_path(&path);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path, path);
    assert_eq!(sys.path_writes, 0);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn installing_twice_changes_nothing_more() {
    let (dir, paths, from) = setup("self-install-twice", b"x");
    let mut sys = Fake::with_path(r"C:\Windows");
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let after_one = sys.clone();
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.entry, after_one.entry);
    assert_eq!(sys.path, after_one.path);
    assert_eq!(sys.path_writes, 1);
    let home = home_text(&paths);
    assert_eq!(entries(&sys.path).iter().filter(|e| **e == home).count(), 1);
    assert_eq!(std::fs::read(installed_exe(&paths)).unwrap(), b"x");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn install_replaces_an_older_copy() {
    let (dir, paths, from) = setup("self-install-older", b"new");
    std::fs::create_dir_all(&paths.own_home).unwrap();
    std::fs::write(installed_exe(&paths), b"old").unwrap();
    install_with(&paths, "2.0.0", &from, &mut Fake::default()).unwrap();
    assert_eq!(std::fs::read(installed_exe(&paths)).unwrap(), b"new");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn install_from_the_installed_copy_keeps_it() {
    let (dir, paths, _) = setup("self-install-same", b"unused");
    std::fs::create_dir_all(&paths.own_home).unwrap();
    let exe = installed_exe(&paths);
    std::fs::write(&exe, b"the installed one").unwrap();
    let mut sys = Fake::default();
    let installed = install_with(&paths, "1.2.3", &exe, &mut sys).unwrap();
    assert_eq!(installed.exe, exe);
    assert_eq!(std::fs::read(&exe).unwrap(), b"the installed one");
    assert!(sys.entry.is_some());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn uninstall_removes_the_copy_its_home_entry_and_path() {
    let (dir, paths, from) = setup("self-uninstall", b"x");
    let mut sys = Fake::with_path(r"C:\Windows");
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let steps = uninstall_with(&paths, &mut sys).unwrap();
    assert!(!steps.is_empty());
    assert!(!installed_exe(&paths).exists());
    assert!(!paths.own_home.exists());
    assert_eq!(sys.entry, None);
    assert_eq!(sys.path, r"C:\Windows");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn uninstall_keeps_other_path_entries_in_order() {
    let (dir, paths, from) = setup("self-uninstall-path", b"x");
    let before = r"%USERPROFILE%\.cargo\bin;C:\Tools;%LOCALAPPDATA%\Microsoft\WindowsApps";
    let mut sys = Fake::with_path(before);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    uninstall_with(&paths, &mut sys).unwrap();
    assert_eq!(sys.path, before);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn uninstall_keeps_the_apps_rustyard_installed() {
    let (dir, paths, from) = setup("self-uninstall-apps", b"x");
    let kept = [
        paths.receipts.join("tool.json"),
        paths.apps.join("tool").join(exe_name()),
        paths.bin.join(exe_name()),
    ];
    for f in &kept {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"app").unwrap();
    }
    let mut sys = Fake::default();
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    uninstall_with(&paths, &mut sys).unwrap();
    for f in &kept {
        assert_eq!(std::fs::read(f).unwrap(), b"app", "{}", f.display());
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn uninstall_when_nothing_is_installed() {
    let dir = temp_dir("self-uninstall-nothing");
    let paths = Paths::under(dir.join("home"));
    let mut sys = Fake::with_path(r"C:\Windows");
    uninstall_with(&paths, &mut sys).unwrap();
    assert_eq!(sys.path, r"C:\Windows");
    assert_eq!(sys.entry, None);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn self_update_updates_the_installed_copy_in_place() {
    for root in [
        PathBuf::from(r"C:\Users\u\AppData\Local"),
        PathBuf::from("/home/u/.local/share"),
        std::env::temp_dir(),
    ] {
        let exe = installed_exe(&Paths::under(root));
        assert!(
            crate::self_update::managed_elsewhere(&exe).is_none(),
            "{}",
            exe.display()
        );
    }
}

#[cfg(windows)]
fn same_file(a: &Path, b: &Path) -> bool {
    a.canonicalize().unwrap() == b.canonicalize().unwrap()
}

#[cfg(windows)]
#[test]
fn install_makes_a_start_menu_shortcut_to_the_installed_copy() {
    let (dir, paths, from) = setup("self-install-shortcut", b"x");
    install_with(&paths, "1.2.3", &from, &mut Fake::default()).unwrap();
    let entry = start_menu::own_entry(&paths);
    assert!(entry.exists());
    assert!(same_file(&start_menu::target(&entry).unwrap(), &installed_exe(&paths)));
    uninstall_with(&paths, &mut Fake::default()).unwrap();
    assert!(!entry.exists(), "uninstall removes its own shortcut");
    std::fs::remove_dir_all(dir).ok();
}

#[cfg(windows)]
#[test]
fn uninstall_keeps_a_shortcut_to_another_copy() {
    let (dir, paths, from) = setup("self-uninstall-other-shortcut", b"x");
    let other = dir.join("elsewhere").join("rustyard.exe");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, b"other").unwrap();
    install_with(&paths, "1.2.3", &from, &mut Fake::default()).unwrap();
    let entry = start_menu::own_entry(&paths);
    start_menu::create(&entry, &other, "The Rust app store").unwrap();
    uninstall_with(&paths, &mut Fake::default()).unwrap();
    assert!(entry.exists());
    assert!(same_file(&start_menu::target(&entry).unwrap(), &other));
    std::fs::remove_dir_all(dir).ok();
}

#[cfg(windows)]
#[test]
fn uninstall_removes_a_broken_shortcut() {
    let (dir, paths, _) = setup("self-uninstall-broken-shortcut", b"x");
    let gone = dir.join("gone").join("rustyard.exe");
    let entry = start_menu::own_entry(&paths);
    start_menu::create(&entry, &gone, "The Rust app store").unwrap();
    uninstall_with(&paths, &mut Fake::default()).unwrap();
    assert!(!entry.exists());
    std::fs::remove_dir_all(dir).ok();
}

/// A throwaway `HKCU\Software\RustyardTest-<pid>` key, deleted on drop.
#[cfg(windows)]
struct TestKey(String);

#[cfg(windows)]
impl TestKey {
    fn new() -> TestKey {
        TestKey(format!(r"Software\RustyardTest-{}", std::process::id()))
    }

    fn reg(args: &[&str]) -> Option<String> {
        let out = std::process::Command::new("reg").args(args).output().unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn query(key: &str, value: &str) -> Option<String> {
        TestKey::reg(&["query", &format!(r"HKCU\{key}"), "/v", value])
    }
}

#[cfg(windows)]
impl Drop for TestKey {
    fn drop(&mut self) {
        TestKey::reg(&["delete", &format!(r"HKCU\{}", self.0), "/f"]);
    }
}

#[cfg(windows)]
#[test]
fn registry_writes_and_removes_entries_under_a_test_key() {
    let key = TestKey::new();
    let environment_key = format!(r"{}\Environment", key.0);
    TestKey::reg(&["add", &format!(r"HKCU\{environment_key}"), "/f"]).expect("a test Environment key");
    let mut reg = Registry {
        uninstall_key: format!(r"{}\Uninstall", key.0),
        environment_key: environment_key.clone(),
    };
    let paths = Paths::under(PathBuf::from(r"C:\Users\u\AppData\Local"));

    reg.set_uninstall_entry(&uninstall_entry(&paths, "1.2.3", 2048))
        .unwrap();
    let name = TestKey::query(&reg.uninstall_key, "DisplayName").expect("DisplayName written");
    assert!(name.contains("REG_SZ") && name.contains("Rustyard"), "{name}");
    let size = TestKey::query(&reg.uninstall_key, "EstimatedSize").expect("EstimatedSize written");
    assert!(size.contains("REG_DWORD") && size.contains("0x800"), "{size}");
    reg.remove_uninstall_entry().unwrap();
    assert!(TestKey::reg(&["query", &format!(r"HKCU\{}", reg.uninstall_key)]).is_none());
    reg.remove_uninstall_entry().unwrap();

    assert_eq!(reg.user_path().unwrap(), "");
    let path = r"C:\Tools;%USERPROFILE%\bin";
    reg.set_user_path(path).unwrap();
    assert_eq!(reg.user_path().unwrap(), path);
    let raw = TestKey::query(&environment_key, "Path").expect("Path written");
    assert!(raw.contains("REG_EXPAND_SZ"), "{raw}");
}

#[cfg(windows)]
#[test]
fn the_real_registry_names_the_real_keys() {
    let reg = Registry::real();
    assert_eq!(reg.uninstall_key, UNINSTALL_KEY);
    assert_eq!(reg.environment_key, "Environment");
    assert_eq!(
        UNINSTALL_KEY,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustyard"
    );
}

#[cfg(not(windows))]
#[test]
fn install_says_it_is_for_windows() {
    let (dir, paths, from) = setup("self-install-unix", b"x");
    match install(&paths, "1.2.3", &from) {
        Ok(_) => panic!("install should only work on Windows"),
        Err(e) => assert!(e.to_string().contains("Windows"), "{e}"),
    }
    std::fs::remove_dir_all(dir).ok();
}

// ---- QA round 1 ----

/// The user had the folder on PATH before Rustyard was installed; install
/// says "already on your user PATH" and does not add it, yet uninstall
/// takes the user's own entry away.
#[test]
fn proof_uninstall_keeps_a_path_entry_install_did_not_add() {
    let (dir, paths, from) = setup("proof-path-owned", b"x");
    let before = format!(r"C:\Windows;{}", home_text(&paths));
    let mut sys = Fake::with_path(&before);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path_writes, 0, "install did not touch PATH");
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before, "uninstall removed a PATH entry it never added");
}

/// Uninstall rewrites unrelated parts of the user PATH (drops empty entries).
#[test]
fn proof_uninstall_leaves_other_entries_byte_identical() {
    let (dir, paths, from) = setup("proof-path-bytes", b"x");
    let before = r"C:\a;;C:\b;";
    let mut sys = Fake::with_path(before);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before);
}

/// Install added the entry; a second install finds it already on PATH, yet
/// the entry is still Rustyard's, so uninstall takes it away.
#[test]
fn uninstall_after_a_second_install_removes_the_entry_install_added() {
    let (dir, paths, from) = setup("self-install-owned-twice", b"x");
    let before = r"C:\Windows";
    let mut sys = Fake::with_path(before);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path_writes, 1);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path_writes, 1, "the second install found it on PATH");
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before);
}

#[test]
fn record_update_refreshes_version_and_size_of_the_installed_copy() {
    let (dir, paths, from) = setup("self-record-update", b"x");
    let mut sys = Fake::default();
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    std::fs::write(installed_exe(&paths), vec![0u8; 3000]).unwrap();
    record_update(&paths, "2.0.0", &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    let got = as_map(&sys.entry.expect("an uninstall entry"));
    assert_eq!(got["DisplayVersion"], text("2.0.0"));
    assert_eq!(got["EstimatedSize"], Value::Number(3));
    assert_eq!(got, as_map(&uninstall_entry(&paths, "2.0.0", 3)));
}

#[test]
fn record_update_does_nothing_when_nothing_is_installed() {
    let dir = temp_dir("self-record-update-nothing");
    let paths = Paths::under(dir.join("home"));
    let mut sys = Fake::default();
    let result = record_update(&paths, "2.0.0", &mut sys);
    std::fs::remove_dir_all(dir).ok();
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(sys.entry, None);
}

// ---- round 2: expanded PATH entries ----

impl Fake {
    /// A Fake whose `expand` knows these `%NAME%` variables.
    fn with_vars(path: &str, vars: &[(&str, &str)]) -> Fake {
        Fake {
            vars: vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            ..Fake::with_path(path)
        }
    }

    /// Replaces each known `%NAME%`, ignoring case; unknown ones stay as written.
    fn expand_vars(&self, entry: &str) -> String {
        let mut out = String::new();
        let mut rest = entry;
        while let Some(start) = rest.find('%') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            let Some(end) = after.find('%') else {
                out.push_str(&rest[start..]);
                return out;
            };
            let name = &after[..end];
            match self.vars.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
                Some((_, value)) => {
                    out.push_str(value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    out.push_str(name);
                    rest = &after[end..];
                }
            }
        }
        out.push_str(rest);
        out
    }
}

fn local_vars() -> impl Fn(&str) -> String {
    let fake = Fake::with_vars("", &[("LOCALAPPDATA", r"C:\Users\u\AppData\Local")]);
    move |e: &str| fake.expand_vars(e)
}

#[test]
fn the_fake_expands_known_variables_ignoring_case() {
    let fake = Fake::with_vars("", &[("LOCALAPPDATA", r"C:\L")]);
    assert_eq!(fake.expand(r"%LocalAppData%\x"), r"C:\L\x");
    assert_eq!(fake.expand(r"%OTHER%\x;%"), r"%OTHER%\x;%");
}

#[test]
fn with_dir_expanded_sees_the_unexpanded_form() {
    let expand = local_vars();
    for path in [
        r"C:\Windows;%LOCALAPPDATA%\Programs\Rustyard",
        r"C:\Windows;%localappdata%\programs\rustyard\",
    ] {
        assert_eq!(with_dir_expanded(path, DIR, &expand).unwrap(), None, "{path}");
    }
    assert_eq!(
        with_dir_expanded(r"C:\Windows;%LOCALAPPDATA%\Other", DIR, &expand).unwrap(),
        Some(format!(r"C:\Windows;%LOCALAPPDATA%\Other;{DIR}"))
    );
}

#[test]
fn without_dir_expanded_removes_the_unexpanded_form() {
    let expand = local_vars();
    assert_eq!(
        without_dir_expanded(r"C:\a;%LOCALAPPDATA%\Programs\Rustyard;C:\b", DIR, &expand),
        Some(r"C:\a;C:\b".to_owned())
    );
}

#[test]
fn install_leaves_the_path_alone_when_it_names_home_through_a_variable() {
    let (dir, paths, from) = setup("self-install-var-path", b"x");
    let before = r"C:\Windows;%RTHOME%";
    let home = home_text(&paths);
    let mut sys = Fake::with_vars(before, &[("RTHOME", &home)]);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let after_install = (sys.path.clone(), sys.path_writes);
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(after_install, (before.to_owned(), 0), "install saw home on PATH");
    assert_eq!(sys.path, before, "uninstall kept the entry install did not add");
}

/// Implements only what `System` requires.
struct Bare;

impl System for Bare {
    fn set_uninstall_entry(&mut self, _: &[(&'static str, Value)]) -> crate::Result<()> {
        Ok(())
    }

    fn remove_uninstall_entry(&mut self) -> crate::Result<()> {
        Ok(())
    }

    fn user_path(&self) -> crate::Result<String> {
        Ok(String::new())
    }

    fn set_user_path(&mut self, _: &str) -> crate::Result<()> {
        Ok(())
    }
}

#[test]
fn the_default_expand_changes_nothing() {
    for entry in [r"%LOCALAPPDATA%\Programs\Rustyard", r"C:\Windows", "", "%"] {
        assert_eq!(Bare.expand(entry), entry);
    }
    assert_eq!(Fake::default().expand(r"%LOCALAPPDATA%\x"), r"%LOCALAPPDATA%\x");
}

// ---- falsifier round 2 (appended to crates/core/src/self_install/tests.rs) ----

/// Nearby inputs for F2: install then uninstall must give back the PATH
/// byte for byte, wherever the user's entries sit.
#[test]
fn r2_roundtrip_many_paths() {
    for before in [
        "",
        ";",
        r"C:\a",
        r"C:\a;",
        r"C:\a;;",
        r";C:\a",
        r"C:\a;;C:\b",
        r"%USERPROFILE%\bin;C:\a;",
        r"C:\a;C:\b;C:\c",
    ] {
        let (dir, paths, from) = setup("r2-roundtrip", b"x");
        let mut sys = Fake::with_path(before);
        install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
        uninstall_with(&paths, &mut sys).unwrap();
        std::fs::remove_dir_all(dir).ok();
        assert_eq!(sys.path, before, "roundtrip of {before:?}");
    }
}

/// F1 nearby: the user's own entry with other casing / trailing slash.
#[test]
fn r2_user_entry_other_forms_kept() {
    let (dir, paths, from) = setup("r2-forms", b"x");
    let home = home_text(&paths);
    for own in [home.to_uppercase(), format!("{home}\\"), home.to_lowercase()] {
        let before = format!(r"{own};C:\Windows");
        let mut sys = Fake::with_path(&before);
        install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
        uninstall_with(&paths, &mut sys).unwrap();
        assert_eq!(sys.path, before, "own entry {own:?}");
    }
    std::fs::remove_dir_all(dir).ok();
}

/// Writes the PATH, then the process dies (simulated by a panic) before
/// install records that the entry is Rustyard's.
struct CrashAfterPathWrite(Fake);

impl System for CrashAfterPathWrite {
    fn set_uninstall_entry(&mut self, v: &[(&'static str, Value)]) -> crate::Result<()> {
        self.0.set_uninstall_entry(v)
    }
    fn remove_uninstall_entry(&mut self) -> crate::Result<()> {
        self.0.remove_uninstall_entry()
    }
    fn user_path(&self) -> crate::Result<String> {
        self.0.user_path()
    }
    fn set_user_path(&mut self, value: &str) -> crate::Result<()> {
        self.0.set_user_path(value)?;
        panic!("killed right after the PATH write");
    }
}

/// A crash between the PATH write and the marker write leaves an entry
/// Rustyard added that no later install or uninstall will ever take away.
#[test]
fn r2_crash_between_path_write_and_marker_leaks_the_entry() {
    let (dir, paths, from) = setup("r2-crash", b"x");
    let before = r"C:\Windows";
    let mut crashing = CrashAfterPathWrite(Fake::with_path(before));
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = install_with(&paths, "1.2.3", &from, &mut crashing);
    }));
    assert!(crashed.is_err());
    // The user runs install again (it is idempotent) and later uninstalls.
    let mut sys = crashing.0.clone();
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before, "Rustyard's own PATH entry outlived uninstall");
}

/// A marker write that fails after the PATH write (here: the name is taken
/// by a folder) fails install with the PATH already changed and unowned.
#[test]
fn r2_failed_marker_write_leaves_path_changed_and_unowned() {
    let (dir, paths, from) = setup("r2-marker-fail", b"x");
    std::fs::create_dir_all(paths.own_home.join(".added-to-path")).unwrap();
    let before = r"C:\Windows";
    let mut sys = Fake::with_path(before);
    let result = install_with(&paths, "1.2.3", &from, &mut sys);
    std::fs::remove_dir_all(dir).ok();
    assert!(
        result.is_ok() || sys.path == before,
        "install failed ({:?}) yet changed PATH to {:?}",
        result.err().map(|e| e.to_string()),
        sys.path
    );
}

// ---- falsifier round 3 (appended to crates/core/src/self_install/tests.rs) ----

/// Rustyard added its (expanded) entry; later the user adds their own
/// `%LOCALAPPDATA%\Programs\Rustyard`. Uninstall must take away only the
/// entry it added; the user's own unexpanded entry was never Rustyard's.
#[test]
fn r3_uninstall_keeps_the_users_unexpanded_entry_beside_its_own() {
    let (dir, paths, from) = setup("r3-both", b"x");
    let home = home_text(&paths);
    let local = paths
        .own_home
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let mut sys = Fake::with_vars(r"C:\Windows", &[("LOCALAPPDATA", &local)]);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path, format!(r"C:\Windows;{home}"));
    // The user adds their own entry through a variable. The OS separator makes
    // it expand to home everywhere, not only on Windows.
    let sep = std::path::MAIN_SEPARATOR;
    let users = format!("%LOCALAPPDATA%{sep}Programs{sep}Rustyard");
    assert_eq!(sys.expand(&users), home, "the user's entry names home");
    sys.path = format!(r"C:\Windows;{home};{users}");
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(
        sys.path,
        format!(r"C:\Windows;{users}"),
        "uninstall removed the user's own unexpanded entry"
    );
}

/// The PATH write fails after the marker is written: no marker stays behind.
struct FailPathWrite(Fake);

impl System for FailPathWrite {
    fn set_uninstall_entry(&mut self, v: &[(&'static str, Value)]) -> crate::Result<()> {
        self.0.set_uninstall_entry(v)
    }
    fn remove_uninstall_entry(&mut self) -> crate::Result<()> {
        self.0.remove_uninstall_entry()
    }
    fn user_path(&self) -> crate::Result<String> {
        self.0.user_path()
    }
    fn set_user_path(&mut self, _: &str) -> crate::Result<()> {
        Err(crate::Error::new("access denied"))
    }
}

#[test]
fn r3_failed_path_write_leaves_no_marker() {
    let (dir, paths, from) = setup("r3-fail-path", b"x");
    let mut sys = FailPathWrite(Fake::with_path(r"C:\Windows"));
    let r = install_with(&paths, "1.2.3", &from, &mut sys);
    let marker = paths.own_home.join(".added-to-path").exists();
    std::fs::remove_dir_all(dir).ok();
    assert!(r.is_err());
    assert!(!marker, "marker left after a failed PATH write");
    assert_eq!(sys.0.path, r"C:\Windows");
}

/// Crash after the marker, before the PATH write; reinstall then uninstall.
struct CrashBeforePathWrite(Fake);

impl System for CrashBeforePathWrite {
    fn set_uninstall_entry(&mut self, v: &[(&'static str, Value)]) -> crate::Result<()> {
        self.0.set_uninstall_entry(v)
    }
    fn remove_uninstall_entry(&mut self) -> crate::Result<()> {
        self.0.remove_uninstall_entry()
    }
    fn user_path(&self) -> crate::Result<String> {
        self.0.user_path()
    }
    fn set_user_path(&mut self, _: &str) -> crate::Result<()> {
        panic!("killed before the PATH write");
    }
}

#[test]
fn r3_crash_before_path_write_then_reinstall_and_uninstall() {
    let (dir, paths, from) = setup("r3-crash-before", b"x");
    let before = r"C:\Windows";
    let mut crashing = CrashBeforePathWrite(Fake::with_path(before));
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = install_with(&paths, "1.2.3", &from, &mut crashing);
    }));
    assert!(crashed.is_err());
    // Uninstall straight after the crash: marker, no entry.
    let mut sys = crashing.0.clone();
    uninstall_with(&paths, &mut sys).unwrap();
    assert_eq!(sys.path, before);
    // Install again, then uninstall: the entry is owned and goes.
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let home = home_text(&paths);
    assert_eq!(sys.path, format!(r"{before};{home}"));
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before);
}

/// Windows' own expansion: read-only. Known variable filled in, unknown kept.
#[cfg(windows)]
#[test]
fn r3_registry_expand_known_and_unknown() {
    let reg = Registry::real();
    let local = std::env::var("LOCALAPPDATA").unwrap();
    assert_eq!(
        reg.expand(r"%LOCALAPPDATA%\Programs\Rustyard"),
        format!(r"{local}\Programs\Rustyard")
    );
    assert_eq!(reg.expand(r"%NO_SUCH_VAR_R3%\x"), r"%NO_SUCH_VAR_R3%\x");
    assert_eq!(reg.expand(""), "");
    assert_eq!(reg.expand("%"), "%");
    let long = "a".repeat(40_000);
    assert_eq!(reg.expand(&long), long);
}

// ---- uninstall says what it left on PATH ----

fn left_sentence(paths: &Paths) -> String {
    format!(
        "Left {} on your user PATH, because it was there before Rustyard.",
        home_text(paths)
    )
}

/// The user's `%RTHOME%` names home; uninstall keeps it and says so.
#[test]
fn uninstall_says_it_left_the_users_variable_entry() {
    let (dir, paths, from) = setup("left-var", b"x");
    let home = home_text(&paths);
    let before = r"C:\Windows;%RTHOME%";
    let mut sys = Fake::with_vars(before, &[("RTHOME", &home)]);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let steps = uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before);
    assert!(steps.contains(&left_sentence(&paths)), "{steps:?}");
}

/// Install added the literal entry; the user added `%RTHOME%` later.
/// Uninstall removes only its own and says it left the user's.
#[test]
fn uninstall_says_it_left_the_users_entry_beside_its_own() {
    let (dir, paths, from) = setup("left-beside", b"x");
    let home = home_text(&paths);
    let mut sys = Fake::with_vars(r"C:\Windows", &[("RTHOME", &home)]);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path, format!(r"C:\Windows;{home}"));
    sys.path = format!(r"C:\Windows;{home};%RTHOME%");
    let steps = uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, r"C:\Windows;%RTHOME%");
    assert!(steps.contains(&left_sentence(&paths)), "{steps:?}");
}

#[test]
fn uninstall_says_nothing_left_when_no_entry_remains() {
    let (dir, paths, from) = setup("left-none", b"x");
    let mut sys = Fake::with_path(r"C:\Windows");
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let steps = uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, r"C:\Windows");
    assert!(!steps.iter().any(|s| s.starts_with("Left ")), "{steps:?}");
}

#[test]
fn uninstall_says_it_left_a_literal_entry_it_did_not_add() {
    let (dir, paths, from) = setup("left-literal", b"x");
    let before = format!(r"C:\Windows;{}", home_text(&paths));
    let mut sys = Fake::with_path(&before);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    let steps = uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(sys.path, before);
    assert!(steps.contains(&left_sentence(&paths)), "{steps:?}");
}

// ---- falsifier round 4 (appended to crates/core/src/self_install/tests.rs) ----

fn r4_local(paths: &Paths) -> String {
    paths
        .own_home
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

/// Install, then let `rewrite` change the stored PATH, then uninstall.
fn r4_after_rewrite(tag: &str, rewrite: &dyn Fn(&str) -> String) -> (String, String) {
    let (dir, paths, from) = setup(tag, b"x");
    let home = home_text(&paths);
    let local = r4_local(&paths);
    let mut sys = Fake::with_vars(r"C:\Windows", &[("LOCALAPPDATA", &local)]);
    install_with(&paths, "1.2.3", &from, &mut sys).unwrap();
    assert_eq!(sys.path, format!(r"C:\Windows;{home}"));
    assert!(paths.own_home.join(".added-to-path").exists());
    sys.path = rewrite(&home);
    uninstall_with(&paths, &mut sys).unwrap();
    std::fs::remove_dir_all(dir).ok();
    (sys.path, home)
}

#[test]
fn r4_other_case_is_removed() {
    let (path, _) = r4_after_rewrite("r4-case", &|h| format!(r"C:\Windows;{}", h.to_uppercase()));
    assert_eq!(path, r"C:\Windows");
}

#[test]
fn r4_trailing_backslash_is_removed() {
    let (path, _) = r4_after_rewrite("r4-slash", &|h| format!(r"C:\Windows;{h}\"));
    assert_eq!(path, r"C:\Windows");
}

#[test]
fn r4_two_literal_copies_are_removed() {
    let (path, _) = r4_after_rewrite("r4-two", &|h| format!(r"C:\Windows;{h};C:\b;{h}"));
    assert_eq!(path, r"C:\Windows;C:\b");
}

/// A PATH editor rewrote Rustyard's own entry (the only Rustyard entry left)
/// with a variable. The marker says it is Rustyard's; the folder is about to
/// be deleted, so a dead entry must not stay.
// Windows only: `%VAR%\...` PATH entries and `self install` exist only there.
#[cfg(windows)]
#[test]
fn r4_own_entry_rewritten_as_variable_is_removed() {
    let (path, _) = r4_after_rewrite("r4-var", &|_| r"C:\Windows;%LOCALAPPDATA%\Programs\Rustyard".to_owned());
    assert_eq!(
        path, r"C:\Windows",
        "Rustyard's own entry, rewritten as a variable, was left on PATH"
    );
}

// ---- I-20: the moved copy goes once every Rustyard has closed ----

/// Polls until `done` holds, for at most `secs` seconds.
#[cfg(windows)]
fn within(secs: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while std::time::Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    done()
}

/// Waits for the hidden `cmd` to end by itself. Killing it would orphan its ping.
#[cfg(windows)]
fn ends_within(process: &std::os::windows::io::OwnedHandle, secs: u32) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::WaitForSingleObject;
    // SAFETY: `process` is open for the whole call.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), secs * 1000) == WAIT_OBJECT_0 }
}

/// Holds `file` open so that a delete fails, as it does for a mapped exe.
#[cfg(windows)]
fn hold_open(file: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ only
        .open(file)
        .unwrap()
}

#[test]
fn delete_later_command_retries_and_quotes() {
    let ping = Path::new(r"C:\Windows\System32\ping.exe");
    let file = temp_dir("i20 cmd").join("rustyard-uninstalled-7.exe");
    let file_text = file.to_string_lossy().into_owned();
    assert!(
        file_text.contains(' '),
        "the test path should hold a space: {file_text}"
    );
    let command = delete_later_command(&file, ping, 1800, 2).expect("a plain path gives a command");
    assert!(
        command.contains(&format!("\"{file_text}\"")),
        "the path is not quoted in: {command}"
    );
    assert!(command.contains("del"), "no del in: {command}");
    assert!(
        command.contains(r#""C:\Windows\System32\ping.exe" -n 3 "#),
        "ping has no full path in: {command}"
    );
    assert!(command.contains("1800"), "the tries count is not in: {command}");

    let with_percent = temp_dir("i20-pct").join("100%done").join("rustyard-uninstalled-7.exe");
    assert_eq!(delete_later_command(&with_percent, ping, 1800, 2), None);
    let with_quote = PathBuf::from("C:\\a\"b\\rustyard-uninstalled-7.exe");
    assert_eq!(delete_later_command(&with_quote, ping, 1800, 2), None);
}

#[cfg(windows)]
#[test]
fn delete_later_waits_until_the_file_is_free() {
    let file = temp_dir("i20 wait").join("rustyard-uninstalled-8.exe");
    std::fs::write(&file, b"parked").unwrap();
    let held = hold_open(&file);
    let process = delete_later(&file, 60, 1).expect("delete_later spawns");
    // Longer than a single delayed `del` would wait.
    std::thread::sleep(std::time::Duration::from_secs(6));
    assert!(file.exists(), "the file went while another program still held it");
    drop(held);
    assert!(
        within(20, || !file.exists()),
        "the file stayed after the last holder closed it"
    );
    assert!(ends_within(&process, 20), "cmd still runs after the file went");
}

/// Out of tries, the hidden `cmd` ends and the next sweep takes the copy.
#[cfg(windows)]
#[test]
fn delete_later_gives_up_and_the_next_sweep_takes_the_copy() {
    let dir = temp_dir("i20 limit");
    let file = dir.join("rustyard-uninstalled-10.exe");
    std::fs::write(&file, b"parked").unwrap();
    let held = hold_open(&file);
    let process = delete_later(&file, 2, 1).expect("delete_later spawns");
    assert!(ends_within(&process, 30), "cmd did not stop after its tries");
    assert!(file.exists(), "the file went while another program still held it");
    drop(held);
    assert_eq!(clean_parked(&dir), 1);
    assert!(!file.exists());
}

#[cfg(windows)]
#[test]
fn delete_later_removes_a_free_file_at_once() {
    let file = temp_dir("i20 free").join("rustyard-uninstalled-9.exe");
    std::fs::write(&file, b"parked").unwrap();
    let process = delete_later(&file, 30, 1).expect("delete_later spawns");
    assert!(within(10, || !file.exists()), "a free file was not deleted within 10 s");
    assert!(ends_within(&process, 20), "cmd still runs after the file went");
}

#[test]
fn clean_parked_removes_only_parked_copies() {
    let dir = temp_dir("i20-clean");
    let parked = ["rustyard-uninstalled-1.exe", "rustyard-uninstalled-22.exe"];
    let others = [
        "rustyard-uninstalled-my own notes.exe",
        "rustyard-uninstalled-.exe",
        "rustyard.exe",
        "notes.txt",
    ];
    for name in parked.iter().chain(&others) {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    assert_eq!(clean_parked(&dir), 2);
    for name in parked {
        assert!(!dir.join(name).exists(), "{name} stayed");
    }
    for name in others {
        assert!(dir.join(name).exists(), "{name} went");
    }
}

#[cfg(windows)]
#[test]
fn clean_parked_skips_a_copy_in_use() {
    let dir = temp_dir("i20-in-use");
    let file = dir.join("rustyard-uninstalled-3.exe");
    std::fs::write(&file, b"x").unwrap();
    let held = hold_open(&file);
    assert_eq!(clean_parked(&dir), 0);
    assert!(file.exists());
    drop(held);
    assert_eq!(clean_parked(&dir), 1);
    assert!(!file.exists());
}

/// Set only for the `i20_child_*` tests, which a parent test runs from a
/// copy of this test program.
#[cfg(windows)]
const I20_ROOT: &str = "RUSTYARD_TEST_I20_ROOT";

/// A child this test started, ended on drop, also when the test fails.
#[cfg(windows)]
struct Running(std::process::Child);

#[cfg(windows)]
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs the ignored test `name` in the installed copy under `root`, with a Temp of its own.
#[cfg(windows)]
fn i20_child(root: &Path, name: &str) -> std::process::Command {
    i20_child_in(&installed_exe(&Paths::under(root.to_path_buf())), root, name)
}

/// [`i20_child`] in `program`, another copy of this test program.
#[cfg(windows)]
fn i20_child_in(program: &Path, root: &Path, name: &str) -> std::process::Command {
    let tmp = root.join("tmp");
    let mut command = std::process::Command::new(program);
    command
        .arg(format!("self_install::tests::{name}"))
        .args(["--exact", "--ignored", "--nocapture"])
        .env(I20_ROOT, root)
        .env("TEMP", &tmp)
        .env("TMP", &tmp)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

/// An open Rustyard window: runs until its stdin closes, so it never outlives the parent.
#[cfg(windows)]
#[test]
#[ignore = "run by uninstall_with_a_window_open"]
fn i20_child_window() {
    let Some(root) = std::env::var_os(I20_ROOT) else {
        return;
    };
    std::fs::write(Path::new(&root).join("window-open"), b"").unwrap();
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
}

#[cfg(windows)]
#[test]
#[ignore = "run by uninstall_with_a_window_open"]
fn i20_child_uninstall() {
    let Some(root) = std::env::var_os(I20_ROOT) else {
        return;
    };
    let paths = Paths::under(PathBuf::from(root));
    let mut sys = Fake::default();
    // Neither of the two may sweep Temp.
    install_with(&paths, "1.2.3", &installed_exe(&paths), &mut sys).unwrap();
    for step in uninstall_with(&paths, &mut sys).unwrap() {
        println!("{step}");
    }
}

/// The installed copy uninstalls itself while a window of it is open.
#[cfg(windows)]
#[test]
fn uninstall_with_a_window_open() {
    use std::process::Stdio;
    let root = temp_dir("i20 window");
    let paths = Paths::under(root.clone());
    let exe = installed_exe(&paths);
    let (tmp, work) = (root.join("tmp"), root.join("work"));
    for dir in [&paths.own_home, &tmp, &work] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    // No program has process id 0, so this is never the child's own copy.
    let earlier = tmp.join("rustyard-uninstalled-0.exe");
    std::fs::write(&earlier, b"x").unwrap();

    let window = Running(
        i20_child(&root, "i20_child_window")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    assert!(
        within(20, || root.join("window-open").exists()),
        "the window did not open"
    );

    let mut uninstall = Running(
        i20_child(&root, "i20_child_uninstall")
            .current_dir(&work)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let parked = tmp.join(format!("rustyard-uninstalled-{}.exe", uninstall.0.id()));
    let mut stdout = uninstall.0.stdout.take().unwrap();
    let (send, output) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut text);
        let _ = send.send(text);
    });
    let output = output
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the output of uninstall did not end while the window was open");
    assert!(uninstall.0.wait().unwrap().success(), "{output}");
    let message = format!(
        "Deleted {}. The copy that is running, {}, goes when the last Rustyard window closes. \
         If a window stays open for more than an hour, or you sign out first, \
         it goes at the next Rustyard install or uninstall.",
        exe.display(),
        parked.display()
    );
    assert!(output.contains(&message), "{output}");
    assert!(!exe.exists());
    assert!(
        within(10, || std::fs::remove_dir(&work).is_ok()),
        "the folder uninstall ran from is still in use"
    );

    // Longer than a single delayed `del` would wait.
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(parked.exists(), "the copy went while a window still ran it");
    drop(window);
    assert!(
        within(30, || !parked.exists()),
        "the copy stayed after the window closed"
    );
    assert!(earlier.exists(), "another copy in Temp was swept");
    std::fs::remove_dir_all(root).ok();
}

// ---- I-30: what uninstall says about the moved copy holds ----

#[cfg(windows)]
#[test]
#[ignore = "run by isolated_runs_leave_temp_alone_and_say_so"]
fn i30_child_isolated() {
    let Some(root) = std::env::var_os(I20_ROOT) else {
        return;
    };
    let root = PathBuf::from(root);
    // Never this user's own Temp.
    assert!(std::env::temp_dir().starts_with(&root));
    let paths = Paths {
        isolated: true,
        ..Paths::under(root)
    };
    install(&paths, "1.2.3", &std::env::current_exe().unwrap()).unwrap();
    for step in uninstall(&paths).unwrap() {
        println!("{step}");
    }
}

/// With RUSTYARD_HOME set, a copy in Temp may be another install's. It stays,
/// so uninstall must not promise that a later run takes this one's.
#[cfg(windows)]
#[test]
fn isolated_runs_leave_temp_alone_and_say_so() {
    let root = temp_dir("i30 isolated");
    let exe = installed_exe(&Paths::under(root.clone()));
    let tmp = root.join("tmp");
    for dir in [exe.parent().unwrap(), &tmp] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    // No program has process id 0, so this is never the child's own copy.
    let others = tmp.join("rustyard-uninstalled-0.exe");
    std::fs::write(&others, b"x").unwrap();

    let child = i20_child(&root, "i30_child_isolated")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let parked = tmp.join(format!("rustyard-uninstalled-{}.exe", child.id()));
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
    assert!(others.exists(), "another install's copy in Temp was swept");
    let message = format!(
        "Deleted {}. The copy that is running, {}, goes when the last Rustyard window closes. \
         If a window stays open for more than an hour, or you sign out first, \
         it stays there for you to delete.",
        exe.display(),
        parked.display()
    );
    assert!(text.contains(&message), "{text}");
    assert!(
        within(30, || !parked.exists()),
        "the copy stayed after the program closed"
    );
    std::fs::remove_dir_all(root).ok();
}

#[cfg(windows)]
#[test]
#[ignore = "run by delete_later_uses_windows_own_ping"]
fn i30_child_delete_later() {
    let Some(root) = std::env::var_os(I20_ROOT) else {
        return;
    };
    let file = Path::new(&root).join("rustyard-uninstalled-11.exe");
    std::fs::write(&file, b"parked").unwrap();
    let _held = hold_open(&file);
    let start = std::time::Instant::now();
    let process = delete_later(&file, 3, 2).expect("delete_later spawns");
    assert!(ends_within(&process, 30), "cmd did not stop after its tries");
    let took = start.elapsed();
    assert!(took.as_secs() >= 5, "three tries took only {took:?}");
}

/// Another `ping` first on PATH must not set the pace: one that returns at
/// once would use up the tries while a window is still open.
#[cfg(windows)]
#[test]
fn delete_later_uses_windows_own_ping() {
    let root = temp_dir("i30 ping");
    let bin = root.join("bin");
    for dir in [&bin, &root.join("tmp")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    // whoami returns at once, whatever its arguments.
    std::fs::copy(system_dir().unwrap().join("whoami.exe"), bin.join("ping.exe")).unwrap();
    let mut path = bin.into_os_string();
    path.push(";");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    let out = i20_child_in(&std::env::current_exe().unwrap(), &root, "i30_child_delete_later")
        .env("PATH", path)
        // Makes `cmd` skip its own folder, System32, and go by PATH.
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
    std::fs::remove_dir_all(root).ok();
}

/// `cmd` deletes a path of 259 characters. A longer one it cannot, so
/// `delete_later` must say so rather than start.
#[cfg(windows)]
#[test]
fn delete_later_refuses_a_path_too_long_for_cmd() {
    use std::os::windows::ffi::OsStrExt;
    const NAME: &str = "rustyard-uninstalled-12.exe";
    let root = temp_dir("i30-long");
    let len = |p: &Path| p.as_os_str().encode_wide().count();
    for total in [259, 260, 300] {
        let mut dir = root.join(total.to_string());
        // What is left for folder names, each with its separator.
        let mut left = total - len(&dir) - 1 - NAME.len();
        while left > 0 {
            // Never leaves 1, which has no room for a name.
            let take = if left <= 100 { left } else { (left - 2).min(100) };
            dir.push("d".repeat(take - 1));
            left -= take;
        }
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(NAME);
        assert_eq!(len(&file), total);
        std::fs::write(&file, b"parked").unwrap();
        let started = delete_later(&file, 3, 1);
        assert_eq!(started.is_ok(), total < 260, "{total} characters: {started:?}");
        if let Ok(process) = started {
            assert!(ends_within(&process, 20), "{total} characters: cmd still runs");
            assert!(!file.exists(), "{total} characters: the file stayed");
        }
    }
    std::fs::remove_dir_all(root).ok();
}

/// Half a surrogate pair cannot be written on the command line: `cmd` would
/// look for another file.
#[cfg(windows)]
#[test]
fn delete_later_refuses_a_path_that_is_not_unicode() {
    use std::os::windows::ffi::OsStringExt;
    let name = std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800, u16::from(b'b')]);
    let file = temp_dir("i30-surrogate").join(name).join("rustyard-uninstalled-13.exe");
    assert!(delete_later(&file, 1, 1).is_err());
}
