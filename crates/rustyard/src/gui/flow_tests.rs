use super::*;
use rustyard_core::assets::Format;
use rustyard_core::install::Check;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn opened(name: &str) -> (Home, Rustyard) {
    let dir = std::env::temp_dir().join(format!("rustyard-gui-flow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let paths = Paths {
        isolated: true,
        ..Paths::under(dir.clone())
    };
    let mut app = Rustyard::boot_in(paths).0;
    app.walk = None;
    (Home(dir), app)
}

fn found(program: &str, id: &str, rel: Relation, note: Option<&str>) -> Found {
    Found {
        incumbent: program.into(),
        path: format!("/usr/bin/{program}"),
        commands: vec![program.into()],
        alternatives: vec![(id.into(), rel, note.map(str::to_string))],
        partial: Vec::new(),
    }
}

fn ids(app: &Rustyard, n: usize) -> Vec<String> {
    let os = app.host.platform.os;
    app.index
        .apps
        .iter()
        .filter(|a| a.manifest.kind == Kind::Application && a.supports(os))
        .take(n)
        .map(|a| a.id().to_string())
        .collect()
}

fn plan(id: &str, format: Format) -> Plan {
    Plan {
        id: id.into(),
        name: id.into(),
        version: "1".into(),
        action: Action::Download {
            url: "https://localhost:1/none.zip".into(),
            file_name: "none.zip".into(),
            size: 1,
            format,
            check: Check::default(),
        },
        verification: Verification::PublisherChecksum,
        notes: Vec::new(),
        elevated: false,
    }
}

fn asked(app: &Rustyard) -> Option<&str> {
    match app.dialog.as_ref()? {
        Dialog::Install { plans, .. } => Some(&plans[0].id),
        Dialog::Replace { choices, .. } => Some(&choices.rows[0].id),
        Dialog::Uninstall(r) => Some(&r.id),
    }
}

fn receipt(id: &str, replaces: &[(&str, NameMode)]) -> Receipt {
    Receipt {
        id: id.into(),
        name: id.into(),
        version: "1".into(),
        method: Method::Managed { format: Format::Zip },
        source: String::new(),
        verification: Verification::PublisherChecksum,
        installed_at: 0,
        files: Vec::new(),
        executables: Vec::new(),
        launch: None,
        gui: false,
        replaces: replaces
            .iter()
            .map(|(command, mode)| replace::Takeover {
                command: command.to_string(),
                mode: *mode,
                program: id.into(),
            })
            .collect(),
        copies: Default::default(),
        sha256: None,
    }
}

fn escape(repeat: bool) -> iced::keyboard::Event {
    use iced::keyboard::{Event, Key, Location, Modifiers, key};
    Event::KeyPressed {
        key: Key::Named(key::Named::Escape),
        modified_key: Key::Named(key::Named::Escape),
        physical_key: key::Physical::Code(key::Code::Escape),
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        text: None,
        repeat,
    }
}

fn press_escape(app: &mut Rustyard) {
    let message = shortcut(escape(false)).expect("Escape does something");
    let _ = app.update(message);
}

#[test]
fn replace_asks_when_the_old_name_would_be_left_alone() {
    for (rel, note) in [
        (Relation::Direct, Some("Works another way.")),
        (Relation::Partial, None),
    ] {
        let (_home, mut app) = opened("contradiction");
        let id = ids(&app, 1).remove(0);
        app.found = Some(vec![found("find", &id, rel, note)]);
        let _ = app.update(Message::PlansReady(
            Vec::new(),
            vec![Ok(plan(&id, Format::Zip))],
            Intent::Replace,
            None,
        ));
        assert!(
            app.busy.is_empty(),
            "nothing starts before the user has seen the choice"
        );
        let Some(Dialog::Install { choices: Some(c), .. }) = &app.dialog else {
            panic!("the window must ask: {:?}", app.dialog);
        };
        assert_eq!(c.rows[0].choice, Choice::Redirect, "what the button said");
        assert_eq!(c.rows[0].recommended, Choice::Alongside);
        assert!(c.rows[0].note.is_some());
    }
}

#[test]
fn a_plain_direct_replacement_stays_one_click() {
    let (_home, mut app) = opened("one-click");
    let id = ids(&app, 1).remove(0);
    app.found = Some(vec![found("ls", &id, Relation::Direct, None)]);
    let _ = app.update(Message::PlansReady(
        Vec::new(),
        vec![Ok(plan(&id, Format::Zip))],
        Intent::Replace,
        None,
    ));
    assert!(app.dialog.is_none());
    assert_eq!(app.busy.get(&id), Some(&"Installing…"));
}

#[test]
fn a_question_waits_for_the_one_on_screen() {
    let (_home, mut app) = opened("two-questions");
    let two = ids(&app, 2);
    for id in &two {
        let _ = app.update(Message::PlansReady(
            Vec::new(),
            vec![Ok(plan(id, Format::Msi))],
            Intent::Copy,
            None,
        ));
    }
    assert_eq!(asked(&app), Some(two[0].as_str()));
    let _ = app.update(Message::Cancel);
    assert_eq!(asked(&app), Some(two[1].as_str()));
    let _ = app.update(Message::Cancel);
    assert!(app.dialog.is_none());
}

#[test]
fn plans_do_not_change_an_open_uninstall_question() {
    let (_home, mut app) = opened("uninstall-question");
    let two = ids(&app, 2);
    app.receipts = vec![receipt(&two[0], &[])];
    let _ = app.update(Message::AskUninstall(two[0].clone()));
    let _ = app.update(Message::PlansReady(
        Vec::new(),
        vec![Ok(plan(&two[1], Format::Msi))],
        Intent::Copy,
        None,
    ));
    assert!(matches!(&app.dialog, Some(Dialog::Uninstall(r)) if r.id == two[0]));
}

#[test]
fn an_app_already_being_installed_is_not_started_again() {
    let (_home, mut app) = opened("twice");
    let id = ids(&app, 1).remove(0);
    let ready = || Message::PlansReady(Vec::new(), vec![Ok(plan(&id, Format::Zip))], Intent::Copy, None);
    let _ = app.update(ready());
    assert_eq!(app.runs, 1);
    let _ = app.update(ready());
    assert_eq!(app.runs, 1, "one install of an app at a time");
}

#[test]
fn a_new_index_looks_for_replaceable_programs_again() {
    let (_home, mut app) = opened("rescan");
    let index = (*app.index).clone();
    let _ = app.load_icons();
    let without = app.update(Message::Synced(Ok(None))).units();
    let with = app.update(Message::Synced(Ok(Some(index)))).units();
    assert_eq!(with, without + 2, "a new scan and a cleanup of the logos");
}

#[test]
fn an_app_found_here_can_be_managed_until_it_has_a_receipt() {
    let (_home, mut app) = opened("present");
    let id = ids(&app, 1).remove(0);
    let here = rustyard_core::oxidize::Present {
        id: id.clone(),
        manager: Manager::Cargo,
        package: id.clone(),
    };
    let _ = app.update(Message::Planned(id.clone(), Err("made before the scan".into())));
    let _ = app.update(Message::Present(vec![here]));
    assert!(app.plans.is_empty(), "an old plan would install a second copy");
    assert!(app.unmanaged(&id).is_some());

    app.config.star_asked = false;
    let _ = app.update(Message::Done {
        run: 0,
        update: false,
        installs: vec![(id.clone(), Ok(receipt(&id, &[])))],
        notes: Vec::new(),
    });
    assert!(app.star_offer.is_none(), "Rustyard did not install it");
    assert!(app.notice.as_ref().unwrap().0.starts_with("Rustyard now manages"));

    app.receipts = vec![receipt(&id, &[])];
    assert!(app.unmanaged(&id).is_none(), "Rustyard manages it now");

    // The receipt is gone, and so is the app: not one to manage.
    let _ = app.update(Message::Uninstalled(id.clone(), Ok(String::new())));
    assert!(app.receipts.is_empty() && app.unmanaged(&id).is_none());
}

#[test]
fn starting_the_walkthrough_scans_again() {
    let (_home, mut app) = opened("walk-scan");
    app.found = Some(Vec::new());
    let _ = app.update(Message::Onboard(onboard::Act::Open));
    let task = app.update(Message::Onboard(onboard::Act::Start));
    assert_eq!(task.units(), 1);
    assert!(app.found.is_none(), "an old scan is not shown as a new one");
}

#[test]
fn escape_closes_what_is_on_top() {
    let (_home, mut app) = opened("escape");
    let id = ids(&app, 1).remove(0);
    app.receipts = vec![receipt(&id, &[])];
    let _ = app.update(Message::Open(id.clone()));
    let _ = app.update(Message::AskUninstall(id));
    press_escape(&mut app);
    assert!(app.dialog.is_none() && app.busy.is_empty());
    assert!(app.detail.is_some(), "one press closes one thing");
    press_escape(&mut app);
    assert!(app.detail.is_none());
    let _ = app.update(Message::Onboard(onboard::Act::Open));
    press_escape(&mut app);
    assert!(app.walk.is_none());
    assert!(shortcut(escape(true)).is_none(), "a held key closes one thing");
}

#[test]
fn the_mouse_and_keyboard_go_back_unless_something_covers_the_page() {
    use iced::keyboard::{Event, Key, Location, Modifiers, key};
    use iced::mouse::{Button, Event::ButtonPressed};
    let alt_left = Event::KeyPressed {
        key: Key::Named(key::Named::ArrowLeft),
        modified_key: Key::Named(key::Named::ArrowLeft),
        physical_key: key::Physical::Code(key::Code::ArrowLeft),
        location: Location::Standard,
        modifiers: Modifiers::ALT,
        text: None,
        repeat: false,
    };
    let mouse = |button| {
        mouse_shortcut(
            iced::Event::Mouse(ButtonPressed(button)),
            iced::event::Status::Ignored,
            iced::window::Id::unique(),
        )
    };
    assert!(mouse(Button::Left).is_none());

    let (_home, mut app) = opened("back-shortcuts");
    let id = ids(&app, 1).remove(0);
    for back in [mouse(Button::Back), shortcut(alt_left)] {
        let back = back.expect("it goes back");
        app.receipts = vec![receipt(&id, &[])];
        let _ = app.update(Message::Open(id.clone()));
        let _ = app.update(Message::AskUninstall(id.clone()));
        let _ = app.update(back.clone());
        assert!(app.detail.is_some() && app.dialog.is_some());
        let _ = app.update(Message::Cancel);
        let _ = app.update(back.clone());
        assert!(app.detail.is_none());
        assert_eq!(app.update(back).units(), 0, "a list keeps its place");
    }
}

#[test]
fn the_search_field_is_out_of_reach_under_a_question() {
    let (_home, mut app) = opened("search-under");
    assert!(app.update(Message::FocusSearch).units() > 0);
    let id = ids(&app, 1).remove(0);
    app.receipts = vec![receipt(&id, &[])];
    let task = app.update(Message::AskUninstall(id));
    assert_eq!(task.units(), 1, "the field loses the keyboard");
    assert_eq!(app.update(Message::FocusSearch).units(), 0);
}

#[test]
fn the_walkthrough_can_be_left_while_apps_install() {
    let (_home, mut app) = opened("walk-leave");
    app.config.oxidize_seen = false;
    let _ = app.update(Message::Onboard(onboard::Act::Open));
    let _ = app.update(Message::Onboard(onboard::Act::Go));
    assert!(app.config.oxidize_seen, "it does not open again after this");
    app.busy.insert("eza".into(), "Installing…");
    press_escape(&mut app);
    assert!(app.walk.is_none());
    assert!(app.busy.contains_key("eza"));
}

#[test]
fn plans_ready_leave_other_apps_marked_as_preparing() {
    let (_home, mut app) = opened("preparing");
    app.busy.insert("bat".into(), "Preparing…");
    app.busy.insert("eza".into(), "Preparing…");
    let _ = app.update(Message::PlansReady(vec!["bat".into()], Vec::new(), Intent::Copy, None));
    assert_eq!(app.busy.keys().collect::<Vec<_>>(), ["eza"]);
    let _ = app.update(Message::AutoPlans(Vec::new(), Vec::new()));
    assert!(app.busy.contains_key("eza"));
}

#[test]
fn an_app_being_updated_cannot_be_removed_at_the_same_time() {
    let (_home, mut app) = opened("remove-busy");
    let id = ids(&app, 1).remove(0);
    app.receipts = vec![receipt(&id, &[])];
    let _ = app.update(Message::AskUninstall(id.clone()));
    app.busy.insert(id.clone(), "Updating…");
    let _ = app.update(Message::Confirm);
    assert_eq!(app.busy.get(&id), Some(&"Updating…"));
    assert!(
        app.notice
            .as_ref()
            .is_some_and(|(m, _)| m.contains("Already in progress"))
    );
}

#[test]
fn an_app_rustyard_stops_managing_leaves_my_apps() {
    let (_home, mut app) = opened("stop-managing");
    let id = ids(&app, 1).remove(0);
    let r = Receipt {
        method: Method::Package {
            manager: Manager::Homebrew,
            package: "--bad".into(),
            installed_by: Some(receipts::InstalledBy::User),
        },
        ..receipt(&id, &[])
    };
    receipts::save(&app.paths, &r).unwrap();
    app.receipts = vec![r.clone()];
    app.busy.insert(id.clone(), "Updating…");
    assert_eq!(
        app.update(Message::StopManaging(id.clone())).units(),
        0,
        "not while it updates"
    );
    app.busy.clear();
    assert!(app.update(Message::StopManaging(id.clone())).units() > 0);
    assert!(app.busy.contains_key(&id));
    let said = install::stop_managing(&r, &app.paths).map_err(|e| e.to_string());
    let _ = app.update(Message::Unmanaged(id.clone(), said));
    assert!(app.receipts.is_empty() && app.busy.is_empty());
    assert_eq!(
        app.unmanaged(&id).map(|p| p.manager),
        Some(Manager::Homebrew),
        "still on this computer, also when no scan has seen it"
    );
    assert!(
        app.notice
            .as_ref()
            .is_some_and(|(m, error)| m.contains("no longer manages") && !error)
    );
}

#[test]
fn a_question_waits_until_the_progress_window_is_closed() {
    let (_home, mut app) = opened("after-run");
    let two = ids(&app, 2);
    let _ = app.run_plans(vec![plan(&two[0], Format::Zip)], false, false, Vec::new(), true);
    let _ = app.update(Message::PlansReady(
        Vec::new(),
        vec![Ok(plan(&two[1], Format::Msi))],
        Intent::Copy,
        None,
    ));
    assert!(app.dialog.is_none(), "no question lands under the mouse");
    let _ = app.update(Message::HideRun);
    assert_eq!(asked(&app), Some(two[1].as_str()));
}
