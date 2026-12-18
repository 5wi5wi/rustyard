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

#[test]
fn proof_two_instances_starting_together_pin_software_forever() {
    let tmp = TempDir::new("proof-race");
    let a = Marks::new(tmp.path());
    assert_eq!(a.choose(false), Choice::Dx12);
    let b = Marks::new(tmp.path());
    let b_choice = b.choose(false);
    a.confirm();
    let later = Marks::new(tmp.path()).choose(false);
    assert_eq!(
        (b_choice, later),
        (Choice::Dx12, Choice::Dx12),
        "healthy DX12 machine was switched to software permanently"
    );
}

#[test]
fn running_copys_start_mark_is_never_taken_for_a_crash() {
    let tmp = TempDir::new("running-copy");
    let a = Marks::new(tmp.path());
    assert_eq!(a.choose(false), Choice::Dx12);
    let b = Marks::new(tmp.path());
    assert_eq!(b.choose(false), Choice::Dx12);
    let c = Marks::new(tmp.path());
    assert_eq!(c.choose(false), Choice::Dx12);
    assert!(a.dx12_unconfirmed());
}

#[test]
fn copy_that_died_before_its_first_frame_is_still_detected() {
    let tmp = TempDir::new("died-dropped");
    let a = Marks::new(tmp.path());
    assert_eq!(a.choose(false), Choice::Dx12);
    drop(a);
    assert_eq!(
        Marks::new(tmp.path()).choose(false),
        Choice::Software { last_start_died: true }
    );
}

// Windows only: other systems let any process delete a file another holds
// open, and the fallback only runs on Windows.

/// Child half of `proof_confirm_race_across_processes`: a second healthy
/// copy in its own process that starts and confirms in a loop.
#[cfg(windows)]
#[test]
fn proof_child_healthy_copy_loop() {
    let Some(dir) = std::env::var_os("RUSTYARD_PROOF_DIR") else {
        return;
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while std::time::Instant::now() < until {
        let m = Marks::new(PathBuf::from(&dir));
        if let Choice::Software { last_start_died: true } = m.choose(false) {
            let _ = std::fs::write(PathBuf::from(&dir).join("CHILD-SAW-CRASH"), b"");
        }
        m.confirm();
    }
}

/// Two healthy copies in two real processes, each starting and reaching its
/// first frame. Neither ever crashes, so neither may ever be counted as a crash.
#[cfg(windows)]
#[test]
fn proof_confirm_race_across_processes() {
    let tmp = TempDir::new("proof-confirm-race");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "renderer::tests::proof_child_healthy_copy_loop",
            "--exact",
            "--nocapture",
        ])
        .env("RUSTYARD_PROOF_DIR", tmp.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut died = 0;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while std::time::Instant::now() < until {
        let m = Marks::new(tmp.path());
        if let Choice::Software { last_start_died: true } = m.choose(false) {
            died += 1;
        }
        m.confirm();
    }
    child.wait().unwrap();
    let child_saw = tmp.path().join("CHILD-SAW-CRASH").exists();
    let pinned = std::fs::read_to_string(tmp.path().join(FAILED)).ok();
    assert!(
        died == 0 && !child_saw && pinned.is_none(),
        "healthy copies counted as crashes: parent {died}, child {child_saw}, failed mark {pinned:?}"
    );
}
