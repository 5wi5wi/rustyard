//! Oxidize, the walkthrough on first start: it finds the programs here that
//! have a Rust version, lets the user pick, installs them and shows what
//! changed. Every step can be skipped, and it can be run again later.

use super::apps::{clip, description, grid, seed};
use super::progress::sweep;
use super::*;
use iced::widget::{center, column, progress_bar};
use iced::{Color, Radians, Rotation};
use pixels::{Fall, Ink};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Welcome,
    Scan,
    Pick,
    Oxidizing,
    Done,
}

const STAGES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Act {
    Open,
    Start,
    /// Close it without installing anything.
    Skip,
    Toggle(String),
    Go,
    Finish,
}

#[derive(Debug, Clone)]
pub(super) struct Walk {
    pub stage: Stage,
    since: Instant,
    opened: Instant,
    /// Seconds into this stage, and since the walkthrough opened, as of the
    /// latest frame.
    t: f32,
    clock: f32,
    picks: BTreeSet<String>,
    installing: Vec<String>,
    notes: Vec<String>,
}

impl Walk {
    pub(super) fn new() -> Walk {
        let now = Instant::now();
        Walk {
            stage: Stage::Welcome,
            since: now,
            opened: now,
            t: 0.0,
            clock: 0.0,
            picks: BTreeSet::new(),
            installing: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Whether this stage has finished coming in, so only slow motion is
    /// left (the drifting sparks, the welcome glow) and a lower frame rate
    /// looks the same. The scan and the installs keep every frame.
    pub(super) fn settled(&self) -> bool {
        match self.stage {
            // The band rises by 1.2 s, the glow starts pulsing by 1.9 s.
            Stage::Welcome => self.t > 2.0 && self.clock > 1.3,
            Stage::Scan | Stage::Oxidizing => false,
            // Cards come in 0.06 s apart.
            Stage::Pick => self.t > 2.0,
            // The burst is gone by 2.65 s.
            Stage::Done => self.t > 2.8,
        }
    }

    pub(super) fn scanned(&self) -> bool {
        !matches!(self.stage, Stage::Welcome | Stage::Scan)
    }

    pub(super) fn way_out(&self) -> Act {
        match self.stage {
            Stage::Welcome | Stage::Scan | Stage::Pick => Act::Skip,
            Stage::Oxidizing | Stage::Done => Act::Finish,
        }
    }

    pub(super) fn note(&mut self, notes: &[String]) {
        if self.stage == Stage::Oxidizing {
            self.notes.extend_from_slice(notes);
        }
    }

    fn enter(&mut self, stage: Stage, now: Instant) {
        self.stage = stage;
        self.since = now;
        self.t = 0.0;
    }
}

/// How long each program found takes to come up on the scan, and the
/// longest the whole list may take.
const ROW_TIME: f32 = 0.32;
const SCAN_TIME: f32 = 6.0;

fn row_time(rows: usize) -> f32 {
    ROW_TIME.min(SCAN_TIME / rows.max(1) as f32)
}
const SCAN_ROWS: usize = 7;
const BAND_HEIGHT: f32 = 117.0;
const CARD_HEIGHT: f32 = 172.0;

fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// How far an entrance that starts `delay` seconds in and lasts `length`
/// has come at `t`, from 0 to 1.
fn rise(t: f32, delay: f32, length: f32) -> f32 {
    ease((t - delay) / length)
}

fn faded(c: Color, a: f32) -> Color {
    Color { a: c.a * a, ..c }
}

fn fading<'a>(s: impl text::IntoFragment<'a>, a: f32, tone: fn(&Theme) -> Color) -> text::Text<'a> {
    text(s).style(move |t: &Theme| text::Style {
        color: Some(faded(tone(t), a)),
    })
}

fn big<'a>(
    label: impl text::IntoFragment<'a>,
    font: iced::Font,
    side: u16,
    look: ButtonStyle,
) -> iced::widget::Button<'a, Message> {
    button(text(label).size(15).font(font).height(FILL).align_y(Alignment::Center))
        .height(46)
        .padding([0, side])
        .style(look)
}

