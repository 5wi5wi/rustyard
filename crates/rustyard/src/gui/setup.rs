//! The window of Rustyard's setup program: it asks, installs, and opens the
//! installed Rustyard. It looks like the app but shares none of its state.

use super::{ButtonStyle, FILL, Paths, chrome, faint, logo, muted, pixels, progress, style};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, stack, text};
use iced::window::{
    self,
    settings::{PlatformSpecific, platform::CornerPreference},
};
use iced::{Alignment, Border, Element, Padding, Size, Subscription, Task, Theme, theme::Mode};
use std::cell::Cell;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What the user answered, and how the install went. The exit code and what
/// a broken window does next both come from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    Unanswered,
    /// The plain dialogs ask instead of the window.
    InDialogs,
    Cancelled,
    Installing,
    Installed,
    Failed,
}

impl State {
    const ALL: [State; 6] = [
        State::Unanswered,
        State::InDialogs,
        State::Cancelled,
        State::Installing,
        State::Installed,
        State::Failed,
    ];

    pub fn exit_code(self) -> u8 {
        match self {
            State::Cancelled | State::Installed => 0,
            State::Unanswered | State::InDialogs | State::Installing | State::Failed => 1,
        }
    }
}

/// The [`State`], shared by the window, the install thread, the dialogs and
/// the panic hook.
#[derive(Debug, Default)]
pub struct Answer {
    state: AtomicU8,
    /// Why the last install failed.
    error: Mutex<String>,
}

thread_local! {
    static INSTALLING_HERE: Cell<bool> = const { Cell::new(false) };
}

impl Answer {
    pub fn get(&self) -> State {
        State::ALL[usize::from(self.state.load(Ordering::SeqCst))]
    }

    /// Goes to `to` if the state is one of `from`; whether it did.
    fn step(&self, from: &[State], to: State) -> bool {
        from.iter().any(|f| {
            self.state
                .compare_exchange(*f as u8, to as u8, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        })
    }

    /// The plain dialogs may ask: true once, and only before an answer.
    pub fn hand_to_dialogs(&self) -> bool {
        self.step(&[State::Unanswered], State::InDialogs)
    }

    pub fn cancel(&self) {
        self.step(&[State::Unanswered, State::InDialogs], State::Cancelled);
    }

    /// The user pressed Install where `asked_in` says. False when an install
    /// runs or is done, or someone else has the question.
    pub fn begin(&self, asked_in: State) -> bool {
        let begun = self.step(&[asked_in, State::Failed], State::Installing);
        if begun {
            self.set_error(String::new());
        }
        begun
    }

    fn set_error(&self, error: String) {
        *self.error.lock().unwrap_or_else(|p| p.into_inner()) = error;
    }

    /// Does the install `begin` allowed, on this thread, and notes how it ended.
    pub fn install<T>(&self, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        INSTALLING_HERE.set(true);
        let done = work();
        INSTALLING_HERE.set(false);
        let state = match &done {
            Ok(_) => State::Installed,
            Err(e) => {
                self.set_error(e.clone());
                State::Failed
            }
        };
        self.state.store(state as u8, Ordering::SeqCst);
        done
    }

    /// What to do when the window has failed to open or a panic came, on the
    /// thread that panicked.
    pub fn next(&self) -> Next {
        next(self.get(), INSTALLING_HERE.get())
    }

    /// For the error box. `error` is what broke the window.
    pub fn what_went_wrong(&self, error: &str) -> String {
        if self.get() == State::Installed {
            return format!(
                "Rustyard is installed, but its setup stopped unexpectedly. You can open Rustyard from the Start menu.\n\n{error}"
            );
        }
        let install = self.error.lock().unwrap_or_else(|p| p.into_inner());
        let why = if install.is_empty() { error } else { &install };
        format!("Rustyard could not be installed.\n\n{why}")
    }
}

/// What to do once the window has broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Ask with the plain dialogs.
    Ask,
    /// The install still runs on its own thread: let it finish.
    Wait,
    /// Tell the user, then end.
    Tell,
    End,
}

fn next(state: State, installer_died: bool) -> Next {
    match state {
        State::Unanswered => Next::Ask,
        State::Cancelled => Next::End,
        State::Installing if !installer_died => Next::Wait,
        State::InDialogs | State::Installing | State::Installed | State::Failed => Next::Tell,
    }
}

/// Opens the installed Rustyard. `own_backend`: the setup itself set
/// `ICED_BACKEND`, which Rustyard would take for the user's choice and stay
/// on software rendering.
pub fn open_command(exe: &Path, own_backend: bool) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    // In the setup's own folder it would keep that folder from being deleted.
    if let Some(home) = std::env::home_dir().filter(|d| d.is_dir()) {
        cmd.current_dir(home);
    }
    // A relative one would mean another folder there than it did here.
    if let Some(Ok(root)) = std::env::var_os("RUSTYARD_HOME").map(std::path::absolute) {
        cmd.env("RUSTYARD_HOME", root);
    }
    if own_backend {
        cmd.env_remove("ICED_BACKEND");
    }
    cmd
}

