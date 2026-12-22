//! `rustyard self install` and `rustyard self uninstall`, run as the user
//! would, in a home of their own (RUSTYARD_HOME skips the registry and PATH).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn temp_home(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rustyard-test-cli-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn rustyard(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustyard"))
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

#[test]
fn self_install_has_help() {
    let home = temp_home("install-help");
    let out = rustyard(&home, &["self", "install", "--help"]);
    assert!(out.status.success(), "{}", said(&out));
    std::fs::remove_dir_all(home).ok();
}

#[test]
fn self_uninstall_has_help() {
    let home = temp_home("uninstall-help");
    let out = rustyard(&home, &["self", "uninstall", "--help"]);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("--apps"), "{}", said(&out));
    std::fs::remove_dir_all(home).ok();
}

#[cfg(windows)]
#[test]
fn self_install_then_uninstall() {
    let home = temp_home("round-trip");
    let exe = home.join("Programs").join("Rustyard").join("rustyard.exe");

    let out = rustyard(&home, &["self", "install"]);
    assert!(out.status.success(), "{}", said(&out));
    assert!(exe.exists(), "{}", said(&out));

    let out = rustyard(&home, &["self", "uninstall"]);
    assert!(out.status.success(), "{}", said(&out));
    assert!(!exe.exists(), "{}", said(&out));
    std::fs::remove_dir_all(home).ok();
}

#[cfg(not(windows))]
#[test]
fn self_install_is_for_windows() {
    let home = temp_home("not-windows");
    let out = rustyard(&home, &["self", "install"]);
    assert!(!out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("Windows"), "{}", said(&out));
    std::fs::remove_dir_all(home).ok();
}

/// Asking a manager for the package `--bad` fails, so a removal that asked
/// one shows.
fn save_receipt(home: &Path, id: &str, method: &str) {
    let dir = home.join("receipts");
    std::fs::create_dir_all(&dir).unwrap();
    let text = format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\nsource = \"\"\nverification = \"package-manager\"\ninstalled_at = 1\n\n[method]\n{method}\n"
    );
    std::fs::write(dir.join(format!("{id}.toml")), text).unwrap();
}

const HOMEBREW: &str = "type = \"package\"\nmanager = \"homebrew\"\npackage = \"--bad\"";

#[test]
fn removing_all_apps_leaves_those_that_may_be_the_users() {
    let home = temp_home("keep-adopted");
    save_receipt(&home, "eza", &format!("{HOMEBREW}\ninstalled_by = \"user\""));
    save_receipt(&home, "bat", HOMEBREW);
    save_receipt(&home, "ripgrep", "type = \"managed\"\nformat = \"zip\"");
    let out = rustyard(&home, &["self", "uninstall", "--apps"]);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("eza stays"), "{}", said(&out));
    assert!(said(&out).contains("bat stays"), "{}", said(&out));
    assert!(said(&out).contains("ripgrep uninstalled"), "{}", said(&out));
    std::fs::remove_dir_all(home).ok();
}

#[test]
fn unmanage_forgets_the_app_without_asking_its_manager() {
    let home = temp_home("unmanage");
    save_receipt(&home, "eza", &format!("{HOMEBREW}\ninstalled_by = \"user\""));
    let out = rustyard(&home, &["unmanage", "eza"]);
    assert!(out.status.success(), "{}", said(&out));
    assert!(said(&out).contains("no longer manages eza"), "{}", said(&out));
    assert!(!home.join("receipts").join("eza.toml").exists());
    let out = rustyard(&home, &["unmanage", "eza"]);
    assert!(!out.status.success(), "{}", said(&out));
    std::fs::remove_dir_all(home).ok();
}