/// Why some cards start ticked and the rest do not.
fn pick_lead(drop_ins: usize, similar: usize) -> String {
    let similar_part = match similar {
        1 => "The one below works differently, so it starts unticked.".to_string(),
        n => format!("The {n} below work differently, so they start unticked."),
    };
    match (drop_ins, similar) {
        (0, _) => "None of these answer to the old names, so they start unticked. Pick what you like.".into(),
        (1, 0) => "It answers to the old name, so nothing changes in how you work. It's ticked for you.".into(),
        (_, 0) => {
            "They all answer to the old names, so nothing changes in how you work. All are ticked for you.".into()
        }
        (1, _) => format!(
            "The drop-in is ticked: it answers to the old name, so nothing changes in how you work. {similar_part} Pick what you like."
        ),
        (n, _) => format!(
            "The {n} drop-ins are ticked: they answer to the old names, so nothing changes in how you work. {similar_part} Pick what you like."
        ),
    }
}

/// What someone might type for an old command, to show the new one answer.
fn example(old: &str) -> String {
    match old {
        "grep" => "grep -r TODO src".into(),
        "ls" => "ls -la".into(),
        "cat" => "cat README.md".into(),
        "find" => "find . -name '*.toml'".into(),
        "du" => "du -sh ~/Downloads".into(),
        "cd" => "cd projects".into(),
        "diff" => "diff old.txt new.txt".into(),
        "sed" => "sed 's/foo/bar/' notes.txt".into(),
        "vim" | "vi" | "nano" => format!("{old} notes.md"),
        other => other.to_string(),
    }
}

