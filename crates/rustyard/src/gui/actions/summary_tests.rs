//! The toast after an update must say when nothing newer was there, so the
//! row that did not change does not look stale.

use super::*;

fn receipt(id: &str, version: &str, method: Method) -> Receipt {
    Receipt {
        id: id.into(),
        name: id.into(),
        version: version.into(),
        method,
        source: format!("homebrew:{id}"),
        verification: Verification::PackageManager,
        installed_at: 1,
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: false,
        replaces: Vec::new(),
        copies: Default::default(),
        sha256: None,
    }
}

fn brew(id: &str, version: &str) -> Receipt {
    receipt(
        id,
        version,
        Method::Package {
            manager: Manager::Homebrew,
            package: id.into(),
            installed_by: Some(receipts::InstalledBy::Rustyard),
        },
    )
}

fn managed(id: &str, version: &str) -> Receipt {
    receipt(
        id,
        version,
        Method::Managed {
            format: rustyard_core::assets::Format::Zip,
        },
    )
}

#[test]
fn an_update_that_changed_the_version_says_updated() {
    let (line, _) = summary(&[brew("eza", "0.23.6")], &[], 1, true, &[brew("eza", "0.23.5")]);
    assert_eq!(line, "eza is updated.");
}

#[test]
fn an_update_the_manager_had_nothing_for_says_so() {
    let (line, _) = summary(&[brew("eza", "0.23.5")], &[], 1, true, &[brew("eza", "0.23.5")]);
    assert_eq!(line, "eza 0.23.5 is already the newest version Homebrew has.");
}

#[test]
fn a_managed_app_that_did_not_change_is_already_the_newest() {
    let (line, _) = summary(&[managed("dust", "v1.2.8")], &[], 1, true, &[managed("dust", "v1.2.8")]);
    assert_eq!(line, "dust 1.2.8 is already the newest version.");
}

#[test]
fn several_updates_name_the_ones_with_nothing_newer() {
    let before = [brew("eza", "0.23.5"), brew("bat", "0.25.0"), brew("fd", "10.2.0")];
    let after = [brew("eza", "0.23.5"), brew("bat", "0.26.0"), brew("fd", "10.3.0")];
    let (line, _) = summary(&after, &[], 3, true, &before);
    assert_eq!(line, "2 apps updated. Nothing newer for eza.");
}

#[test]
fn several_updates_with_nothing_newer_at_all() {
    let before = [brew("eza", "0.23.5"), brew("bat", "0.25.0")];
    let (line, _) = summary(&before, &[], 2, true, &before);
    assert_eq!(line, "Nothing newer for eza, bat.");
}

#[test]
fn a_reinstall_is_not_an_update() {
    let (line, _) = summary(&[brew("eza", "0.23.5")], &[], 1, false, &[brew("eza", "0.23.5")]);
    assert_eq!(line, "eza is installed.");
}
