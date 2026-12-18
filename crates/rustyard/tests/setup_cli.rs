//! rustyard run under a setup file name acts as its own installer.
//! Every run uses a home of its own (RUSTYARD_HOME skips the registry and
//! PATH). The setup copy is never run without `--silent`: that opens a dialog.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rustyard-test-setup-{tag}-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(exe: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(exe)
        .args(args)
        .env("RUSTYARD_HOME", home)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn said(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A copy of the built rustyard.exe named like the release's setup asset.
fn setup_copy(dir: &Path) -> PathBuf {
    let setup = dir.join("rustyard-v9.9.9-x86_64-pc-windows-msvc-setup.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_rustyard"), &setup).unwrap();
    setup
}

fn installed(home: &Path) -> PathBuf {
    home.join("Programs").join("Rustyard").join("rustyard.exe")
}

fn clean_up(home: &Path, dir: &Path) {
    let exe = installed(home);
    if exe.exists() {
        let _ = run(&exe, home, &["self", "uninstall"]);
    }
    std::fs::remove_dir_all(home).ok();
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn setup_named_copy_installs_silently_and_twice() {
    let dir = temp_dir("silent-dir");
    let home = temp_dir("silent-home");
    let setup = setup_copy(&dir);

    let out = run(&setup, &home, &["--silent"]);
    let first = said(&out);
    let ok = out.status.success();
    let was_installed = installed(&home).exists();
    let setup_kept = setup.exists();

    let out2 = run(&setup, &home, &["--silent"]);
    let second = said(&out2);
    let ok2 = out2.status.success();
    let still_installed = installed(&home).exists();

    clean_up(&home, &dir);

    assert!(ok, "first --silent run failed: {first}");
    assert!(was_installed, "no Programs/Rustyard/rustyard.exe after setup: {first}");
    assert!(setup_kept, "the setup program was removed: {first}");
    assert!(ok2, "second --silent run failed: {second}");
    assert!(still_installed, "rustyard.exe gone after the second run: {second}");
}

#[test]
fn setup_named_copy_with_version_installs_nothing() {
    let dir = temp_dir("version-dir");
    let home = temp_dir("version-home");
    let setup = setup_copy(&dir);

    let out = run(&setup, &home, &["--version"]);
    let text = said(&out);
    let ok = out.status.success();
    let was_installed = installed(&home).exists();

    clean_up(&home, &dir);

    assert!(ok, "{text}");
    assert!(
        text.chars().any(|c| c.is_ascii_digit()) && text.contains('.'),
        "no version: {text}"
    );
    assert!(!was_installed, "--version installed rustyard: {text}");
}

#[test]
fn plain_rustyard_does_not_take_silent() {
    let dir = temp_dir("plain-dir");
    let home = temp_dir("plain-home");

    let out = run(Path::new(env!("CARGO_BIN_EXE_rustyard")), &home, &["--silent"]);
    let text = said(&out);
    let ok = out.status.success();
    let was_installed = installed(&home).exists();

    clean_up(&home, &dir);

    assert!(!ok, "plain rustyard accepted --silent: {text}");
    assert!(!was_installed, "plain rustyard installed itself: {text}");
}