impl Rustyard {
    fn machine(&self) -> &'static str {
        match self.host.platform.os {
            Os::Macos => "Mac",
            Os::Windows => "PC",
            _ => "computer",
        }
    }

    /// Each program found, with the Rust app suggested for it here, if any.
    fn scan_rows(&self) -> Vec<(String, Option<&App>)> {
        let os = self.host.platform.os;
        self.found
            .iter()
            .flatten()
            .map(|f| {
                let app = f.alternatives.iter().find_map(|(id, ..)| {
                    self.index
                        .app(id)
                        .filter(|a| a.manifest.kind == Kind::Application && a.supports(os))
                });
                (f.incumbent.clone(), app)
            })
            .collect()
    }

    /// Apps the walkthrough offers: what they stand in for, the app, and
    /// whether it is a drop-in that can answer to the old names.
    fn candidates(&self) -> Vec<(String, &App, bool)> {
        self.swap_rows()
            .into_iter()
            .filter(|(_, app, ..)| self.receipt(app.id()).is_none())
            .map(|(old, app, rel, caveat)| (old, app, rel == Relation::Direct && !caveat))
            .collect()
    }

    pub(super) fn walk_update(&mut self, act: Act) -> Task<Message> {
        let now = Instant::now();
        match act {
            Act::Open => self.walk = Some(Walk::new()),
            Act::Start => {
                if let Some(w) = &mut self.walk {
                    w.enter(Stage::Scan, now);
                    self.found = None;
                    return Task::done(Message::Scan);
                }
            }
            Act::Toggle(id) => {
                if let Some(w) = &mut self.walk
                    && !w.picks.remove(&id)
                {
                    w.picks.insert(id);
                }
            }
            Act::Go => {
                let Some(picks) = self.walk.as_ref().map(|w| w.picks.clone()) else {
                    return Task::none();
                };
                let (drop_ins, others): (Vec<_>, Vec<_>) = self
                    .candidates()
                    .into_iter()
                    .filter(|(_, app, _)| picks.contains(app.id()))
                    .partition(|(.., drop_in)| *drop_in);
                let ids = |list: Vec<(String, &App, bool)>| -> Vec<String> {
                    list.into_iter().map(|(_, a, _)| a.id().to_string()).collect()
                };
                let (drop_ins, others) = (ids(drop_ins), ids(others));
                if let Some(w) = &mut self.walk {
                    w.installing = drop_ins.iter().chain(&others).cloned().collect();
                    w.enter(Stage::Oxidizing, now);
                }
                self.oxidize_seen();
                let replace = self.update(Message::Install(drop_ins, Intent::Replace));
                let copy = self.update(Message::Install(others, Intent::Copy));
                return Task::batch([replace, copy]);
            }
            Act::Skip | Act::Finish => {
                let rescan = self.walk.take().is_some_and(|w| w.scanned());
                if act == Act::Finish {
                    self.page = Page::Discover;
                    self.detail = None;
                }
                self.oxidize_seen();
                if rescan {
                    return Task::done(Message::Scan);
                }
            }
        }
        Task::none()
    }

    fn oxidize_seen(&mut self) {
        if !self.config.oxidize_seen {
            self.config.oxidize_seen = true;
            self.save_config();
        }
    }

    /// Moves the walkthrough on by the clock: past the scan once every
    /// program has come up, past the installs once they have ended.
    pub(super) fn walk_tick(&mut self) {
        let now = self.now;
        let Some(w) = &self.walk else { return };
        let t = now.saturating_duration_since(w.since).as_secs_f32();
        let next = match w.stage {
            Stage::Scan => self
                .found
                .as_ref()
                .filter(|_| {
                    let n = self.scan_rows().len();
                    t > row_time(n) * n as f32 + 1.4
                })
                .map(|_| Stage::Pick),
            Stage::Oxidizing => (t > 1.0
                && self.dialog.is_none()
                && self.waiting.is_empty()
                && w.installing.iter().all(|id| !self.busy.contains_key(id)))
            .then_some(Stage::Done),
            _ => None,
        };
        let picks: Option<BTreeSet<String>> = (next == Some(Stage::Pick)).then(|| {
            self.candidates()
                .into_iter()
                .filter(|(.., drop_in)| *drop_in)
                .map(|(_, a, _)| a.id().to_string())
                .collect()
        });
        let Some(w) = &mut self.walk else { return };
        w.t = t;
        w.clock = now.saturating_duration_since(w.opened).as_secs_f32();
        if let Some(stage) = next {
            w.enter(stage, now);
        }
        if let Some(p) = picks {
            w.picks = p;
        }
    }

    /// The scan finished: its programs come up one by one from now on.
    pub(super) fn walk_scanned(&mut self) {
        if let Some(w) = &mut self.walk
            && w.stage == Stage::Scan
        {
            w.since = Instant::now();
            w.t = 0.0;
        }
    }

    pub(super) fn walk_view<'a>(&'a self, w: &'a Walk) -> Element<'a, Message> {
        let body = match w.stage {
            Stage::Welcome => self.walk_welcome(w),
            Stage::Scan => self.walk_scan(w),
            Stage::Pick => self.walk_pick(w),
            Stage::Oxidizing => self.walk_oxidizing(w),
            Stage::Done => self.walk_done(w),
        };
        let at = w.stage as usize;
        let mut dots = row![].spacing(6).align_y(Alignment::Center);
        for i in 0..STAGES {
            dots = dots.push(
                container(Space::new())
                    .width(if i == at { 22 } else { 8 })
                    .height(8)
                    .style(style::dot(i <= at)),
            );
        }
        let leave = match w.stage {
            Stage::Welcome | Stage::Scan | Stage::Pick => Some("Skip, just browse"),
            Stage::Oxidizing => Some("Continue in the background"),
            Stage::Done => None,
        };
        let skip = leave.map(|label| {
            button(text(label).size(13.5))
                .padding([6, 12])
                .style(style::quiet)
                .on_press(Message::Onboard(w.way_out()))
        });
        let top = stack![
            container(dots).center_x(FILL).height(36).align_y(Alignment::Center),
            container(skip)
                .width(FILL)
                .height(36)
                .align_x(Alignment::End)
                .align_y(Alignment::Center),
        ];
        let sunk = match w.stage {
            Stage::Welcome => BAND_HEIGHT * (1.0 - rise(w.clock, 0.2, 1.0)),
            Stage::Scan => 70.0 * rise(w.t, 0.0, 0.7),
            _ => 70.0,
        };
        let band = container(pixels::yard(3.0).sunk(sunk))
            .width(FILL)
            .height(BAND_HEIGHT)
            .clip(true);
        let page = column![
            chrome::strip(true),
            container(top).padding([4, 28]),
            container(container(body).max_width(920)).center(FILL).padding([0, 32]),
            band,
        ];
        let confetti = (w.stage == Stage::Done).then(|| pixels::sparks(w.t, Fall::Burst));
        stack![
            container(Space::new()).width(FILL).height(FILL).style(style::hero),
            pixels::sparks(w.clock, Fall::Drift),
            page,
            confetti,
        ]
        .width(FILL)
        .height(FILL)
        .into()
    }

    fn walk_welcome<'a>(&'a self, w: &'a Walk) -> Element<'a, Message> {
        let t = w.t;
        let spin = rise(t, 0.1, 1.2);
        let gear = img::Image::new(RUST_LOGO.clone())
            .width(120)
            .height(120)
            .rotation(Rotation::Floating(Radians((-200.0f32).to_radians() * (1.0 - spin))))
            .scale(0.4 + 0.6 * spin)
            .opacity(spin);
        let pulse = rise(t, 1.1, 0.8) * (0.75 + 0.25 * (t * 2.2).sin());
        let glow = container(Space::new()).width(150).height(150).style(style::glow(pulse));
        let mark = container(stack![center(glow), center(gear)]).width(180).height(180);

        let theme = self.theme();
        let words = rise(t, 0.5, 0.7);
        let headline = rich_text![
            span::<(), _>("Let’s ").color(faded(style::heading(&theme), words)),
            span("oxidize").color(faded(style::ORANGE, words)),
            span(format!(" this {}.", self.machine())).color(faded(style::heading(&theme), words)),
        ]
        .size(46)
        .font(style::SEMIBOLD)
        .line_height(1.1)
        .align_x(Alignment::Center);
        let lead = fading(
            "Rustyard finds faster, safer Rust versions of the programs you already use, \
             and swaps them in for you. Takes about 20 seconds. Nothing changes until you say so.",
            rise(t, 0.8, 0.7),
            style::muted,
        )
        .size(17)
        .line_height(1.5)
        .align_x(Alignment::Center);
        let buttons: Element<'_, Message> = if t > 1.0 {
            row![
                big("Not now", style::MEDIUM, 22, style::secondary).on_press(Message::Onboard(Act::Skip)),
                big("Start", style::SEMIBOLD, 34, style::primary).on_press(Message::Onboard(Act::Start)),
            ]
            .spacing(12)
            .into()
        } else {
            Space::new().height(46).into()
        };
        column![
            mark,
            headline,
            container(lead).max_width(560),
            Space::new().height(8),
            buttons
        ]
        .spacing(18)
        .align_x(Alignment::Center)
        .into()
    }

    fn walk_scan<'a>(&'a self, w: &'a Walk) -> Element<'a, Message> {
        let rows = self.scan_rows();
        let scanned = self.found.is_some();
        let shown = if scanned {
            ((w.t / row_time(rows.len())) as usize + 1).min(rows.len())
        } else {
            0
        };
        let hits = rows[..shown].iter().filter(|(_, app)| app.is_some()).count();
        let finished = scanned && shown == rows.len();
        let bar: Element<'_, Message> = if scanned {
            let share = if rows.is_empty() {
                1.0
            } else {
                shown as f32 / rows.len() as f32
            };
            progress_bar(0.0..=1.0, share).girth(6).style(style::gauge).into()
        } else {
            sweep((w.t * 0.8).fract())
        };
        let head = column![
            row![
                text(if finished { "Done looking." } else { "Looking around…" })
                    .size(34)
                    .font(style::SEMIBOLD)
                    .width(FILL),
                rich_text![
                    span::<(), _>(hits.to_string())
                        .color(style::ORANGE)
                        .font(style::SEMIBOLD)
                        .size(30),
                    span("  found").size(15),
                ]
                .style(|t: &Theme| text::Style {
                    color: Some(style::muted(t)),
                }),
            ]
            .align_y(Alignment::Center),
            muted("Reading program names only. Nothing leaves this computer.").size(15),
            container(bar).padding([8, 0]),
        ]
        .spacing(8);
        let mut list = column![].spacing(8);
        let first = shown.saturating_sub(SCAN_ROWS);
        for (k, (old, app)) in rows.iter().enumerate().take(shown).skip(first) {
            let age = w.t - k as f32 * row_time(rows.len());
            let line: Element<'_, Message> = match app {
                Some(app) => {
                    let icon: Element<'_, Message> = if age > 0.25 {
                        self.framed(app.id(), &app.manifest.name, 30.0)
                    } else {
                        Space::new().width(30).height(30).into()
                    };
                    let content = row![
                        text(old.clone()).size(15).font(style::MONO).width(170),
                        faint("\u{2192}").size(15),
                        icon,
                        text(app.manifest.name.clone()).size(16).font(style::SEMIBOLD),
                        Space::new().width(FILL),
                        faint(capitalize(app.manifest.category.as_deref().unwrap_or("app"))).size(13),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center);
                    let sweep_strength = 0.06 + 0.9 * (1.0 - rise(age, 0.0, 0.8));
                    container(stack![
                        container(content).padding([12, 16]),
                        pixels::dissolve(Ink::for_category(app.manifest.category.as_deref()), seed(app.id()))
                            .corner(12.0)
                            .on_paper()
                            .strength(sweep_strength),
                    ])
                    .width(FILL)
                    .clip(true)
                    .style(style::card)
                    .into()
                }
                None => container(
                    row![
                        rich_text![span::<(), _>(old.clone()).strikethrough(true)]
                            .size(15)
                            .font(style::MONO)
                            .width(170)
                            .style(|t: &Theme| text::Style {
                                color: Some(style::faint(t)),
                            }),
                        faint(format!("no Rust version for {} yet", self.host.platform.os.label())).size(13),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding([10, 16])
                .into(),
            };
            list = list.push(line);
        }
        if finished && rows.is_empty() {
            list = list.push(muted("None of the programs Rustyard knows about are on this computer.").size(15));
        }
        column![head, container(list).height(420)].spacing(18).into()
    }

    fn walk_pick<'a>(&'a self, w: &'a Walk) -> Element<'a, Message> {
        let cands = self.candidates();
        if cands.is_empty() {
            return column![
                text("Nothing to swap right now.").size(34).font(style::SEMIBOLD),
                muted(format!(
                    "What Rustyard found here is already Rust, or has no Rust version for this {} yet. \
                     The marketplace has {} more apps to look through.",
                    self.machine(),
                    self.index.apps.len()
                ))
                .size(16)
                .align_x(Alignment::Center),
                big("Explore the marketplace", style::SEMIBOLD, 26, style::primary)
                    .on_press(Message::Onboard(Act::Finish)),
            ]
            .spacing(18)
            .align_x(Alignment::Center)
            .into();
        }
        let theme = self.theme();
        let title = rich_text![
            span::<(), _>("Found ").color(style::heading(&theme)),
            span(cands.len().to_string()).color(style::ORANGE),
            span(" to try.").color(style::heading(&theme)),
        ]
        .size(34)
        .font(style::SEMIBOLD);
        let (drop_ins, similar): (Vec<_>, Vec<_>) = cands.iter().partition(|(.., d)| *d);
        let lead = muted(pick_lead(drop_ins.len(), similar.len())).size(15);
        let mut k = 0;
        let mut card = |(old, app, _): &(String, &'a App, bool)| -> Element<'a, Message> {
            k += 1;
            if w.t < k as f32 * 0.06 {
                return Space::new().width(FILL).height(CARD_HEIGHT).into();
            }
            let on = w.picks.contains(app.id());
            let tick = container(if on {
                text("✓").size(13).font(style::SEMIBOLD)
            } else {
                text("")
            })
            .width(24)
            .height(24)
            .center_x(24)
            .center_y(24)
            .style(style::check(on));
            button(
                column![
                    row![
                        self.framed(app.id(), &app.manifest.name, 44.0),
                        Space::new().width(FILL),
                        tick
                    ]
                    .align_y(Alignment::Start),
                    column![
                        text(app.manifest.name.clone()).size(17).font(style::SEMIBOLD),
                        faint(clip(&format!("for {old}"), 34)).size(13).font(style::MONO),
                    ]
                    .spacing(2),
                    container(description(app.description(), 13.0, text::LineHeight::default())).height(34),
                ]
                .spacing(10),
            )
            .width(FILL)
            .height(CARD_HEIGHT)
            .padding(16)
            .style(style::pick_card(on))
            .on_press(Message::Onboard(Act::Toggle(app.id().to_string())))
            .into()
        };
        let mut groups = column![].spacing(22);
        if !drop_ins.is_empty() {
            let cards = drop_ins.iter().map(|c| card(c)).collect();
            groups = groups.push(
                column![
                    rich_text![
                        span::<(), _>(format!("Drop-ins ({})", drop_ins.len())).font(style::SEMIBOLD),
                        span("  ·  same commands, nothing to learn"),
                    ]
                    .size(15),
                    grid(cards, 3)
                ]
                .spacing(10),
            );
        }
        if !similar.is_empty() {
            let cards = similar.iter().map(|c| card(c)).collect();
            groups = groups.push(
                column![
                    rich_text![
                        span::<(), _>(format!("Similar ({})", similar.len())).font(style::SEMIBOLD),
                        span("  ·  new ways to work, next to what you have"),
                    ]
                    .size(15),
                    grid(cards, 3)
                ]
                .spacing(10),
            );
        }
        let n = w.picks.len();
        let go = big(
            match n {
                0 => "Pick something to oxidize".to_string(),
                1 => "Oxidize 1 app".to_string(),
                n => format!("Oxidize {n} apps"),
            },
            style::SEMIBOLD,
            26,
            style::primary,
        )
        .on_press_maybe((n > 0).then_some(Message::Onboard(Act::Go)));
        let foot = row![
            faint("The old programs stay installed. Every swap can be undone in My apps.")
                .size(13)
                .width(FILL),
            big("Skip", style::MEDIUM, 22, style::secondary).on_press(Message::Onboard(Act::Skip)),
            go,
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        column![
            column![title, lead].spacing(6),
            scrolled(container(groups).padding(iced::Padding {
                right: 16.0,
                ..iced::Padding::ZERO
            }))
            .height(Length::Fixed(400.0)),
            foot
        ]
        .spacing(18)
        .into()
    }

    fn walk_oxidizing<'a>(&'a self, w: &'a Walk) -> Element<'a, Message> {
        let theme = self.theme();
        let busy = w.installing.iter().any(|id| self.busy.contains_key(id));
        let mut rows = column![].spacing(10);
        for id in &w.installing {
            let Some(app) = self.index.app(id) else { continue };
            let done = !self.busy.contains_key(id) && self.receipt(id).is_some();
            let failed = !self.busy.contains_key(id) && self.receipt(id).is_none() && w.t > 1.0;
            let old = self.old_names(id).join(", ");
            let old: Element<'_, Message> = if old.is_empty() {
                faint("new").size(14).font(style::MONO).width(150).into()
            } else {
                rich_text![span::<(), _>(old).strikethrough(done).color(if done {
                    style::ORANGE
                } else {
                    style::muted(&theme)
                })]
                .size(14)
                .font(style::MONO)
                .width(150)
                .into()
            };
            let state: Element<'_, Message> = if done {
                container(text("✓ Ready").size(13).font(style::SEMIBOLD))
                    .padding([4, 10])
                    .style(style::tint(Tone::Patina))
                    .into()
            } else if failed {
                container(text("Not installed").size(13))
                    .padding([4, 10])
                    .style(style::tint(Tone::Warn))
                    .into()
            } else {
                let share = match self.progress.get(id) {
                    Some(Progress::Download { done, total }) if *total > 0 => Some(0.8 * *done as f32 / *total as f32),
                    Some(Progress::Verify | Progress::Extract | Progress::Install) => Some(0.9),
                    _ => None,
                };
                let bar = match share {
                    Some(s) => progress_bar(0.0..=1.0, s).girth(6).style(style::gauge).into(),
                    None => sweep((w.clock * 0.7).fract()),
                };
                container(bar).width(160).into()
            };
            let line = row![
                old,
                faint("\u{2192}").size(14),
                self.framed(id, &app.manifest.name, 32.0),
                text(app.manifest.name.clone())
                    .size(16)
                    .font(style::SEMIBOLD)
                    .width(FILL),
                container(state).width(160).align_x(Alignment::End),
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            let strength = if done { 0.5 } else { 0.08 };
            rows = rows.push(
                container(stack![
                    container(line).padding([12, 16]),
                    pixels::dissolve(Ink::for_category(app.manifest.category.as_deref()), seed(id))
                        .corner(12.0)
                        .on_paper()
                        .strength(strength)
                ])
                .width(FILL)
                .clip(true)
                .style(style::card),
            );
        }
        column![
            column![
                text(if busy { "Oxidizing…" } else { "Wrapping up…" })
                    .size(34)
                    .font(style::SEMIBOLD),
                muted("Downloading, checking and swapping in. You can keep working meanwhile.").size(15),
            ]
            .spacing(6),
            scrolled(rows).height(Length::Fixed(420.0)),
        ]
        .spacing(20)
        .into()
    }

    fn swapped(&self, w: &Walk) -> Vec<(&Receipt, Vec<&str>)> {
        if !w.notes.is_empty() {
            return Vec::new();
        }
        w.installing
            .iter()
            .filter_map(|id| self.receipt(id))
            .map(|r| (r, actions::redirected(r)))
            .filter(|(_, names)| !names.is_empty())
            .collect()
    }

    fn walk_done<'a>(&'a self, w: &'a Walk) -> Element<'a, Message> {
        let t = w.t;
        let theme = self.theme();
        let swapped = self.swapped(w);
        let installed = w.installing.iter().filter(|id| self.receipt(id).is_some()).count();
        let pop = rise(t, 0.0, 0.5);
        let tick = container(text("✓").size(30.0 + 10.0 * pop).font(style::SEMIBOLD))
            .width(76)
            .height(76)
            .center_x(76)
            .center_y(76)
            .style(style::check(true));
        let words = rise(t, 0.2, 0.6);
        let headline = if swapped.is_empty() {
            rich_text![
                span::<(), _>(match installed {
                    0 => "Nothing was installed this time.".to_string(),
                    1 => "1 new app is ready.".to_string(),
                    n => format!("{n} new apps are ready."),
                })
                .color(faded(style::heading(&theme), words)),
            ]
        } else {
            rich_text![
                span::<(), _>(format!("Your {} is ", self.machine())).color(faded(style::heading(&theme), words)),
                span("oxidized").color(faded(style::ORANGE, words)),
                span(".").color(faded(style::heading(&theme), words)),
            ]
        }
        .size(42)
        .font(style::SEMIBOLD)
        .align_x(Alignment::Center);
        let lead = fading(
            if swapped.is_empty() {
                "Find them in My apps, ready to open, update or uninstall."
            } else {
                "Type the old names as usual: the Rust versions answer. The old programs are still there, \
                 and every swap can be undone in My apps."
            },
            rise(t, 0.5, 0.6),
            style::muted,
        )
        .size(16)
        .line_height(1.5)
        .align_x(Alignment::Center);

        let mut lines: Vec<(String, String)> = Vec::new();
        for (r, olds) in &swapped {
            if let Some(old) = olds.first() {
                lines.push((example(old), format!("# now runs {}", r.name)));
            }
        }
        lines.truncate(4);
        let terminal: Option<Element<'_, Message>> = (!lines.is_empty()).then(|| {
            let mut typed = ((t - 1.0).max(0.0) * 26.0) as usize;
            let mut shell = column![].spacing(6);
            for (cmd, note) in &lines {
                if typed == 0 {
                    break;
                }
                let n = typed.min(cmd.chars().count());
                typed -= n;
                let whole = n == cmd.chars().count();
                let mut line = rich_text![
                    span::<(), _>("$ ").color(style::ORANGE),
                    span(cmd.chars().take(n).collect::<String>()),
                ]
                .size(14)
                .font(style::MONO);
                if whole {
                    line = rich_text![
                        span::<(), _>("$ ").color(style::ORANGE),
                        span(cmd.clone()),
                        span(format!("   {note}")).color(iced::color!(0x8a8178)),
                    ]
                    .size(14)
                    .font(style::MONO);
                }
                shell = shell.push(line);
                typed = typed.saturating_sub(8);
            }
            container(shell)
                .padding([16, 20])
                .width(Length::Fixed(520.0))
                .height(Length::Fixed(28.0 * lines.len() as f32 + 36.0))
                .style(style::terminal)
                .into()
        });
        let explore: Element<'_, Message> = if t > 0.8 {
            big("Explore the marketplace", style::SEMIBOLD, 28, style::primary)
                .on_press(Message::Onboard(Act::Finish))
                .into()
        } else {
            Space::new().height(46).into()
        };
        let notes = (!w.notes.is_empty()).then(|| {
            container(Column::with_children(w.notes.iter().map(|n| dialog::warn(n.as_str()).into())).spacing(6))
                .max_width(560)
        });
        column![tick, headline, container(lead).max_width(560), notes, terminal, explore]
            .spacing(18)
            .align_x(Alignment::Center)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrances_start_late_and_settle() {
        assert_eq!(rise(0.0, 0.5, 1.0), 0.0);
        assert!(rise(1.0, 0.5, 1.0) > 0.5);
        assert_eq!(rise(9.0, 0.5, 1.0), 1.0);
    }

    #[test]
    fn pick_lead_says_which_cards_start_ticked() {
        assert_eq!(
            pick_lead(8, 38),
            "The 8 drop-ins are ticked: they answer to the old names, so nothing changes in how you work. \
             The 38 below work differently, so they start unticked. Pick what you like."
        );
        assert!(pick_lead(1, 1).starts_with("The drop-in is ticked: it answers to the old name,"));
        assert!(pick_lead(1, 1).contains("The one below works differently, so it starts unticked."));
        assert!(pick_lead(3, 0).ends_with("All are ticked for you."));
        assert!(pick_lead(0, 5).starts_with("None of these answer"));
    }

    #[test]
    fn old_commands_get_an_example_to_type() {
        assert_eq!(example("grep"), "grep -r TODO src");
        assert_eq!(example("htop"), "htop");
    }

    #[test]
    fn the_end_claims_only_names_that_open_the_new_app() {
        let dir = std::env::temp_dir().join(format!("rustyard-gui-walk-done-{}", std::process::id()));
        let mut app = Rustyard::boot_in(Paths::under(dir)).0;
        let receipt = |id: &str, command: &str, mode| Receipt {
            id: id.into(),
            name: id.into(),
            version: "1".into(),
            method: Method::Managed {
                format: rustyard_core::assets::Format::Zip,
            },
            source: String::new(),
            verification: Verification::PublisherChecksum,
            installed_at: 0,
            files: Vec::new(),
            executables: Vec::new(),
            launch: None,
            gui: false,
            replaces: vec![replace::Takeover {
                command: command.into(),
                mode,
                program: id.into(),
            }],
            copies: Default::default(),
            sha256: None,
        };
        app.receipts = vec![
            receipt("eza", "ls", NameMode::Redirect),
            receipt("bat", "cat", NameMode::Retire),
        ];
        let mut walk = Walk::new();
        walk.installing = vec!["eza".into(), "bat".into()];
        walk.enter(Stage::Oxidizing, Instant::now());
        let names = |app: &Rustyard, w: &Walk| -> Vec<String> {
            app.swapped(w)
                .into_iter()
                .flat_map(|(_, n)| n)
                .map(str::to_string)
                .collect()
        };
        assert_eq!(names(&app, &walk), ["ls"]);
        walk.note(&["PowerShell blocks profile scripts here.".into()]);
        assert!(names(&app, &walk).is_empty(), "blocked shells open nothing new");
        walk.enter(Stage::Done, Instant::now());
        let _ = app.walk_view(&walk);
    }
}