/// Shows the window until the user is done; [`Answer`] says how it went.
pub fn run(paths: Paths, answer: Arc<Answer>, own_backend: bool) -> Result<(), String> {
    let boot = move || {
        (
            Setup::new(paths.clone(), answer.clone(), own_backend),
            iced::system::theme().map(Message::SystemTheme),
        )
    };
    style::FONTS
        .into_iter()
        .fold(iced::application(boot, Setup::update, Setup::view), |app, font| {
            app.font(font)
        })
        .title(|_: &Setup| "Rustyard Setup".to_string())
        .default_font(style::UI)
        .theme(Setup::theme)
        .subscription(Setup::subscription)
        .window(settings())
        .run()
        .map_err(|e| e.to_string())
}

const SIZE: Size = Size::new(480.0, 360.0);

fn settings() -> window::Settings {
    window::Settings {
        size: SIZE,
        position: window::Position::Centered,
        resizable: false,
        decorations: false,
        icon: chrome::icon(),
        platform_specific: PlatformSpecific {
            undecorated_shadow: true,
            corner_preference: CornerPreference::Round,
            ..PlatformSpecific::default()
        },
        // `Message::Close` decides: an install is never cut halfway.
        exit_on_close_request: false,
        ..window::Settings::default()
    }
}

#[derive(Debug, Clone)]
enum Stage {
    Ask,
    Installing {
        since: Instant,
    },
    Done {
        exe: PathBuf,
        opening: bool,
        /// Why Rustyard did not open.
        error: Option<String>,
    },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    /// Cancel or Close.
    Secondary,
    Primary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    /// Tab and Shift+Tab: with two buttons, both go to the other one.
    Other,
    Left,
    Right,
}

#[derive(Debug, Clone)]
enum Message {
    Install,
    Installed(Result<PathBuf, String>),
    Open,
    Opened(Result<(), String>),
    Close,
    /// Enter or Space, on the focused button.
    Press,
    Focus(Move),
    Tick(Instant),
    SystemTheme(Mode),
    Window(chrome::Op),
}

impl From<chrome::Op> for Message {
    fn from(op: chrome::Op) -> Self {
        match op {
            chrome::Op::Close => Message::Close,
            op => Message::Window(op),
        }
    }
}

/// Repeats are left out: Enter held since Explorer or SmartScreen must not
/// install, and one press must not pass two stages.
fn key(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed {
        key: Key::Named(named),
        modifiers,
        repeat: false,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.alt() || modifiers.control() || modifiers.logo() {
        return None;
    }
    Some(match named {
        Named::Enter | Named::Space => Message::Press,
        Named::Escape => Message::Close,
        Named::Tab => Message::Focus(Move::Other),
        Named::ArrowLeft => Message::Focus(Move::Left),
        Named::ArrowRight => Message::Focus(Move::Right),
        _ => return None,
    })
}

/// Runs `work` on its own thread once the window takes the task up.
fn on_thread<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Task<Result<T, String>> {
    Task::future(async move {
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || tx.send(work()));
        rx.await
            .unwrap_or_else(|_| Err("The setup stopped unexpectedly.".into()))
    })
}

struct Setup {
    paths: Paths,
    answer: Arc<Answer>,
    /// The setup chose the software renderer, not the user.
    own_backend: bool,
    stage: Stage,
    focus: Focus,
    /// The focus ring shows, from the first time a key moves the focus.
    ring: bool,
    /// Whether the system is in dark mode, once it has said.
    dark: Option<bool>,
    /// The latest frame while the bar moves.
    now: Instant,
}

impl Setup {
    fn new(paths: Paths, answer: Arc<Answer>, own_backend: bool) -> Setup {
        Setup {
            paths,
            answer,
            own_backend,
            stage: Stage::Ask,
            focus: Focus::Primary,
            ring: false,
            dark: None,
            now: Instant::now(),
        }
    }

