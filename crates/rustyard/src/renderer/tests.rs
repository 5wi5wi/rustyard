use super::*;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// A fresh, empty folder for one test; removed again by `Drop`.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("rustyard-renderer-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every file under `dir` with its contents, sorted.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                todo.push(p.clone());
                out.push((p, Vec::new()));
            } else {
                let bytes = std::fs::read(&p).unwrap();
                out.push((p, bytes));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn fresh_dir_starts_on_dx12_and_marks_the_start() {
    let tmp = TempDir::new("fresh");
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(false), Choice::Dx12);
    assert!(marks.dx12_unconfirmed());
}

#[test]
fn user_choice_writes_nothing_on_a_fresh_dir() {
    let tmp = TempDir::new("user-fresh");
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(true), Choice::User);
    assert!(snapshot(tmp.path()).is_empty());
    assert!(!marks.dx12_unconfirmed());
}

#[test]
fn user_choice_wins_over_a_failed_mark_and_changes_nothing() {
    let tmp = TempDir::new("user-failed");
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(false), Choice::Dx12);
    marks.fail();
    let before = snapshot(tmp.path());
    assert_eq!(Marks::new(tmp.path()).choose(true), Choice::User);
    assert_eq!(snapshot(tmp.path()), before);
    assert!(!marks.dx12_unconfirmed());
}

#[test]
fn confirmed_start_keeps_dx12() {
    let tmp = TempDir::new("confirm");
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(false), Choice::Dx12);
    marks.confirm();
    assert!(!marks.dx12_unconfirmed());
    assert_eq!(Marks::new(tmp.path()).choose(false), Choice::Dx12);
}

#[test]
fn unconfirmed_start_from_an_earlier_run_switches_to_software_and_reports_once() {
    let tmp = TempDir::new("died");
    assert_eq!(Marks::new(tmp.path()).choose(false), Choice::Dx12);
    // The process died here: no confirm, no fail.
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(false), Choice::Software { last_start_died: true });
    assert_eq!(
        Marks::new(tmp.path()).choose(false),
        Choice::Software { last_start_died: false }
    );
}

#[test]
fn fail_after_a_start_switches_to_software() {
    let tmp = TempDir::new("fail");
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(false), Choice::Dx12);
    marks.fail();
    assert!(!marks.dx12_unconfirmed());
    let next = Marks::new(tmp.path());
    assert_eq!(next.choose(false), Choice::Software { last_start_died: false });
    assert!(!next.dx12_unconfirmed());
}

#[test]
fn software_stays_chosen_across_many_starts_after_a_failure() {
    let tmp = TempDir::new("sticky");
    let marks = Marks::new(tmp.path());
    assert_eq!(marks.choose(false), Choice::Dx12);
    marks.fail();
    for _ in 0..10 {
        let marks = Marks::new(tmp.path());
        assert_eq!(marks.choose(false), Choice::Software { last_start_died: false });
        assert!(!marks.dx12_unconfirmed());
    }
}

#[test]
fn an_update_tries_dx12_again_after_a_failure() {
    let tmp = TempDir::new("update");
    let old = Marks::for_version(tmp.path(), "0.17.0");
    assert_eq!(old.choose(false), Choice::Dx12);
    old.fail();
    assert_eq!(
        Marks::for_version(tmp.path(), "0.17.0").choose(false),
        Choice::Software { last_start_died: false }
    );
    let new = Marks::for_version(tmp.path(), "0.18.0");
    assert_eq!(new.choose(false), Choice::Dx12);
    new.fail();
    assert_eq!(
        Marks::for_version(tmp.path(), "0.18.0").choose(false),
        Choice::Software { last_start_died: false }
    );
}

#[test]
fn relaunch_command_uses_software_and_passes_args_through() {
    let exe = Path::new("C:/Program Files/rustyard/rustyard.exe");
    let args: Vec<OsString> = vec!["gui".into(), "--flag".into(), "two words".into()];
    let cmd = relaunch_command(exe, args.clone());
    assert_eq!(cmd.get_program(), exe.as_os_str());
    assert_eq!(
        cmd.get_args().collect::<Vec<_>>(),
        args.iter().map(|a| a.as_os_str()).collect::<Vec<_>>()
    );
    let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
    assert!(envs.contains(&(OsStr::new("ICED_BACKEND"), Some(OsStr::new("tiny-skia")))));
    assert!(envs.contains(&(OsStr::new("WGPU_BACKEND"), None)));
}

#[test]
fn log_path_is_rustyard_log_in_the_data_dir() {
    let data = Path::new("some").join("data");
    assert_eq!(log_path(&data), data.join("rustyard.log"));
}

#[test]
fn log_line_creates_the_folder_and_appends_lines_in_order() {
    let tmp = TempDir::new("log");
    let path = log_path(&tmp.path().join("not").join("yet"));
    log_line(&path, "first message").unwrap();
    log_line(&path, "second message").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("first message"));
    assert!(lines[1].contains("second message"));
}
