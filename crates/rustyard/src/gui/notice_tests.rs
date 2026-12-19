//! A config.toml that could not be read is shown in the window's notice.

use super::*;

fn dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rustyard-gui-notice-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn an_unreadable_config_is_shown_on_boot() {
    let dir = dir("bad");
    let paths = Paths::under(dir.clone());
    std::fs::create_dir_all(paths.config_file.parent().unwrap()).unwrap();
    std::fs::write(&paths.config_file, "theme = 42\n").unwrap();

    let app = Rustyard::boot_in(paths).0;
    let (msg, _) = app.notice.clone().expect("an unreadable config.toml must be shown");
    assert!(msg.contains(".bad"), "notice: {msg}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn no_config_shows_no_config_notice() {
    let dir = dir("none");
    let app = Rustyard::boot_in(Paths::under(dir.clone())).0;
    let shown = app.notice.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    assert!(!shown.contains(".bad"), "notice: {shown}");
    std::fs::remove_dir_all(dir).ok();
}

/// Older versions left the old name behind when another receipt was
/// unreadable during an uninstall; the next start after that receipt is gone
/// clears it.
#[test]
fn names_left_by_uninstall_are_cleared_on_boot() {
    let dir = dir("leftover");
    let paths = Paths {
        isolated: true,
        ..Paths::under(dir.clone())
    };
    let receipt = Receipt {
        id: "eza".into(),
        name: "eza".into(),
        version: "1.0.0".into(),
        method: Method::Managed {
            format: rustyard_core::assets::Format::Zip,
        },
        source: "https://example.com/eza.zip".into(),
        verification: Verification::PublisherChecksum,
        installed_at: 1,
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: false,
        replaces: vec![replace::Takeover {
            command: "ls".into(),
            mode: NameMode::Redirect,
            program: "eza".into(),
        }],
        copies: Default::default(),
        sha256: None,
    };
    receipts::save(&paths, &receipt).unwrap();
    assert_eq!(replace::sync(&paths).unwrap(), None);
    let script = paths
        .data
        .join(if cfg!(windows) { "replace.ps1" } else { "replace.sh" });
    let before = std::fs::read(&script).unwrap();
    let other = paths.receipts.join("other.toml");
    std::fs::write(&other, "id = [not toml").unwrap();
    install::uninstall(&receipt, &paths, false).unwrap();
    std::fs::remove_file(&other).unwrap();
    std::fs::write(&script, before).unwrap();
    let left = || std::fs::read_to_string(&script).unwrap_or_default();
    assert!(left().contains("eza"), "the old name must be there before the start");

    let _app = Rustyard::boot_in(paths);
    // The start work runs on its own thread.
    let deadline = Instant::now() + Duration::from_secs(20);
    while left().contains("eza") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !left().contains("eza"),
        "`ls` still opens the removed eza after a start: {}",
        left()
    );
    std::fs::remove_dir_all(dir).ok();
}

fn isolated(dir: &std::path::Path) -> Paths {
    Paths {
        isolated: true,
        ..Paths::under(dir.to_path_buf())
    }
}

/// Sends `message` to an app whose config.toml could not be opened, so it
/// cannot be saved, and checks that the window says so.
fn assert_failed_save_is_shown(name: &str, message: Message) {
    let dir = dir(name);
    let paths = isolated(&dir);
    // Reading a directory fails on every platform, and not with NotFound.
    std::fs::create_dir_all(&paths.config_file).unwrap();
    let file = paths.config_file.display().to_string();
    let mut app = Rustyard::boot_in(paths).0;
    // Only what the message itself says counts, not the notice from boot.
    app.notice = None;

    let _ = app.update(message);

    let (msg, error) = app.notice.clone().expect("a setting that was not saved must be shown");
    assert!(error, "must be shown as an error: {msg}");
    assert!(msg.contains("Could not save settings"), "notice: {msg}");
    assert!(msg.contains(&file), "notice must name {file}: {msg}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_theme_that_could_not_be_saved_is_shown() {
    assert_failed_save_is_shown("theme-unsaved", Message::SetTheme(ThemeChoice::Dark));
}

#[test]
fn a_package_manager_choice_that_could_not_be_saved_is_shown() {
    assert_failed_save_is_shown("managers-unsaved", Message::UsePackageManagers(false));
}

#[test]
fn a_saved_theme_shows_no_error() {
    let dir = dir("theme-saved");
    let paths = isolated(&dir);
    let mut app = Rustyard::boot_in(paths.clone()).0;
    app.notice = None;

    let _ = app.update(Message::SetTheme(ThemeChoice::Dark));

    assert_eq!(app.notice, None);
    assert_eq!(Config::load(&paths).theme, ThemeChoice::Dark);
    std::fs::remove_dir_all(dir).ok();
}