    fn enter(&mut self, stage: Stage) {
        self.stage = stage;
        self.focus = Focus::Primary;
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Install => {
                if !self.answer.begin(State::Unanswered) {
                    return Task::none();
                }
                self.now = Instant::now();
                self.enter(Stage::Installing { since: self.now });
                let (paths, answer) = (self.paths.clone(), self.answer.clone());
                return on_thread(move || {
                    answer.install(|| {
                        crate::cli::install_self(&paths)
                            .map(|d| d.exe)
                            .map_err(|e| e.to_string())
                    })
                })
                .map(Message::Installed);
            }
            Message::Installed(Ok(exe)) => self.enter(Stage::Done {
                exe,
                opening: false,
                error: None,
            }),
            Message::Installed(Err(e)) => self.enter(Stage::Failed(e)),
            Message::Open => {
                if let Stage::Done { exe, opening, .. } = &mut self.stage
                    && !*opening
                {
                    *opening = true;
                    let (exe, own_backend) = (exe.clone(), self.own_backend);
                    return on_thread(move || {
                        open_command(&exe, own_backend)
                            .spawn()
                            .map(drop)
                            .map_err(|e| e.to_string())
                    })
                    .map(Message::Opened);
                }
            }
            Message::Opened(Ok(())) => return iced::exit(),
            Message::Opened(Err(e)) => {
                if let Stage::Done { opening, error, .. } = &mut self.stage {
                    *opening = false;
                    *error = Some(e);
                }
            }
            Message::Close => {
                if matches!(self.stage, Stage::Installing { .. }) || self.answer.get() == State::InDialogs {
                    return Task::none();
                }
                self.answer.cancel();
                return iced::exit();
            }
            Message::Press => {
                let pressed = match (self.focus, &self.stage) {
                    (Focus::Secondary, _) => Message::Close,
                    (Focus::Primary, Stage::Ask | Stage::Failed(_)) => Message::Install,
                    (Focus::Primary, Stage::Done { .. }) => Message::Open,
                    (Focus::Primary, Stage::Installing { .. }) => return Task::none(),
                };
                return self.update(pressed);
            }
            Message::Focus(to) => {
                self.ring = true;
                self.focus = match (to, self.focus) {
                    (Move::Left, _) | (Move::Other, Focus::Primary) => Focus::Secondary,
                    (Move::Right, _) | (Move::Other, Focus::Secondary) => Focus::Primary,
                };
            }
            Message::Tick(now) => self.now = now,
            Message::SystemTheme(mode) => self.dark = Some(mode == Mode::Dark),
            Message::Window(op) => return chrome::apply(op),
        }
        Task::none()
    }

    /// `None` until the system has said light or dark, as in the app.
    fn theme(&self) -> Option<Theme> {
        self.dark.map(style::theme)
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::system::theme_changes().map(Message::SystemTheme),
            keyboard::listen().filter_map(key),
            window::close_requests().map(|_| Message::Close),
            if matches!(self.stage, Stage::Installing { .. }) {
                window::frames().map(Message::Tick)
            } else {
                Subscription::none()
            },
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        let folder = || {
            let path = self.paths.own_home.display().to_string();
            let path = text(path).font(style::MONO).wrapping(text::Wrapping::Glyph);
            column![faint("Folder").size(12).font(style::MEDIUM), detail(path)].spacing(6)
        };
        let why = |e: &'_ String| detail(text(e.clone()).wrapping(text::Wrapping::WordOrGlyph));
        let (title, middle, primary) = match &self.stage {
            Stage::Ask => (
                "Install Rustyard",
                column![words(muted(ASK).size(14)), folder()],
                Some(("Cancel", "Install", Message::Install)),
            ),
            Stage::Installing { since } => {
                let phase = (self.now.saturating_duration_since(*since).as_secs_f32() / 1.4).fract();
                let bar = container(progress::sweep(phase)).padding(Padding::ZERO.top(10));
                ("Installing Rustyard", column![words(bar), folder()], None)
            }
            Stage::Done { error, .. } => {
                let said = if error.is_some() { NOT_OPENED } else { DONE };
                (
                    "Rustyard is installed",
                    column![words(muted(said).size(14)), error.as_ref().map(why)],
                    Some(("Close", "Open Rustyard", Message::Open)),
                )
            }
            Stage::Failed(e) => (
                "Rustyard could not be installed",
                column![Space::new().height(4), why(e)],
                Some(("Close", "Try again", Message::Install)),
            ),
        };
        let heading = text(title)
            .size(22)
            .font(style::SEMIBOLD)
            .line_height(1.2)
            .style(|t: &Theme| text::Style {
                color: Some(style::heading(t)),
            });
        let upper = column![logo(56.0), heading, middle.spacing(10)].spacing(8);
        let actions = primary.map(|(secondary, label, message)| {
            row![
                Space::new().width(FILL),
                self.action(Focus::Secondary, secondary, Message::Close),
                self.action(Focus::Primary, label, message),
            ]
            .spacing(4)
        });
        // The ring around a button reaches into the margin.
        let body = column![container(upper).padding([0.0, RING]).height(FILL), actions]
            .spacing(12)
            .padding(Padding {
                top: 0.0,
                right: MARGIN - RING,
                bottom: 24.0 - RING,
                left: MARGIN - RING,
            });
        let drag = mouse_area(container(Space::new()).width(FILL).height(chrome::TITLE_BAR_HEIGHT))
            .on_press(Message::Window(chrome::Op::Drag));
        let installing = matches!(self.stage, Stage::Installing { .. });
        let close = (!installing).then(|| chrome::window_button(chrome::Op::Close));
        stack![
            pixels::dissolve(pixels::Ink::Orange, 11),
            column![row![drag, close], body]
        ]
        .width(FILL)
        .height(FILL)
        .into()
    }

    fn action<'a>(&self, which: Focus, label: &'a str, message: Message) -> Element<'a, Message> {
        let (id, look): (_, ButtonStyle) = match which {
            Focus::Secondary => (SECONDARY, style::secondary),
            Focus::Primary => (PRIMARY, style::primary),
        };
        let ring = self.ring && self.focus == which;
        let label = text(label)
            .size(14)
            .font(style::MEDIUM)
            .height(FILL)
            .align_y(Alignment::Center);
        container(button(label).height(36).padding([0, 18]).style(look).on_press(message))
            .id(id)
            .padding(RING)
            .style(move |t: &Theme| {
                container::Style::default().border(Border {
                    color: style::accent(t),
                    width: if ring { 2.0 } else { 0.0 },
                    radius: (style::RADIUS + RING).into(),
                })
            })
            .into()
    }
}

