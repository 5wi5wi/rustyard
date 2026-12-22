//! After an install that should take over old names, the window must say when
//! the names still open the old programs.

use super::*;
use rustyard_core::manifest::Manifest;

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Isolated, so no shell profile of whoever runs the tests is touched.
fn home(name: &str) -> (Home, Paths) {
    let dir = std::env::temp_dir().join(format!("rustyard-gui-rename-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = Paths {
        isolated: true,
        ..Paths::under(dir.clone())
    };
    (Home(dir), paths)
}

fn app() -> App {
    let manifest = "name = \"Tool\"\nrepository = \"https://github.com/a/tool\"\nbinaries = [\"tool\"]";
    App {
        manifest: Manifest::parse(manifest, "tool").unwrap(),
        meta: Default::default(),
    }
}

/// The receipt an install leaves, before any name is taken over.
fn install(paths: &Paths) {
    let receipt = Receipt {
        id: "tool".into(),
        name: "Tool".into(),
        version: "1.0.0".into(),
        method: Method::Managed {
            format: rustyard_core::assets::Format::Zip,
        },
        source: "https://example.com/tool.zip".into(),
        verification: Verification::PublisherChecksum,
        installed_at: 1,
        files: Vec::new(),
        executables: vec![paths.bin.join("new-tool")],
        launch: None,
        gui: false,
        replaces: Vec::new(),
        copies: Default::default(),
        sha256: None,
    };
    receipts::save(paths, &receipt).unwrap();
}

fn script(paths: &Paths) -> String {
    let name = if cfg!(windows) { "replace.ps1" } else { "replace.sh" };
    std::fs::read_to_string(paths.data.join(name)).unwrap_or_default()
}

fn ls() -> Vec<String> {
    vec!["ls".to_string()]
}

#[test]
fn an_unreadable_receipt_that_stops_replacing_is_said() {
    let (_home, paths) = home("unreadable");
    install(&paths);
    std::fs::write(paths.receipts.join("other.toml"), "id = [not toml").unwrap();

    let note = rename_note(&paths, &app(), &ls(), NameMode::Redirect, None);

    assert!(!script(&paths).contains("new-tool"), "nothing may be replaced here");
    let note = note.expect("`ls` was not replaced, which the window must say");
    assert!(note.contains("could not be read"), "note: {note}");
    assert!(note.contains("other.toml"), "note: {note}");
}

#[test]
fn a_replaced_name_needs_no_note() {
    let (_home, paths) = home("good");
    install(&paths);

    let note = rename_note(&paths, &app(), &ls(), NameMode::Redirect, None);

    assert_eq!(note, None);
    let script = script(&paths);
    assert!(script.contains("ls") && script.contains("new-tool"), "script: {script}");
}

#[test]
fn an_error_and_a_blocked_shell_are_said() {
    let (_home, paths) = home("other-notes");
    let missing = rename_note(&paths, &app(), &ls(), NameMode::Redirect, None);
    assert!(
        missing.as_deref().is_some_and(|n| n.contains("not installed")),
        "note: {missing:?}"
    );

    // An isolated home is never blocked, so whatever apply answers stands in
    // for the blocked text.
    install(&paths);
    let answer = replace::apply(&paths, &app(), &ls(), NameMode::Redirect).unwrap();
    let blocked = rename_note(&paths, &app(), &ls(), NameMode::Redirect, Some(&answer));
    assert_eq!(blocked, Some(short_blocked()));
}

#[test]
fn a_taken_name_is_on_the_receipt_the_window_reads() {
    let (_home, paths) = home("receipt");
    install(&paths);
    let mut receipt = receipts::load(&paths, "tool").unwrap();

    let note = take_over(&paths, &app(), &ls(), NameMode::Redirect, None, &mut receipt);

    assert_eq!(note, None);
    let (line, _) = summary(&[receipt], &[], 1, false, &[]);
    assert_eq!(line, "Tool is installed. Typing ls now opens it.");
}

#[test]
fn a_blocked_shell_is_not_said_to_open_the_app() {
    let (_home, paths) = home("blocked-receipt");
    install(&paths);
    let answer = replace::apply(&paths, &app(), &ls(), NameMode::Redirect).unwrap();
    replace::restore(&paths, "tool").unwrap();
    let mut receipt = receipts::load(&paths, "tool").unwrap();

    let note = take_over(&paths, &app(), &ls(), NameMode::Redirect, Some(&answer), &mut receipt);

    assert_eq!(note, Some(short_blocked()));
    let (line, _) = summary(&[receipt], &[], 1, false, &[]);
    assert_eq!(line, "Tool is installed.");
}

#[test]
fn a_retired_name_is_not_said_to_open_the_app() {
    let (_home, paths) = home("retired");
    install(&paths);
    let mut receipt = receipts::load(&paths, "tool").unwrap();
    take_over(&paths, &app(), &ls(), NameMode::Retire, None, &mut receipt);

    assert_eq!(receipt.replaces.len(), 1);
    let (line, _) = summary(&[receipt], &[], 1, false, &[]);
    assert_eq!(line, "Tool is installed.");
}