const ASK: &str =
    "The app store for programs written in Rust. It installs for your user only and needs no administrator rights.";
const DONE: &str = "You can open it from the Start menu at any time.";
const NOT_OPENED: &str = "Rustyard is installed, but could not be opened. Open it from the Start menu.";

const SECONDARY: &str = "setup-secondary";
const PRIMARY: &str = "setup-primary";
const DETAIL: &str = "setup-detail";
const MARGIN: f32 = 28.0;
/// The room around a button for its focus ring, always there so that nothing
/// moves when it shows.
const RING: f32 = 3.0;

/// The two lines under the heading, as tall at every stage.
fn words<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(FILL).height(40).into()
}

/// The folder or an error in a quiet box, which scrolls when it is long.
fn detail<'a>(words: text::Text<'a>) -> Element<'a, Message> {
    let bar = scrollable::Scrollbar::new().width(5).scroller_width(5).spacing(8);
    let words = scrollable(words.size(12).width(FILL))
        .width(FILL)
        .direction(scrollable::Direction::Vertical(bar))
        .style(style::scrollbar);
    container(words)
        .id(DETAIL)
        .padding([8, 12])
        .width(FILL)
        .style(style::chip)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Rectangle;
    use iced::advanced::{Layout, Shell, clipboard, layout, renderer::Headless, widget, widget::Tree};
    use iced::keyboard::{Location, Modifiers, key};

    /// The question, about a folder that does not exist. No task runs, so
    /// nothing is installed or opened.
    fn opened() -> Setup {
        let root = std::env::temp_dir().join(format!("rustyard-gui-setup-{}", std::process::id()));
        let paths = Paths {
            isolated: true,
            ..Paths::under(root)
        };
        Setup::new(paths, Arc::default(), true)
    }

    fn exe() -> PathBuf {
        PathBuf::from(r"C:\Programs\Rustyard\rustyard.exe")
    }

    /// Ends the install as its thread does, then tells the window.
    fn end_install(s: &mut Setup, result: Result<PathBuf, String>) {
        let result = s.answer.install(|| result);
        let _ = s.update(Message::Installed(result));
    }

    fn installed() -> Setup {
        let mut s = opened();
        let _ = s.update(Message::Install);
        end_install(&mut s, Ok(exe()));
        s
    }

    fn failed(error: &str) -> Setup {
        let mut s = opened();
        let _ = s.update(Message::Install);
        end_install(&mut s, Err(error.into()));
        s
    }

    fn not_opened(error: &str) -> Setup {
        let mut s = installed();
        let _ = s.update(Message::Open);
        let _ = s.update(Message::Opened(Err(error.into())));
        s
    }

    fn installing() -> Setup {
        let mut s = opened();
        let _ = s.update(Message::Install);
        s
    }

    #[test]
    fn install_starts_once() {
        let mut s = opened();
        assert_eq!(s.update(Message::Install).units(), 1);
        assert!(matches!(s.stage, Stage::Installing { .. }));
        assert_eq!(s.answer.get(), State::Installing);
        assert_eq!(s.update(Message::Install).units(), 0, "a second press does nothing");
        end_install(&mut s, Ok(exe()));
        assert!(matches!(&s.stage, Stage::Done { exe: e, opening: false, error: None } if *e == exe()));
        assert_eq!(s.update(Message::Install).units(), 0, "already installed");
        assert_eq!(s.answer.get(), State::Installed);
    }

    #[test]
    fn closing_while_installing_does_nothing() {
        let mut s = installing();
        assert_eq!(s.update(Message::Close).units(), 0);
        assert!(matches!(s.stage, Stage::Installing { .. }));
        assert_eq!(s.answer.get(), State::Installing);
    }

    #[test]
    fn cancel_ends_without_installing() {
        let mut s = opened();
        assert_eq!(s.update(Message::Close).units(), 1, "the window closes");
        assert_eq!(s.answer.get(), State::Cancelled);
        assert_eq!(s.update(Message::Install).units(), 0, "no install after a cancel");
    }

    #[test]
    fn a_failed_install_can_be_tried_again() {
        let mut s = failed("the disk is full");
        assert!(matches!(&s.stage, Stage::Failed(e) if e == "the disk is full"));
        assert_eq!(s.answer.get(), State::Failed);
        assert_eq!(s.update(Message::Install).units(), 1);
        assert!(matches!(s.stage, Stage::Installing { .. }));
        end_install(&mut s, Ok(exe()));
        assert_eq!(s.answer.get().exit_code(), 0);
    }

    #[test]
    fn closing_a_failed_install_keeps_it_failed() {
        let mut s = failed("no");
        assert_eq!(s.update(Message::Close).units(), 1);
        assert_eq!(s.answer.get().exit_code(), 1);
    }

    #[test]
    fn closing_after_an_install_is_not_a_cancel() {
        let mut s = installed();
        assert_eq!(s.update(Message::Close).units(), 1);
        assert_eq!(s.answer.get(), State::Installed);
        assert_eq!(s.answer.get().exit_code(), 0);
    }

    #[test]
    fn the_window_stays_when_rustyard_does_not_open() {
        let mut s = installed();
        assert_eq!(s.update(Message::Open).units(), 1);
        assert_eq!(s.update(Message::Open).units(), 0, "it is opening already");
        assert_eq!(s.update(Message::Opened(Err("access denied".into()))).units(), 0);
        assert!(matches!(&s.stage, Stage::Done { opening: false, error: Some(e), .. } if e == "access denied"));
        assert_eq!(s.answer.get().exit_code(), 0, "installed all the same");
        assert_eq!(s.update(Message::Open).units(), 1, "it can be tried again");
        assert_eq!(s.update(Message::Opened(Ok(()))).units(), 1, "the window closes");
    }

    fn event(named: Named, modifiers: Modifiers, repeat: bool) -> keyboard::Event {
        keyboard::Event::KeyPressed {
            key: Key::Named(named),
            modified_key: Key::Named(named),
            physical_key: key::Physical::Code(key::Code::Enter),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat,
        }
    }

    /// Presses a key; how many tasks that started.
    fn press_with(s: &mut Setup, named: Named, modifiers: Modifiers) -> usize {
        key(event(named, modifiers, false)).map_or(0, |m| s.update(m).units())
    }

    fn press(s: &mut Setup, named: Named) -> usize {
        press_with(s, named, Modifiers::empty())
    }

    #[test]
    fn enter_and_space_press_the_primary_button_at_first() {
        for named in [Named::Enter, Named::Space] {
            let mut s = opened();
            assert!(!s.ring, "no ring before a key moves the focus");
            assert_eq!(press(&mut s, named), 1);
            assert!(matches!(s.stage, Stage::Installing { .. }), "{named:?}");
            assert!(!s.ring);
        }
    }

    #[test]
    fn escape_is_cancel_or_close() {
        let mut s = opened();
        assert_eq!(press(&mut s, Named::Escape), 1);
        assert_eq!(s.answer.get(), State::Cancelled);
        let mut s = installing();
        assert_eq!(press(&mut s, Named::Escape), 0);
        assert_eq!(s.answer.get(), State::Installing);
        for mut s in [installed(), failed("no"), not_opened("no")] {
            assert_eq!(press(&mut s, Named::Escape), 1);
        }
    }

    #[test]
    fn keys_move_the_focus() {
        let mut s = opened();
        assert_eq!(s.focus, Focus::Primary);
        let none = Modifiers::empty();
        for (named, modifiers, focus) in [
            (Named::Tab, none, Focus::Secondary),
            (Named::Tab, none, Focus::Primary),
            (Named::Tab, Modifiers::SHIFT, Focus::Secondary),
            (Named::Tab, Modifiers::SHIFT, Focus::Primary),
            (Named::ArrowRight, none, Focus::Primary),
            (Named::ArrowLeft, none, Focus::Secondary),
            (Named::ArrowLeft, none, Focus::Secondary),
            (Named::ArrowRight, none, Focus::Primary),
        ] {
            press_with(&mut s, named, modifiers);
            assert_eq!(s.focus, focus, "{named:?} {modifiers:?}");
            assert!(s.ring);
        }
        press(&mut s, Named::ArrowLeft);
        press(&mut s, Named::Enter);
        assert_eq!(s.answer.get(), State::Cancelled, "Enter presses the focused button");
    }

    #[test]
    fn a_new_stage_starts_on_its_primary_button() {
        let mut s = failed("no");
        press(&mut s, Named::ArrowLeft);
        let _ = s.update(Message::Install);
        end_install(&mut s, Ok(exe()));
        assert_eq!(s.focus, Focus::Primary);
        assert!(s.ring, "the user still uses the keyboard");
    }

    #[test]
    fn a_held_key_does_nothing() {
        for named in [Named::Enter, Named::Space, Named::Escape, Named::Tab] {
            assert!(key(event(named, Modifiers::empty(), true)).is_none(), "{named:?}");
            assert!(key(event(named, Modifiers::empty(), false)).is_some(), "{named:?}");
        }
    }

    /// Alt+Space opens the window's menu and Alt+Tab leaves the window.
    #[test]
    fn keys_with_alt_control_or_windows_do_nothing() {
        for modifiers in [Modifiers::ALT, Modifiers::CTRL, Modifiers::LOGO] {
            for named in [Named::Enter, Named::Space, Named::Escape, Named::Tab] {
                assert!(key(event(named, modifiers, false)).is_none(), "{named:?} {modifiers:?}");
            }
        }
    }

    #[test]
    fn one_press_is_one_stage() {
        let mut s = opened();
        let held = || key(event(Named::Enter, Modifiers::empty(), true));
        assert_eq!(press(&mut s, Named::Enter), 1);
        assert!(held().is_none());
        assert_eq!(press(&mut s, Named::Enter), 0, "nothing to press while installing");
        end_install(&mut s, Ok(exe()));
        assert!(held().is_none());
        assert!(matches!(s.stage, Stage::Done { opening: false, .. }));
        assert_eq!(press(&mut s, Named::Enter), 1);
        assert!(matches!(s.stage, Stage::Done { opening: true, .. }));
    }

    #[test]
    fn the_exit_code_says_how_it_ended() {
        for (state, code) in [
            (State::Unanswered, 1),
            (State::InDialogs, 1),
            (State::Cancelled, 0),
            (State::Installing, 1),
            (State::Installed, 0),
            (State::Failed, 1),
        ] {
            assert_eq!(state.exit_code(), code, "{state:?}");
        }
    }

    #[test]
    fn a_broken_window_asks_again_only_before_an_answer() {
        // An error from iced, or a panic on any thread but the installing one.
        for (state, then) in [
            (State::Unanswered, Next::Ask),
            (State::InDialogs, Next::Tell),
            (State::Cancelled, Next::End),
            (State::Installing, Next::Wait),
            (State::Installed, Next::Tell),
            (State::Failed, Next::Tell),
        ] {
            assert_eq!(next(state, false), then, "{state:?}");
        }
        // A panic in the install itself, which nobody can wait for.
        assert_eq!(next(State::Installing, true), Next::Tell);
    }

    #[test]
    fn the_installing_thread_knows_that_it_is_the_one() {
        let answer = Answer::default();
        assert!(answer.begin(State::Unanswered));
        assert_eq!(answer.next(), Next::Wait);
        let _ = answer.install(|| {
            assert_eq!(answer.next(), Next::Tell);
            std::thread::scope(|s| {
                assert_eq!(s.spawn(|| answer.next()).join().unwrap(), Next::Wait);
            });
            Ok(())
        });
        assert_eq!(answer.get(), State::Installed);
    }

    #[test]
    fn the_dialogs_take_the_question_once() {
        let mut s = opened();
        assert!(s.answer.hand_to_dialogs());
        assert!(!s.answer.hand_to_dialogs(), "a panic in the dialogs does not ask again");
        assert_eq!(s.update(Message::Install).units(), 0, "the window no longer installs");
        assert_eq!(s.update(Message::Close).units(), 0, "nor ends the program");
        assert!(s.answer.begin(State::InDialogs));
        let _ = s.answer.install(|| Ok(()));
        assert_eq!(s.answer.get().exit_code(), 0);

        let answer = Answer::default();
        assert!(answer.hand_to_dialogs());
        answer.cancel();
        assert_eq!(answer.get().exit_code(), 0);
        assert!(!installing().answer.hand_to_dialogs(), "never after Install");
        assert!(!failed("no").answer.hand_to_dialogs());
        assert!(!installed().answer.hand_to_dialogs());
    }

    #[test]
    fn what_went_wrong_is_true_in_each_state() {
        let said = failed("the disk is full").answer.what_went_wrong("a panic");
        assert_eq!(said, "Rustyard could not be installed.\n\nthe disk is full");
        let mut s = failed("the disk is full");
        let _ = s.update(Message::Install);
        assert!(
            s.answer.what_went_wrong("a panic").ends_with("\n\na panic"),
            "the first try's error is not this one's"
        );
        let s = opened();
        assert!(s.answer.hand_to_dialogs());
        assert_eq!(
            s.answer.what_went_wrong("a panic"),
            "Rustyard could not be installed.\n\na panic"
        );
        let said = installed().answer.what_went_wrong("a panic");
        assert!(said.starts_with("Rustyard is installed, but"), "{said}");
        assert!(said.ends_with("\n\na panic"), "{said}");
    }

    #[test]
    fn the_setup_picks_a_renderer_only_if_the_user_did_not() {
        use crate::renderer::user_chose;
        assert!(!user_chose(|_| false));
        assert!(user_chose(|v| v == "ICED_BACKEND"));
        assert!(user_chose(|v| v == "WGPU_BACKEND"));
    }

    fn backend(cmd: &Command) -> Option<Option<&std::ffi::OsStr>> {
        cmd.get_envs().find(|(k, _)| *k == "ICED_BACKEND").map(|(_, v)| v)
    }

    #[test]
    fn the_opened_rustyard_gets_only_the_users_renderer() {
        assert_eq!(
            backend(&open_command(&exe(), true)),
            Some(None),
            "what the setup set is taken out"
        );
        assert_eq!(
            backend(&open_command(&exe(), false)),
            None,
            "what the user set is passed on"
        );
    }

    /// Runs itself again with a relative `RUSTYARD_HOME`, which other tests
    /// must not see.
    #[test]
    fn the_opened_rustyard_uses_the_folder_installed_to() {
        const HOME: &str = "RUSTYARD_HOME";
        if std::env::var_os(HOME).is_none_or(|v| v != "portable") {
            let name = "gui::setup::tests::the_opened_rustyard_uses_the_folder_installed_to";
            let out = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name])
                .env(HOME, "portable")
                .current_dir(std::env::temp_dir())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let installed_to = std::path::absolute(Paths::detect().unwrap().data).unwrap();
        let cmd = open_command(&exe(), true);
        let passed_on = cmd.get_envs().find(|(k, _)| *k == HOME).and_then(|(_, v)| v);
        let used = cmd
            .get_current_dir()
            .expect("the user's home folder")
            .join(passed_on.unwrap_or("portable".as_ref()));
        assert_eq!(used, installed_to);
    }

    /// The places and words of a drawn window.
    #[derive(Default)]
    struct Seen {
        boxes: Vec<(Option<widget::Id>, Rectangle)>,
        texts: Vec<(String, Rectangle)>,
    }

    impl widget::Operation for Seen {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }

        fn container(&mut self, id: Option<&widget::Id>, bounds: Rectangle) {
            self.boxes.push((id.cloned(), bounds));
        }

        fn text(&mut self, _: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            self.texts.push((text.to_string(), bounds));
        }
    }

    impl Seen {
        fn find(&self, id: &'static str) -> Option<Rectangle> {
            let id = widget::Id::new(id);
            self.boxes.iter().find(|(i, _)| i.as_ref() == Some(&id)).map(|b| b.1)
        }

        fn says(&self, words: &str) -> bool {
            self.texts.iter().any(|(t, _)| t == words)
        }
    }

    fn renderer() -> iced::Renderer {
        let mut fonts = iced::advanced::graphics::text::font_system().write().unwrap();
        for font in style::FONTS {
            fonts.load_font(font.into());
        }
        drop(fonts);
        let renderer = <iced::Renderer as Headless>::new(style::UI, 16.0.into(), Some("tiny-skia"));
        iced::futures::executor::block_on(renderer).expect("a software renderer")
    }

    fn limits() -> layout::Limits {
        layout::Limits::new(Size::ZERO, SIZE)
    }

    fn seen(s: &Setup) -> Seen {
        let renderer = renderer();
        let mut view = s.view();
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits());
        let mut seen = Seen::default();
        view.as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut seen);
        seen
    }

    /// What a click in the middle of `at` sends.
    fn click(s: &Setup, at: Rectangle) -> Vec<Message> {
        use iced::mouse;
        let renderer = renderer();
        let mut view = s.view();
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits());
        let mut messages = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            view.as_widget_mut().update(
                &mut tree,
                &iced::Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(at.center()),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(SIZE),
            );
        }
        messages
    }

    fn long_folder(mut s: Setup) -> Setup {
        s.paths.own_home = PathBuf::from(format!(r"C:\{}", "W".repeat(197)));
        s
    }

    #[test]
    fn everything_stays_inside_the_window_at_every_stage() {
        let window = Rectangle::with_size(SIZE);
        let (spaced, whole) = ("no room ".repeat(250), "W".repeat(2000));
        let mut tops = Vec::new();
        for (stage, buttons, s) in [
            ("ask", true, opened()),
            ("a long folder", true, long_folder(opened())),
            ("installing", false, installing()),
            ("installing in a long folder", false, long_folder(installing())),
            ("done", true, installed()),
            ("not opened", true, not_opened(&spaced)),
            ("not opened, one word", true, not_opened(&whole)),
            ("failed", true, failed(&spaced)),
            ("failed, one word", true, failed(&whole)),
        ] {
            let seen = seen(&s);
            for id in [SECONDARY, PRIMARY] {
                let at = seen.find(id);
                assert_eq!(at.is_some(), buttons, "{stage}: {id}");
                if let Some(at) = at {
                    assert!(at.is_within(&window), "{stage}: {id} is at {at:?}");
                    assert!(at.width > 60.0 && at.height >= 34.0, "{stage}: {id} is {at:?}");
                    if let Some(detail) = seen.find(DETAIL) {
                        assert!(detail.y + detail.height <= at.y, "{stage}: {detail:?} covers {id}");
                    }
                }
            }
            for (_, at) in &seen.boxes {
                assert!(at.is_within(&window), "{stage}: {at:?}");
            }
            for (words, at) in &seen.texts {
                let words = &words[..words.len().min(20)];
                assert!(at.x >= 0.0 && at.x + at.width <= SIZE.width, "{stage}: {words} {at:?}");
            }
            let (_, heading) = seen.texts.iter().find(|(t, _)| t.contains("Rustyard")).unwrap();
            tops.push((heading.y, heading.height));
        }
        assert!(
            tops.windows(2).all(|w| w[0] == w[1]),
            "the heading moves or wraps: {tops:?}"
        );
    }

    #[test]
    fn a_long_folder_or_error_keeps_some_of_it_in_view() {
        for s in [
            long_folder(opened()),
            long_folder(installing()),
            failed(&"W".repeat(2000)),
        ] {
            let detail = seen(&s).find(DETAIL).unwrap();
            assert!(detail.height > 50.0, "{:?}: {detail:?}", s.stage);
        }
    }

    #[test]
    fn the_buttons_do_what_they_say() {
        for (s, secondary, primary) in [
            (opened(), "Cancel", "Install"),
            (installed(), "Close", "Open Rustyard"),
            (not_opened("no"), "Close", "Open Rustyard"),
            (failed("no"), "Close", "Try again"),
        ] {
            let seen = seen(&s);
            assert!(seen.says(secondary) && seen.says(primary), "{:?}", seen.texts);
            let (left, right) = (seen.find(SECONDARY).unwrap(), seen.find(PRIMARY).unwrap());
            assert!(left.x < right.x, "the primary button is last");
            assert!(matches!(click(&s, left)[..], [Message::Close]));
            let clicked = click(&s, right);
            match s.stage {
                Stage::Done { .. } => assert!(matches!(clicked[..], [Message::Open]), "{clicked:?}"),
                _ => assert!(matches!(clicked[..], [Message::Install]), "{clicked:?}"),
            }
        }
    }

    /// The close button in the corner of the frame.
    fn corner() -> Rectangle {
        Rectangle {
            x: SIZE.width - 46.0,
            y: 0.0,
            width: 46.0,
            height: chrome::TITLE_BAR_HEIGHT,
        }
    }

    #[test]
    fn the_frame_has_a_close_button_except_while_installing() {
        for s in [opened(), installed(), failed("no")] {
            assert!(matches!(click(&s, corner())[..], [Message::Close]));
        }
        let clicked = click(&installing(), corner());
        assert!(
            matches!(clicked[..], [Message::Window(chrome::Op::Drag)]),
            "only the drag strip is there: {clicked:?}"
        );
    }

    #[test]
    fn each_stage_says_what_is_true() {
        let ask = seen(&opened());
        assert!(ask.says("Install Rustyard") && ask.says(ASK) && ask.says("Folder"));
        let folder = opened().paths.own_home.display().to_string();
        assert!(ask.says(&folder));
        let during = seen(&installing());
        assert!(during.says("Installing Rustyard") && during.says(&folder));
        let done = seen(&installed());
        assert!(done.says("Rustyard is installed") && done.says(DONE));
        let shut = seen(&not_opened("access denied"));
        assert!(shut.says(NOT_OPENED) && shut.says("access denied"));
        assert!(!shut.says(DONE));
        let failed = seen(&failed("the disk is full"));
        assert!(failed.says("Rustyard could not be installed") && failed.says("the disk is full"));
    }

    #[test]
    fn the_window_has_one_size_and_asks_before_it_closes() {
        let w = settings();
        assert_eq!(w.size, SIZE);
        assert!(!w.resizable && !w.decorations && !w.exit_on_close_request);
    }
}
