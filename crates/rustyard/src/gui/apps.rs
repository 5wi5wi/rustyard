use super::*;
use iced::widget::column;
use pixels::Ink;
use rustyard_core::compat::Outcome;

/// A button of an app's page, as wide as its label.
fn wide<'a>(label: impl text::IntoFragment<'a>, style: ButtonStyle) -> iced::widget::Button<'a, Message> {
    button(
        text(label)
            .size(14.5)
            .font(style::SEMIBOLD)
            .height(FILL)
            .align_y(Alignment::Center),
    )
    .height(42)
    .padding([0, 20])
    .style(style::round(style))
}

/// A card of the catalog is as tall as the website's with three lines of
/// description; the name and what it replaces get a line each.
const CARD_HEIGHT: f32 = 272.0;
const CARD_MIN: f32 = 280.0;
const GAP: f32 = 18.0;
/// The size and line height of the name and, where it fits, the "for X." line.
const HEADING_SIZE: f32 = 21.0;
const HEADING_LINE: f32 = 1.2;

/// `s` cut to `n` characters, with an ellipsis where it was cut.
pub(super) fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    s.chars()
        .take(n.saturating_sub(1))
        .collect::<String>()
        .trim_end()
        .to_string()
        + "…"
}

/// How wide `s` is drawn as a heading of a card, on one line.
fn heading_width(s: &str) -> f32 {
    use iced::advanced::text::{Alignment, Paragraph, Renderer, Text};
    <iced::Renderer as Renderer>::Paragraph::with_text(Text {
        content: s,
        bounds: iced::Size::INFINITE,
        size: HEADING_SIZE.into(),
        line_height: HEADING_LINE.into(),
        font: style::SEMIBOLD,
        align_x: Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::None,
    })
    .min_width()
}

/// `s` as a heading of a card, cut with an ellipsis where it is wider than
/// `room`.
fn fit_line(s: &str, room: f32) -> String {
    let whole = heading_width(s);
    if whole <= room {
        return s.to_string();
    }
    let fits = |n: usize| heading_width(&clip(s, n)) <= room;
    let most = s.chars().count().saturating_sub(1);
    // Guess from the average letter, then step to the exact length.
    let mut n = ((most as f32 * room / whole) as usize).clamp(1, most.max(1));
    while n > 1 && !fits(n) {
        n -= 1;
    }
    while n < most && fits(n + 1) {
        n += 1;
    }
    clip(s, n)
}

/// The smallest a card's "for X." line gets. A name as wide as the whole line
/// then still fits beside its [`fit_box`].
const FOR_SIZE_MIN: f32 = 14.0;

/// The line of a card on the programs `old` it is for, and its text size:
/// smaller where the first one would be cut, as that is what people look for.
fn for_line(old: &str, room: f32) -> (String, f32) {
    let first = old.split(", ").next().unwrap_or(old);
    let one = first == old;
    let must = format!("for {first}{}", if one { "" } else { "…" });
    let size = (HEADING_SIZE * room / heading_width(&must))
        .floor()
        .clamp(FOR_SIZE_MIN, HEADING_SIZE);
    // Text is as much narrower as it is smaller.
    let room = room * HEADING_SIZE / size;
    let whole = format!("for {old}.");
    // The full stop is the first to go.
    let line = if one && heading_width(&whole) > room {
        must
    } else {
        whole
    };
    (fit_line(&line, room), size)
}

/// How strongly a card's pixel top shows: five steps by how much of the
/// app's code is Rust, as on the website.
fn rust_shade(percent: u8) -> f32 {
    match registry::rust_step(percent) {
        5 => 0.6,
        4 => 0.46,
        3 => 0.34,
        2 => 0.24,
        _ => 0.15,
    }
}

/// Cards in rows of `cols`, the last row filled out so every card keeps
/// its width.
pub(super) fn grid<'a>(cards: Vec<Element<'a, Message>>, cols: usize) -> Element<'a, Message> {
    let mut out = column![].spacing(GAP);
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut r = row![].spacing(GAP);
        for _ in 0..cols {
            r = r.push(cards.next().unwrap_or_else(|| Space::new().width(FILL).into()));
        }
        out = out.push(r);
    }
    out.into()
}

/// Room kept for a [`fit_box`] and the space before it on a card's line:
/// "Partial" takes 70.1, the space 8.
const FIT_WIDTH: f32 = 78.5;

/// "Direct" or "Partial" in an outlined box, as on a card of the website.
fn fit_box<'a>(rel: Relation) -> Element<'a, Message> {
    container(fit(rel))
        .height(26)
        .padding([0, 9])
        .center_y(26)
        .style(style::fit)
        .into()
}

/// A fact about an app in a small box: its kind, its category.
fn chip<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([2, 8]).style(style::chip).into()
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A stable number for an app, so its art looks the same every time.
pub(super) fn seed(id: &str) -> u32 {
    id.bytes()
        .fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619))
}

fn empty_search<'a>(query: &str) -> Element<'a, Message> {
    muted(format!(
        "Nothing found for “{}”. Try what the software does, like “search” or “terminal”, or a program you use now.",
        query.trim()
    ))
    .size(14)
    .into()
}

impl Rustyard {
    /// The single Install / Update / Open control for an application.
    pub(super) fn action<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let id = app.id().to_string();
        if self.busy.contains_key(app.id()) {
            return self.busy_pill(app.id(), 84.0, 30.0);
        }
        if app.manifest.kind != Kind::Application {
            return badge(app.manifest.kind.label(), Tone::Neutral);
        }
        if self.receipt(&id).is_some() {
            if self.updates().iter().any(|u| u.id == id) {
                return small("Update", style::primary)
                    .width(84)
                    .on_press(Message::Install(vec![id], Intent::Update))
                    .into();
            }
            return small("Open", style::secondary)
                .width(84)
                .on_press(Message::Launch(id))
                .into();
        }
        let available = app.supports(self.host.platform.os) || matches!(self.plans.get(&id), Some(Ok(_)));
        if !available {
            return faint(format!("Not for {}", self.host.platform.os.label()))
                .size(12)
                .into();
        }
        small("Install", style::secondary)
            .width(84)
            .on_press(Message::Install(vec![id], Intent::Copy))
            .into()
    }

    /// How many cards fit across the page, and how wide each is.
    pub(super) fn columns(&self) -> (usize, f32) {
        let page = self.page_width();
        let cols = (((page + GAP) / (CARD_MIN + GAP)) as usize).clamp(1, 3);
        (cols, (page - GAP * (cols - 1) as f32) / cols as f32)
    }

    /// An app on Discover, as a card of the website's catalog: the pixel
    /// dissolve along the top, as strong as the app is Rust, the logo, the
    /// name, what it is for and how closely it replaces that, then its
    /// stars, its share of Rust and its one action.
    pub(super) fn card<'a>(
        &'a self,
        app: &'a App,
        replaces: Option<(String, Relation)>,
        width: f32,
    ) -> Element<'a, Message> {
        let (old, rel) = replaces.unwrap_or_else(|| {
            let alts = &app.manifest.alternatives_to;
            let names: Vec<&str> = alts.iter().map(|a| self.index.incumbent_name(a.name())).collect();
            (names.join(", "), app.manifest.overall_relation())
        });
        let line = width - 44.0;
        // About how many characters of the name fit.
        let big = (line / 12.2) as usize;
        let about = (3.0 * line / 8.2) as usize;

        let mut marks = column![].spacing(6).align_x(Alignment::End);
        if app.unofficial().is_some() {
            marks = marks.push(pill("Unofficial", Tone::Warn));
        }
        if app.partial_rust() {
            marks = marks.push(partly_rust(app));
        }
        if app.new_project() {
            marks = marks.push(pill("New project", Tone::Warn));
        }
        let heading = |s: String, faint: bool| {
            text(s)
                .size(HEADING_SIZE)
                .font(style::SEMIBOLD)
                .line_height(HEADING_LINE)
                .wrapping(text::Wrapping::None)
                .style(move |t: &Theme| text::Style {
                    color: Some(if faint { style::faint(t) } else { style::heading(t) }),
                })
        };
        let mut what = column![heading(clip(&app.manifest.name, big), false)];
        if !old.is_empty() {
            let (what_for, size) = for_line(&old, line - FIT_WIDTH);
            what = what.push(
                row![heading(what_for, true).size(size), fit_box(rel)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
        }
        let theme = self.theme();
        let mut meta = row![
            rich_text![
                span::<(), _>("★ ").color(style::ORANGE),
                span(short_number(app.meta.stars)).color(style::muted(&theme))
            ]
            .size(13.5)
        ]
        .spacing(16)
        .align_y(Alignment::Center);
        if app.meta.rust_percent > 0 {
            meta = meta.push(muted(format!("{}% Rust", app.meta.rust_percent)).size(13.5));
        }
        meta = meta.push(Space::new().width(FILL)).push(self.action(app));
        let body = column![
            row![
                self.framed(app.id(), &app.manifest.name, 46.0),
                Space::new().width(FILL),
                marks
            ]
            .align_y(Alignment::Start),
            what,
            container(muted(clip(app.description(), about)).size(14.5))
                .height(FILL)
                .clip(true),
            soft_line(),
            meta.height(30),
        ]
        .spacing(12);
        let art = pixels::dissolve(Ink::Orange, seed(app.id()))
            .cell(6.0)
            .corner(style::CARD_RADIUS)
            .on_paper()
            .strength(rust_shade(app.meta.rust_percent));
        button(
            container(stack![
                container(body)
                    .padding(iced::Padding {
                        top: 34.0,
                        right: 22.0,
                        bottom: 18.0,
                        left: 22.0,
                    })
                    .height(FILL),
                art,
            ])
            .clip(true),
        )
        .width(FILL)
        .height(CARD_HEIGHT)
        .padding(0)
        .style(style::swap)
        .on_press(Message::Open(app.id().to_string()))
        .into()
    }

    pub(super) fn stars<'a>(&self, n: u64) -> Element<'a, Message> {
        let theme = self.theme();
        rich_text![
            span::<(), _>("★ ").color(style::ORANGE),
            span(short_number(n)).color(style::muted(&theme))
        ]
        .size(12.5)
        .into()
    }

    /// The app suggested for each program found here: its first alternative
    /// that runs on this system.
    pub(super) fn suggested(&self) -> Vec<(&App, Listed<'_>)> {
        let os = self.host.platform.os;
        let fits = |app: &&App| app.manifest.kind == Kind::Application && app.supports(os);
        self.found
            .iter()
            .flatten()
            .filter_map(|f| {
                f.alternatives.iter().find_map(|(id, rel, note)| {
                    let app = self.index.app(id).filter(fits)?;
                    Some((app, (f, *rel, note.as_deref())))
                })
            })
            .collect()
    }

    /// One row per suggested app, however many of the tools here it is
    /// suggested for (ripgrep for grep, ag and ack): those tools, how it
    /// relates to them, and whether any comes with a caveat.
    pub(super) fn swap_rows(&self) -> Vec<(String, &App, Relation, bool)> {
        let mut apps: Vec<(&App, Vec<Listed>)> = Vec::new();
        for (app, listed) in self.suggested() {
            match apps.iter_mut().find(|(a, _)| a.id() == app.id()) {
                Some((_, all)) => all.push(listed),
                None => apps.push((app, vec![listed])),
            }
        }
        apps.into_iter()
            .map(|(app, all)| {
                let (rel, old) = stands_in(all);
                let names: Vec<&str> = old.iter().map(|(f, ..)| f.incumbent.as_str()).collect();
                let caveat = old.iter().any(|(.., note)| note.is_some());
                (names.join(", "), app, rel, caveat)
            })
            .collect()
    }

    /// The apps "Replace all" installs: plain direct replacements only.
    pub(super) fn replace_all(&self, rows: &[(String, &App, Relation, bool)]) -> Vec<String> {
        let todo = rows
            .iter()
            // Partial ones, and those with a caveat, deserve a look one by one.
            .filter(|(_, a, rel, caveat)| *rel == Relation::Direct && !caveat && self.replaceable(a))
            // A row covers what its app was suggested for; the names it takes
            // over can belong to other programs.
            .filter(|(_, a, ..)| self.standing(a.id()) == (Relation::Direct, None))
            .map(|(_, a, ..)| a.id().to_string())
            .filter(|id| self.receipt(id).is_none() && !self.busy.contains_key(id.as_str()));
        // eza and lsd both stand in for ls: the first keeps it, and the other
        // is left for the user to replace or install on its own.
        takeover::one_owner(todo.map(|id| {
            let names = self.old_names(&id);
            (id, names)
        }))
    }

    /// Featured swaps: what people replace most, each a shortcut to the
    /// alternative's page, with the website's pixel dissolve along the top.
    pub(super) fn swaps(&self) -> Element<'_, Message> {
        let mut r = row![].spacing(12);
        for id in FEATURED {
            let Some(inc) = self.index.incumbent(id) else { continue };
            let Some((app, rel, _)) = self
                .index
                .alternatives_for(inc)
                .into_iter()
                .find(|(a, ..)| !a.partial_rust())
            else {
                continue;
            };
            let ink = Ink::for_category(app.manifest.category.as_deref());
            let body = column![
                rich_text![span::<(), _>(inc.name.clone()).strikethrough(true)]
                    .size(13)
                    .style(|t: &Theme| text::Style {
                        color: Some(style::faint(t)),
                    }),
                text(app.manifest.name.clone()).size(20).font(style::SEMIBOLD),
                relation(rel),
            ]
            .spacing(6);
            let card = column![
                pixels::dissolve(ink, seed(app.id()))
                    .corner(style::CARD_RADIUS)
                    .on_paper(),
                container(body).padding(iced::Padding {
                    top: 10.0,
                    right: 18.0,
                    bottom: 18.0,
                    left: 18.0,
                }),
            ];
            r = r.push(
                button(card)
                    .width(FILL)
                    .padding(0)
                    .style(style::swap)
                    .on_press(Message::Open(app.id().to_string())),
            );
        }
        r.into()
    }

    /// Whether Discover lists `app` under the category picked.
    pub(super) fn in_category(&self, app: &App) -> bool {
        self.category
            .as_deref()
            .is_none_or(|c| app.manifest.category.as_deref() == Some(c))
    }

    fn result_row<'a>(&'a self, app: &'a App, replaces: Option<(String, Relation)>) -> Element<'a, Message> {
        let mut name = row![text(app.manifest.name.clone()).size(15).font(style::SEMIBOLD)]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some((old, rel)) = replaces.or_else(|| {
            let names: Vec<&str> = app
                .manifest
                .alternatives_to
                .iter()
                .map(|a| self.index.incumbent_name(a.name()))
                .collect();
            (!names.is_empty()).then(|| (names.join(", "), app.manifest.overall_relation()))
        }) {
            name = name
                .push(faint(format!("for {}", clip(&old, 40))).size(14))
                .push(fit(rel));
        }
        if app.unofficial().is_some() {
            name = name.push(pill("Unofficial", Tone::Warn));
        }
        if app.partial_rust() {
            name = name.push(partly_rust(app));
        }
        let line = row![
            self.framed(app.id(), &app.manifest.name, 36.0),
            column![
                name,
                muted(clip(app.description(), ((self.page_width() - 300.0) / 7.2) as usize))
                    .size(13.5)
                    .wrapping(text::Wrapping::None)
            ]
            .spacing(3)
            .width(FILL)
            .clip(true),
            container(self.stars(app.meta.stars)).width(64).align_x(Alignment::End),
            container(self.action(app)).width(96).align_x(Alignment::End),
        ]
        .spacing(14)
        .align_y(Alignment::Center);
        button(line)
            .padding([9, 8])
            .width(FILL)
            .style(style::row)
            .on_press(Message::Open(app.id().to_string()))
            .into()
    }

    /// The apps Discover features, each with its line.
    pub(super) fn featured_apps(&self) -> Vec<(&App, &'static str)> {
        [
            ("zed", "Code at the speed of thought."),
            ("typst", "LaTeX, without the pain."),
            ("uv", "Python packages, up to 100× faster."),
        ]
        .into_iter()
        .filter_map(|(id, line)| Some((self.index.app(id)?, line)))
        .collect()
    }

    /// Install, Update or Open in the size of a page's main button, or how
    /// far an install has come.
    fn main_action<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let id = app.id().to_string();
        if self.busy.contains_key(app.id()) {
            return self.busy_pill(app.id(), 150.0, 42.0);
        }
        let big = |label: String, style: ButtonStyle, press: Message| -> Element<'a, Message> {
            button(
                text(label)
                    .size(15)
                    .font(style::SEMIBOLD)
                    .height(FILL)
                    .align_y(Alignment::Center),
            )
            .height(42)
            .padding([0, 24])
            .style(style::round(style))
            .on_press(press)
            .into()
        };
        if self.receipt(&id).is_some() {
            if self.updates().iter().any(|u| u.id == id) {
                return big(
                    "Update".into(),
                    style::primary,
                    Message::Install(vec![id], Intent::Update),
                );
            }
            return big("Open".into(), style::secondary, Message::Launch(id));
        }
        if !app.supports(self.host.platform.os) || app.manifest.kind != Kind::Application {
            return faint(format!("Not for {}", self.host.platform.os.label()))
                .size(13)
                .into();
        }
        big(
            "Install".into(),
            style::primary,
            Message::Install(vec![id], Intent::Copy),
        )
    }

    /// An install under way, as a button filling up with its progress.
    pub(super) fn busy_pill<'a>(&self, id: &str, width: f32, height: f32) -> Element<'a, Message> {
        let (share, label) = match self.progress.get(id) {
            Some(Progress::Download { done, total }) if *total > 0 => {
                let f = *done as f32 / *total as f32;
                (0.8 * f, format!("{:.0}%", f * 100.0))
            }
            Some(Progress::Download { .. }) => (0.2, "Downloading".into()),
            Some(Progress::Verify) => (0.85, "Checking".into()),
            Some(Progress::Extract | Progress::Install) => (0.92, "Installing".into()),
            _ => (
                0.06,
                self.busy
                    .get(id)
                    .map_or("Working", |s| s.trim_end_matches('…'))
                    .to_string(),
            ),
        };
        stack![
            iced::widget::progress_bar(0.0..=1.0, share)
                .length(width)
                .girth(height)
                .style(style::fill_button),
            container(text(label).size(12.5).font(style::MEDIUM))
                .width(width)
                .height(height)
                .center_x(width)
                .center_y(height),
        ]
        .into()
    }

    /// The featured app at the top of Discover, changing every few seconds.
    fn featured_view(&self) -> Option<Element<'_, Message>> {
        let list = self.featured_apps();
        if list.is_empty() {
            return None;
        }
        let at = self.featured % list.len();
        let (app, line) = list[at];
        let eyebrow = match &app.manifest.category {
            Some(c) => format!("FEATURED  ·  {}", c.to_uppercase()),
            None => "FEATURED".into(),
        };
        let words = column![
            text(eyebrow).size(12).font(style::SEMIBOLD).color(style::ORANGE),
            text(line)
                .size(36)
                .font(style::SEMIBOLD)
                .line_height(1.1)
                .style(|t: &Theme| text::Style {
                    color: Some(style::heading(t)),
                }),
            row![
                text(app.manifest.name.clone()).size(16).font(style::SEMIBOLD),
                self.stars(app.meta.stars)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            muted(clip(app.description(), 150)).size(15).line_height(1.45),
            Space::new().height(4),
            row![
                self.main_action(app),
                button(text("See details").size(14).font(style::SEMIBOLD))
                    .padding([0, 8])
                    .style(style::link)
                    .on_press(Message::Open(app.id().to_string())),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        ]
        .spacing(10)
        .width(FILL);
        let mut dots = row![].spacing(6).align_y(Alignment::Center);
        for i in 0..list.len() {
            dots = dots.push(
                button(
                    container(Space::new())
                        .width(if i == at { 20 } else { 7 })
                        .height(7)
                        .style(style::dot(i == at)),
                )
                .padding(4)
                .style(style::quiet)
                .on_press(Message::Feature(Some(i))),
            );
        }
        let top = row![words, self.framed(app.id(), &app.manifest.name, 132.0)]
            .spacing(32)
            .align_y(Alignment::Center)
            .padding(iced::Padding {
                top: 34.0,
                right: 40.0,
                bottom: 8.0,
                left: 40.0,
            });
        Some(
            container(column![
                top,
                container(dots).padding([4, 36]),
                pixels::yard(3.0).sunk(40.0)
            ])
            .width(FILL)
            .clip(true)
            .style(style::featured)
            .into(),
        )
    }

    /// Up to four programs found here, each with its Rust version.
    fn found_shelf(&self) -> Option<Element<'_, Message>> {
        let rows = self.swap_rows();
        if rows.is_empty() {
            return None;
        }
        let total = rows.len();
        let mut order: Vec<&(String, &App, Relation, bool)> = rows.iter().collect();
        order.sort_by_key(|(_, app, ..)| self.receipt(app.id()).is_some());
        let swap_all = self.replace_all(&rows);
        let head = row![
            column![
                group_title("Faster versions of what you use"),
                faint(format!(
                    "Found on this {}",
                    match self.host.platform.os {
                        Os::Macos => "Mac",
                        Os::Windows => "PC",
                        _ => "computer",
                    }
                ))
                .size(13.5),
            ]
            .spacing(2)
            .width(FILL),
            (swap_all.len() > 1).then(|| {
                small(format!("Swap in all {}", swap_all.len()), style::secondary)
                    .on_press(Message::Install(swap_all.clone(), Intent::Replace))
            }),
            button(text(format!("See all {total} \u{2192}")).size(14).font(style::SEMIBOLD))
                .padding([0, 4])
                .style(style::link)
                .on_press(Message::Nav(Page::Oxidize)),
        ]
        .spacing(14)
        .align_y(Alignment::End);
        let cols = if self.page_width() > 860.0 { 4 } else { 2 };
        let cards: Vec<Element<'_, Message>> = order
            .into_iter()
            .take(cols)
            .map(|(old, app, rel, caveat)| {
                let id = app.id().to_string();
                let control: Element<'_, Message> = if self.busy.contains_key(&id) {
                    self.busy_pill(&id, 96.0, 30.0)
                } else if self.receipt(&id).is_some_and(|r| !r.replaces.is_empty()) {
                    badge("Swapped in", Tone::Patina)
                } else if self.receipt(&id).is_some() {
                    badge("Installed", Tone::Patina)
                } else if *rel == Relation::Direct && !caveat && self.replaceable(app) {
                    small("Swap in", style::primary)
                        .width(96)
                        .on_press(Message::Install(vec![id.clone()], Intent::Replace))
                        .into()
                } else {
                    small("Install", style::secondary)
                        .width(96)
                        .on_press(Message::Install(vec![id.clone()], Intent::Copy))
                        .into()
                };
                let body = column![
                    rich_text![span::<(), _>(clip(old, 28)).strikethrough(true)]
                        .size(13)
                        .font(style::MONO)
                        .style(|t: &Theme| text::Style {
                            color: Some(style::faint(t)),
                        }),
                    row![
                        self.framed(app.id(), &app.manifest.name, 36.0),
                        text(clip(&app.manifest.name, 18)).size(17).font(style::SEMIBOLD),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    fit(*rel),
                    row![Space::new().width(FILL), control],
                ]
                .spacing(10);
                button(column![
                    pixels::dissolve(Ink::for_category(app.manifest.category.as_deref()), seed(app.id()))
                        .corner(style::CARD_RADIUS)
                        .on_paper()
                        .strength(0.75),
                    container(body).padding(iced::Padding {
                        top: 6.0,
                        right: 16.0,
                        bottom: 16.0,
                        left: 16.0,
                    }),
                ])
                .width(FILL)
                .padding(0)
                .style(style::swap)
                .on_press(Message::Open(id))
                .into()
            })
            .collect();
        Some(column![head, grid(cards, cols)].spacing(14).into())
    }

    /// An app on Discover in a compact card: its logo, name, two lines on
    /// what it is, its stars and category, and its one action.
    fn shop_card<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let theme = self.theme();
        let meta = rich_text![
            span::<(), _>("★ ").color(style::ORANGE),
            span(short_number(app.meta.stars)).color(style::muted(&theme)),
            span(match &app.manifest.category {
                Some(c) => format!("  ·  {}", capitalize(c)),
                None => String::new(),
            })
            .color(style::faint(&theme)),
        ]
        .size(12.5)
        .wrapping(text::Wrapping::None);
        let info = column![
            row![
                container(
                    text(clip(&app.manifest.name, 20))
                        .size(16)
                        .font(style::SEMIBOLD)
                        .wrapping(text::Wrapping::None)
                )
                .width(FILL)
                .clip(true),
                self.action(app)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            container(muted(clip(app.description(), 72)).size(13).line_height(1.35))
                .height(36)
                .clip(true),
            meta,
        ]
        .spacing(6)
        .width(FILL);
        button(
            row![self.framed(app.id(), &app.manifest.name, 56.0), info]
                .spacing(14)
                .align_y(Alignment::Start),
        )
        .width(FILL)
        .padding(16)
        .style(style::swap)
        .on_press(Message::Open(app.id().to_string()))
        .into()
    }

    /// Applications for this system, most starred first.
    fn popular(&self) -> Vec<&App> {
        let os = self.host.platform.os;
        let mut apps: Vec<&App> = self
            .index
            .apps
            .iter()
            .filter(|a| a.manifest.kind == Kind::Application && a.supports(os))
            .collect();
        apps.sort_by_key(|a| std::cmp::Reverse(a.meta.stars));
        apps
    }

    fn category_tiles(&self) -> Element<'_, Message> {
        let cols = if self.page_width() > 760.0 { 4 } else { 2 };
        let tiles: Vec<Element<'_, Message>> = self
            .category_counts()
            .into_iter()
            .take(8)
            .map(|(c, n)| {
                let ink = Ink::for_category(Some(c.as_str()));
                button(column![
                    pixels::dissolve(ink, seed(&c)).corner(14.0).on_paper().strength(0.8),
                    container(
                        column![
                            text(capitalize(&c)).size(16).font(style::SEMIBOLD),
                            faint(format!("{n} apps")).size(13),
                        ]
                        .spacing(2)
                    )
                    .padding(iced::Padding {
                        top: 4.0,
                        right: 16.0,
                        bottom: 14.0,
                        left: 16.0,
                    }),
                ])
                .width(FILL)
                .padding(0)
                .style(style::category_tile(ink.colors()[0]))
                .on_press(Message::Category(Some(c)))
                .into()
            })
            .collect();
        grid(tiles, cols)
    }

    /// A short ranked list in a card: number, logo, name, a fact, action.
    fn ranked<'a>(&'a self, title: &str, apps: Vec<&'a App>, fact: impl Fn(&App) -> String) -> Element<'a, Message> {
        let mut rows = column![].spacing(2);
        for (i, app) in apps.into_iter().enumerate() {
            rows = rows.push(
                button(
                    row![
                        faint((i + 1).to_string()).size(14).font(style::MONO).width(18),
                        self.framed(app.id(), &app.manifest.name, 38.0),
                        column![
                            text(clip(&app.manifest.name, 26)).size(14.5).font(style::SEMIBOLD),
                            faint(fact(app)).size(12.5).wrapping(text::Wrapping::None),
                        ]
                        .spacing(1)
                        .width(FILL)
                        .clip(true),
                        self.action(app),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .width(FILL)
                .padding([8, 8])
                .style(style::row)
                .on_press(Message::Open(app.id().to_string())),
            );
        }
        container(column![group_title(title), rows].spacing(10))
            .padding([18, 16])
            .width(FILL)
            .style(style::card)
            .into()
    }

    /// The front of the marketplace, or what a search found.
    pub(super) fn discover(&self) -> Element<'_, Message> {
        if !self.query.trim().is_empty() {
            return self.results();
        }
        let mut col = column![self.own_update_row()].spacing(40);
        if let Some(ask) = self.start_menu_ask() {
            col = col.push(ask);
        }
        col = col.push(self.featured_view());
        col = col.push(match self.found_shelf() {
            Some(shelf) => shelf,
            None => column![group_title("Popular swaps"), self.swaps()].spacing(14).into(),
        });
        let (cols, _) = self.columns();
        let cards: Vec<Element<'_, Message>> = self
            .popular()
            .into_iter()
            .take(cols * 2)
            .map(|a| self.shop_card(a))
            .collect();
        col = col.push(
            column![
                row![
                    group_title("Most popular").width(FILL),
                    button(text("See all \u{2192}").size(14).font(style::SEMIBOLD))
                        .padding([0, 4])
                        .style(style::link)
                        .on_press(Message::Nav(Page::Browse)),
                ]
                .align_y(Alignment::End),
                grid(cards, cols)
            ]
            .spacing(14),
        );
        col = col.push(column![group_title("Browse by category"), self.category_tiles()].spacing(14));
        let desktop: Vec<&App> = self.popular().into_iter().filter(|a| a.manifest.gui).take(5).collect();
        let mut recent: Vec<&App> = self
            .popular()
            .into_iter()
            .filter(|a| a.meta.released_at.is_some())
            .collect();
        recent.sort_by(|a, b| b.meta.released_at.cmp(&a.meta.released_at));
        recent.truncate(5);
        let desktop = self.ranked("Desktop apps", desktop, |a| {
            capitalize(a.manifest.category.as_deref().unwrap_or("app"))
        });
        let recent = self.ranked("New releases", recent, |a| {
            let version = a.meta.latest_version.as_deref().map(version::display).unwrap_or("");
            let day = a.meta.released_at.as_deref().and_then(|d| d.get(..10)).unwrap_or("");
            format!("{version}  ·  {day}")
        });
        col = col.push(if self.page_width() > 760.0 {
            Element::from(row![desktop, recent].spacing(18))
        } else {
            column![desktop, recent].spacing(18).into()
        });
        col.into()
    }

    /// The offer to install Rustyard itself, or add it to the Start menu.
    fn start_menu_ask(&self) -> Option<Element<'_, Message>> {
        let (words, yes, press) = if self.installable && !self.config.start_menu_answered {
            (
                "Install Rustyard on this computer, so it stays in the Start menu and Windows search finds it.",
                "Install",
                Message::InstallSelf,
            )
        } else if self.start_menu == Some(Own::Missing) && !self.config.start_menu_answered {
            (
                "Add Rustyard to the Start menu, so you can search for it?",
                "Add",
                Message::StartMenu(true),
            )
        } else {
            return None;
        };
        Some(panel(
            row![
                muted(words).size(13).width(FILL),
                button(text("Not now").size(13))
                    .padding([6, 14])
                    .style(style::secondary)
                    .on_press(Message::SkipStartMenu),
                button(text(yes).size(13).font(style::SEMIBOLD))
                    .padding([6, 14])
                    .style(style::primary)
                    .on_press(press),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ))
    }

    fn more_button<'a>(&self, count: usize) -> Option<Element<'a, Message>> {
        (count > self.shown).then(|| {
            container(
                button(
                    text(format!("Show {} more", (count - self.shown).min(PAGE)))
                        .size(14)
                        .font(style::MEDIUM)
                        .height(FILL)
                        .align_y(Alignment::Center),
                )
                .height(38)
                .padding([0, 18])
                .style(style::round(style::secondary))
                .on_press(Message::More),
            )
            .center_x(FILL)
            .padding([8, 0])
            .into()
        })
    }

    /// What a search found, the closest first.
    fn results(&self) -> Element<'_, Message> {
        let hits = search::search(&self.index, &self.query, Some(self.host.platform.os));
        let count = hits.len();
        if hits.is_empty() {
            return empty_search(&self.query);
        }
        let rows: Vec<Element<'_, Message>> = hits
            .into_iter()
            .take(self.shown)
            .map(|h| self.result_row(h.app, h.replaces))
            .collect();
        column![
            group_title(&match count {
                1 => format!("1 result for “{}”", self.query.trim()),
                n => format!("{n} results for “{}”", self.query.trim()),
            }),
            list(rows, [2, 0]),
            self.more_button(count),
        ]
        .spacing(16)
        .into()
    }

    /// Every app, or a category's, in the order picked.
    pub(super) fn browse(&self) -> Element<'_, Message> {
        let mut apps: Vec<&App> = self
            .index
            .apps
            .iter()
            .filter(|a| self.in_category(a) && (!self.desktop_only || a.manifest.gui))
            .collect();
        match self.sort {
            Sort::Popular => apps.sort_by_key(|a| std::cmp::Reverse(a.meta.stars)),
            Sort::Recent => apps.sort_by(|a, b| b.meta.released_at.cmp(&a.meta.released_at)),
            Sort::Name => apps.sort_by_key(|a| a.manifest.name.to_lowercase()),
        }
        let count = apps.len();
        let title = self
            .category
            .as_deref()
            .map_or_else(|| "All apps".to_string(), capitalize);
        let segment = |label: &'static str, s: Sort| {
            button(text(label).size(13))
                .padding([5, 14])
                .style(style::segment(self.sort == s))
                .on_press(Message::Sort(s))
        };
        let sorts = container(
            row![
                segment("Popular", Sort::Popular),
                segment("Recently updated", Sort::Recent),
                segment("A–Z", Sort::Name)
            ]
            .spacing(2),
        )
        .padding(3)
        .style(style::segments);
        let desktop = button(
            text("Desktop apps only")
                .size(13)
                .height(FILL)
                .align_y(Alignment::Center),
        )
        .height(32)
        .padding([0, 12])
        .style(style::filter(self.desktop_only))
        .on_press(Message::DesktopOnly(!self.desktop_only));
        let head = column![
            row![
                text(title)
                    .size(30)
                    .font(style::SEMIBOLD)
                    .style(|t: &Theme| text::Style {
                        color: Some(style::heading(t)),
                    }),
                faint(format!("{count} apps")).size(16),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![sorts, desktop, Space::new().width(FILL)]
                .spacing(10)
                .align_y(Alignment::Center),
        ]
        .spacing(14);
        let (cols, width) = self.columns();
        let cards: Vec<Element<'_, Message>> = apps
            .into_iter()
            .take(self.shown)
            .map(|a| self.card(a, None, width))
            .collect();
        let body: Element<'_, Message> = if cards.is_empty() {
            muted("No desktop apps here yet. Turn off “Desktop apps only” to see the rest.")
                .size(14)
                .into()
        } else {
            grid(cards, cols)
        };
        column![head, body, self.more_button(count)].spacing(22).into()
    }

    fn back_label(&self) -> &'static str {
        match self.page {
            Page::Discover => "Discover",
            Page::Browse => "Categories",
            Page::Apps => "My apps",
            Page::Oxidize => self.oxidize_label(),
            Page::Settings => "Settings",
            Page::Port => "Oxidize your app",
        }
    }

    /// The steps an app's page offers, the main one first, in ink.
    fn detail_actions<'a>(&'a self, app: &'a App) -> Vec<Element<'a, Message>> {
        let id = app.id();
        let receipt = self.receipt(id);
        let mut out: Vec<Element<'a, Message>> = Vec::new();
        if let Some(state) = self.busy_label(id) {
            out.push(container(muted(state).size(13.5)).center_y(38).into());
        } else {
            let offer =
                app.manifest.kind == Kind::Application && app.supports(self.host.platform.os) && self.replaceable(app);
            let update = receipt.is_some() && self.updates().iter().any(|u| u.id == id);
            if offer {
                out.push(
                    wide(
                        match receipt {
                            None => format!("Install and use for {}", self.old_names(id).join(", ")),
                            Some(_) => format!("Use for {}", self.old_names(id).join(", ")),
                        },
                        style::primary,
                    )
                    .on_press(Message::Install(vec![id.into()], Intent::Replace))
                    .into(),
                );
                out.push(match (receipt, update) {
                    (None, _) => wide("Install alongside", style::secondary)
                        .on_press(Message::Install(vec![id.into()], Intent::Copy))
                        .into(),
                    (Some(_), true) => wide("Update", style::secondary)
                        .on_press(Message::Install(vec![id.into()], Intent::Update))
                        .into(),
                    (Some(_), false) => wide("Open", style::secondary)
                        .on_press(Message::Launch(id.into()))
                        .into(),
                });
            } else if app.manifest.kind != Kind::Application {
                out.push(
                    container(badge(app.manifest.kind.label(), Tone::Neutral))
                        .center_y(38)
                        .into(),
                );
            } else if receipt.is_some() {
                if update {
                    out.push(
                        wide("Update", style::primary)
                            .on_press(Message::Install(vec![id.into()], Intent::Update))
                            .into(),
                    );
                    out.push(
                        wide("Open", style::secondary)
                            .on_press(Message::Launch(id.into()))
                            .into(),
                    );
                } else {
                    out.push(wide("Open", style::primary).on_press(Message::Launch(id.into())).into());
                }
            } else if app.supports(self.host.platform.os) || matches!(self.plans.get(id), Some(Ok(_))) {
                out.push(
                    wide("Install", style::primary)
                        .on_press(Message::Install(vec![id.into()], Intent::Copy))
                        .into(),
                );
            } else {
                out.push(
                    container(faint(format!("Not for {}", self.host.platform.os.label())).size(13.5))
                        .center_y(38)
                        .into(),
                );
            }
            if receipt.is_some() {
                out.push(
                    wide("Uninstall", style::danger)
                        .on_press(Message::AskUninstall(id.into()))
                        .into(),
                );
            }
        }
        if let Some(h) = &app.meta.homepage {
            out.push(
                wide("Go to website", style::secondary)
                    .on_press(Message::Url(h.clone()))
                    .into(),
            );
        }
        out
    }

    /// An app's page, laid out as on the website: where it sits, its name
    /// and what it is, a panel of what to do with it, what it replaces and
    /// how it installs, with its details in a column on the right.
    pub(super) fn detail_view(&self, id: &str) -> Element<'_, Message> {
        let back = button(text(self.back_label()).size(14))
            .padding(0)
            .style(style::link)
            .on_press(Message::Back);
        let Some(app) = self.index.app(id) else {
            return column![back, muted("This application is no longer in the registry.")]
                .spacing(16)
                .into();
        };
        let receipt = self.receipt(id);
        let first = app.manifest.alternatives_to.first();

        let slash = || faint("/").size(14);
        let mut trail = row![back, slash()].spacing(8).align_y(Alignment::Center);
        if let Some(c) = &app.manifest.category {
            trail = trail
                .push(
                    button(text(capitalize(c)).size(14))
                        .padding(0)
                        .style(style::link)
                        .on_press(Message::Category(Some(c.clone()))),
                )
                .push(slash());
        }
        trail = trail.push(muted(app.manifest.name.clone()).size(14));

        let mut chips = row![chip(text(app.manifest.kind.label()).size(13))]
            .spacing(6)
            .align_y(Alignment::Center);
        if let Some(c) = &app.manifest.category {
            chips = chips.push(chip(text(capitalize(c)).size(13)));
        }
        let systems: Vec<&str> = Os::ALL
            .into_iter()
            .filter(|os| app.supports(*os))
            .map(|os| os.label())
            .collect();
        if !systems.is_empty() {
            chips = chips.push(chip(text(systems.join(" · ")).size(13)));
        }
        if let Some(alt) = first {
            let direct = alt.relation() == Relation::Direct;
            let name = self.index.incumbent_name(alt.name());
            let words = if direct {
                format!("Replaces {name}")
            } else {
                format!("Partial alternative to {name}")
            };
            chips = chips.push(chip(
                row![
                    container(Space::new())
                        .width(7)
                        .height(7)
                        .style(style::relation_dot(direct)),
                    text(words).size(13).style(move |t: &Theme| text::Style {
                        color: Some(style::relation(t, direct)),
                    }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ));
        }
        if app.meta.archived {
            chips = chips.push(pill("Archived", Tone::Warn));
        }
        if app.unofficial().is_some() {
            chips = chips.push(pill("Unofficial", Tone::Warn));
        }
        if app.partial_rust() {
            chips = chips.push(partly_rust(app));
        }
        if app.new_project() {
            chips = chips.push(pill("New project", Tone::Warn));
        }
        let test_here = app.tested_on(self.host.platform);
        match test_here.map(|r| r.outcome) {
            Some(Outcome::Starts) => {
                chips = chips.push(pill(format!("Tested on {}", self.host.platform), Tone::Patina))
            }
            Some(Outcome::Fails) => {
                chips = chips.push(pill(format!("Failed our test on {}", self.host.platform), Tone::Warn))
            }
            None => {}
        }
        let mut about = column![
            text(app.manifest.name.clone())
                .size(40)
                .font(style::SEMIBOLD)
                .line_height(1.1)
                .style(|t: &Theme| text::Style {
                    color: Some(style::heading(t)),
                }),
            muted(app.description()).size(16),
            chips.wrap().vertical_spacing(6),
        ]
        .spacing(8)
        .width(FILL);
        if let Some(note) = app.unofficial_note() {
            about = about.push(badge(note, Tone::Warn));
        }
        if let Some(note) = app.partial_rust_note() {
            about = about.push(
                container(text(note).size(13))
                    .padding([6, 10])
                    .style(style::tint(Tone::Rust)),
            );
        }
        if let Some(note) = app.new_project_note() {
            about = about.push(
                container(text(note).size(13))
                    .padding([6, 10])
                    .style(style::tint(Tone::Warn)),
            );
        }
        if let Some(r) = test_here.filter(|r| r.outcome == Outcome::Fails) {
            about = about.push(
                container(text(r.note()).size(13))
                    .padding([6, 10])
                    .style(style::tint(Tone::Warn)),
            );
        }
        about = about.push(receipt.filter(|r| !r.replaces.is_empty()).map(|r| self.replaced(r)));
        let header = row![self.framed(app.id(), &app.manifest.name, 112.0), about]
            .spacing(20)
            .align_y(Alignment::Start);

        let mut steps = row![].spacing(8).align_y(Alignment::Center);
        for b in self.detail_actions(app) {
            steps = steps.push(b);
        }
        let actions = self.rust_card(
            app,
            column![
                steps.wrap().vertical_spacing(8),
                soft_line(),
                row![
                    button(
                        text(star_label("★ Star on GitHub", app.meta.stars))
                            .size(13.5)
                            .font(style::MEDIUM)
                            .height(FILL)
                            .align_y(Alignment::Center)
                    )
                    .height(34)
                    .padding([0, 14])
                    .style(style::secondary)
                    .on_press(Message::Url(app.manifest.repository.clone())),
                    faint("Like it? A star tells its developers it helped.").size(13),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .wrap()
                .vertical_spacing(6),
            ]
            .spacing(14),
        );

        let mut replaces = column![].spacing(0);
        if app.manifest.alternatives_to.is_empty() {
            replaces = replaces.push(container(muted("No mapping listed.").size(14)).padding([14, 18]));
        }
        for (i, alt) in app.manifest.alternatives_to.iter().enumerate() {
            if i > 0 {
                replaces = replaces.push(soft_line());
            }
            let mut c = column![
                row![
                    text(self.index.incumbent_name(alt.name()).to_string())
                        .size(16)
                        .font(style::SEMIBOLD)
                        .width(FILL),
                    fit(alt.relation())
                ]
                .spacing(10)
                .align_y(Alignment::Center)
            ]
            .spacing(4);
            if let Some(n) = alt.notes() {
                c = c.push(muted(n.to_string()).size(14));
            }
            replaces = replaces.push(container(c).padding([14, 18]).width(FILL));
        }
        let replaces = column![
            group_title("Replaces"),
            container(replaces).width(FILL).style(style::card)
        ]
        .spacing(12);

        let tech_toggle = button(
            text(if self.show_tech {
                "Hide technical details"
            } else {
                "Show technical details"
            })
            .size(13.5)
            .font(style::SEMIBOLD),
        )
        .style(style::link)
        .padding(0)
        .on_press(Message::ToggleTech);
        let installs = column![
            group_title("How it installs on this computer"),
            self.technical(app, receipt),
            tech_toggle,
            faint("Rustyard checks where software comes from, not what it does. Being open source or written in Rust does not make software safe.")
                .size(13),
        ]
        .spacing(12);

        let main = column![actions, replaces, installs].spacing(28).width(FILL);
        let stack_columns = self.page_width() < 760.0;
        let side = column![self.app_details(app, receipt), donate(app), self.found_here(app)]
            .spacing(16)
            .width(if stack_columns { FILL } else { Length::Fixed(300.0) });
        let body: Element<'_, Message> = if stack_columns {
            column![main, side].spacing(32).into()
        } else {
            row![main, side].spacing(32).align_y(Alignment::Start).into()
        };
        column![
            trail,
            header,
            self.callout(app),
            self.stats(app),
            body,
            self.more_in_category(app)
        ]
        .spacing(24)
        .into()
    }

    /// What the app is to the program it stands in for, in a sentence: a
    /// drop-in in green, something that works its own way in amber.
    fn callout<'a>(&self, app: &'a App) -> Option<Element<'a, Message>> {
        let alt = app.manifest.alternatives_to.first()?;
        let direct = alt.relation() == Relation::Direct;
        let name = self.index.incumbent_name(alt.name()).to_string();
        let lead = if direct {
            format!("Drop-in for {name}.")
        } else {
            format!("Like {name}, in its own way.")
        };
        let rest = alt.notes().map(str::to_string).unwrap_or_else(|| {
            if direct {
                "Same job, same way of working: what you know carries over.".into()
            } else {
                "It covers much of what the old program does, but works differently, so it goes next to it.".into()
            }
        });
        Some(
            container(
                rich_text![span::<(), _>(lead).font(style::SEMIBOLD), span(" "), span(rest)]
                    .size(14.5)
                    .line_height(1.45),
            )
            .padding([14, 18])
            .width(FILL)
            .style(style::callout(direct))
            .into(),
        )
    }

    /// Three more apps of the same category, the most starred first.
    fn more_in_category<'a>(&'a self, app: &'a App) -> Option<Element<'a, Message>> {
        let category = app.manifest.category.as_deref()?;
        let others: Vec<&App> = self
            .popular()
            .into_iter()
            .filter(|a| a.id() != app.id() && a.manifest.category.as_deref() == Some(category))
            .take(3)
            .collect();
        if others.is_empty() {
            return None;
        }
        let (cols, _) = self.columns();
        let cards = others.into_iter().take(cols).map(|a| self.shop_card(a)).collect();
        Some(
            column![
                row![
                    group_title(&format!("More in {}", capitalize(category))).width(FILL),
                    button(text("See all \u{2192}").size(14).font(style::SEMIBOLD))
                        .padding([0, 4])
                        .style(style::link)
                        .on_press(Message::Category(Some(category.to_string()))),
                ]
                .align_y(Alignment::End),
                grid(cards, cols)
            ]
            .spacing(14)
            .into(),
        )
    }

    fn rust_card<'a>(&self, app: &App, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let art = pixels::dissolve(Ink::Orange, seed(app.id()))
            .cell(6.0)
            .corner(style::CARD_RADIUS)
            .on_paper()
            .strength(rust_shade(app.meta.rust_percent));
        container(column![
            art,
            container(content).padding(iced::Padding {
                top: 6.0,
                right: 18.0,
                bottom: 16.0,
                left: 18.0,
            })
        ])
        .width(FILL)
        .style(style::card)
        .into()
    }

    fn stats<'a>(&self, app: &'a App) -> Element<'a, Message> {
        let cell = |label: &str, value: String, sub: String| -> Element<'a, Message> {
            column![
                caps(label),
                text(value)
                    .size(20)
                    .font(style::SEMIBOLD)
                    .wrapping(text::Wrapping::None),
                faint(sub).size(12.5).wrapping(text::Wrapping::None),
            ]
            .spacing(3)
            .width(FILL)
            .clip(true)
            .into()
        };
        let line = || container(Space::new()).width(1).height(48).style(style::rule);
        let systems: Vec<&str> = Os::ALL
            .into_iter()
            .filter(|os| app.supports(*os))
            .map(|os| os.label())
            .collect();
        let version = app.meta.latest_version.as_deref().map(version::display).unwrap_or("–");
        let released = app
            .meta
            .released_at
            .as_deref()
            .map(|d| format!("Released {}", d.get(..10).unwrap_or(d)))
            .unwrap_or_default();
        let strip = row![
            cell(
                "Stars",
                format!("★ {}", short_number(app.meta.stars)),
                "on GitHub".into()
            ),
            line(),
            cell("Version", version.to_string(), released),
            line(),
            cell("Rust", format!("{}%", app.meta.rust_percent), "of the code".into()),
            line(),
            cell(
                "Works on",
                if app.supports(self.host.platform.os) {
                    "This computer".into()
                } else {
                    format!("Not {}", self.host.platform.os.label())
                },
                if systems.is_empty() {
                    "–".into()
                } else {
                    systems.join(" · ")
                }
            ),
        ]
        .spacing(18)
        .padding([14, 4])
        .align_y(Alignment::Center);
        column![hairline(), strip, hairline()].into()
    }

    /// The website's "App details" panel: a fact a row, the value on the
    /// right.
    fn app_details<'a>(&'a self, app: &'a App, receipt: Option<&'a Receipt>) -> Element<'a, Message> {
        let fact = |k: &'static str, v: Element<'a, Message>| -> Element<'a, Message> {
            row![
                faint(k).size(13).width(Length::FillPortion(2)),
                container(v).width(Length::FillPortion(3)).align_x(Alignment::End)
            ]
            .spacing(10)
            .padding([7, 0])
            .align_y(Alignment::Center)
            .into()
        };
        let value = |s: String| -> Element<'a, Message> { text(s).size(13.5).align_x(Alignment::End).into() };
        let repo = app.manifest.repository.trim_start_matches("https://");
        let mut rows = column![
            text("App details").size(15).font(style::SEMIBOLD),
            fact(
                "Source code",
                button(text(repo.trim_start_matches("github.com/").to_string()).size(13.5))
                    .padding(0)
                    .style(style::link)
                    .on_press(Message::Url(app.manifest.repository.clone()))
                    .into()
            ),
            fact(
                "Latest version",
                value(
                    app.meta
                        .latest_version
                        .as_deref()
                        .map(version::display)
                        .unwrap_or("–")
                        .to_string()
                )
            ),
            fact(
                "Installed",
                value(
                    receipt
                        .map(|r| match &r.method {
                            Method::Package { manager, .. } => format!("With {}", manager.label()),
                            _ => version::display(&r.version).to_string(),
                        })
                        .unwrap_or_else(|| "No".into())
                )
            ),
            fact("GitHub stars", value(thousands(app.meta.stars))),
            fact("Rust", value(format!("{}% of the code", app.meta.rust_percent))),
            fact("License", value(app.meta.license.clone().unwrap_or_else(|| "–".into()))),
            fact(
                "Last activity",
                value(
                    app.meta
                        .pushed_at
                        .as_deref()
                        .map(|d| d.get(..10).unwrap_or(d))
                        .unwrap_or("–")
                        .to_string()
                )
            ),
            fact(
                "Works on",
                value(
                    Os::ALL
                        .into_iter()
                        .filter(|os| app.supports(*os))
                        .map(|os| os.label())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            ),
        ]
        .spacing(2);
        let managers = app.manifest.managers();
        if !managers.is_empty() {
            let (here, other): (Vec<Manager>, Vec<Manager>) = managers.into_iter().partition(|m| self.host.has(*m));
            let names = |v: Vec<Manager>| v.iter().map(|m| m.label()).collect::<Vec<_>>().join(", ");
            let mut which = column![].spacing(4).align_x(Alignment::End);
            if !here.is_empty() {
                which = which.push(text(names(here)).size(13.5).align_x(Alignment::End));
                which = which.push(badge("On this computer", Tone::Patina));
            }
            if !other.is_empty() {
                which = which.push(muted(names(other)).size(13.5).align_x(Alignment::End));
            }
            rows = rows.push(fact("Package managers", which.into()));
        }
        container(rows).padding([16, 18]).width(FILL).style(style::card).into()
    }

    /// The website's nudge beside an app: who finds it here can help
    /// others find Rustyard.
    fn found_here<'a>(&self, app: &'a App) -> Element<'a, Message> {
        panel(
            column![
                text(format!("Found {} here?", app.manifest.name))
                    .size(15)
                    .font(style::SEMIBOLD),
                muted("A star on GitHub helps more people find Rustyard.").size(13.5),
                button(
                    row![
                        text("★").size(13.5).color(style::ORANGE),
                        text("Star Rustyard").size(13.5)
                    ]
                    .spacing(6)
                    .height(FILL)
                    .align_y(Alignment::Center)
                )
                .height(34)
                .padding([0, 14])
                .style(style::secondary)
                .on_press(Message::Url(REPO.to_string())),
            ]
            .spacing(10),
        )
    }

    pub(super) fn technical<'a>(&'a self, app: &'a App, receipt: Option<&'a Receipt>) -> Element<'a, Message> {
        let mono = |s: String| text(s).size(12.5).font(style::MONO).line_height(1.75);
        let mut c = column![mono(format!("platform:     {}", self.host.platform))];
        match self.plans.get(app.id()) {
            None => c = c.push(muted("Working out how to install on this computer…").size(12.5)),
            Some(Err(e)) => c = c.push(mono(format!("install:      {e}"))),
            Some(Ok(p)) => {
                c = c.push(mono(format!("method:       {}", p.method_label())));
                match &p.action {
                    Action::Download {
                        url, file_name, size, ..
                    } => {
                        c = c.push(mono(format!("asset:        {file_name} ({} bytes)", thousands(*size))));
                        c = c.push(mono(format!("source:       {url}")));
                    }
                    Action::Package { .. } => {
                        c = c.push(mono(format!("command:      {}", p.command().unwrap_or_default())));
                    }
                }
                c = c.push(mono(format!("verification: {}", p.verification.label())));
                for n in &p.notes {
                    c = c.push(mono(format!("note:         {n}")));
                }
            }
        }
        if self.show_tech {
            if let Some(cr) = &app.meta.crate_name {
                c = c.push(mono(format!("crate:        {cr}")));
            }
            if let Some(r) = receipt {
                c = c.push(mono(format!("installed as: {}", r.method.label())));
                c = c.push(mono(format!("verified:     {}", r.verification.label())));
                for f in r.files.iter().chain(&r.executables) {
                    c = c.push(mono(format!("owns:         {}", f.display())));
                }
            }
        }
        container(c).padding([14, 18]).width(FILL).style(style::code).into()
    }
}

/// Where to give money to the project, from its funding file: the first
/// link as a button, the others beside it. `None` when it lists none.
fn donate(app: &App) -> Option<Element<'_, Message>> {
    let mut links = app.funding();
    let first = links.next()?;
    let mut row = row![
        button(text(format!("Donate on {}", first.label)).size(13.5))
            .height(34)
            .padding([0, 14])
            .style(style::secondary)
            .on_press(Message::Url(first.url.clone()))
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let mut rest = links.peekable();
    if rest.peek().is_some() {
        row = row.push(faint("Also on").size(13));
        for l in rest {
            row = row.push(
                button(text(l.label.clone()).size(13.5))
                    .padding(0)
                    .style(style::link)
                    .on_press(Message::Url(l.url.clone())),
            );
        }
    }
    Some(panel(
        column![
            text(format!("Support {}", app.manifest.name))
                .size(15)
                .font(style::SEMIBOLD),
            muted("Donations go to the project, not to Rustyard.").size(13.5),
            row.wrap(),
        ]
        .spacing(10),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_counts_on_an_app_page_are_grouped_by_thousands() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(97_106), "97,106");
        assert_eq!(thousands(1_136_026), "1,136,026");
    }

    #[test]
    fn a_card_cuts_long_text_with_an_ellipsis() {
        assert_eq!(clip("ripgrep", 7), "ripgrep");
        assert_eq!(clip("for VS Code, Vim.", 10), "for VS Co…");
        assert_eq!(clip("for a b", 6), "for a…");
    }

    /// The app's own fonts, loaded as at its start.
    fn load_fonts() {
        let mut fonts = iced::advanced::graphics::text::font_system().write().unwrap();
        for font in style::FONTS {
            fonts.load_font(font.into());
        }
    }

    /// Checks that `s` is cut to the longest start that fits in `room`.
    fn assert_cut_to_fit(s: &str, room: f32) {
        let cut = fit_line(s, room);
        let start = cut.strip_suffix('…').expect("cut with an ellipsis");
        assert!(s.starts_with(start), "{cut}");
        assert!(heading_width(&cut) <= room, "{cut} is wider than {room}");
        let kept = start.chars().count();
        let longer = (kept + 2..).map(|n| clip(s, n)).find(|c| *c != cut).unwrap();
        assert!(heading_width(&longer) > room, "{longer} fits too");
    }

    #[test]
    fn a_program_name_that_fits_beside_the_box_stays_whole() {
        load_fonts();
        let room = 315.0 - 44.0 - FIT_WIDTH;
        assert_eq!(fit_line("for Elasticsearch.", room), "for Elasticsearch.");
    }

    /// A card's line at the size the window opens with.
    fn default_line() -> f32 {
        let dir = std::env::temp_dir().join(format!("rustyard-gui-cards-{}", std::process::id()));
        let mut app = Rustyard::boot_in(Paths::under(dir)).0;
        app.width = chrome::settings().size.width;
        app.columns().1 - 44.0
    }

    #[test]
    fn the_first_program_is_whole_on_a_card_when_its_line_holds_it() {
        load_fonts();
        let line = default_line();
        let index = Index::parse(registry::bundled().as_bytes()).unwrap();
        let known = index.incumbents.iter().map(|i| i.name.as_str());
        let mut cut = Vec::new();
        let mut checked = 0;
        for name in known.chain(["PowerPoint", "Docker Desktop", "Microsoft Word", "TeamViewer"]) {
            let lead = format!("for {name}");
            for old in [name.to_string(), format!("{name}, Something Else, Another")] {
                let more = if old == name { "" } else { "…" };
                if heading_width(&format!("{lead}{more}")) > line {
                    continue;
                }
                checked += 1;
                let (shown, size) = for_line(&old, line - FIT_WIDTH);
                if !shown.starts_with(&lead) {
                    cut.push(format!("{shown} at {size}"));
                }
            }
        }
        assert!(checked > 100, "{checked}");
        assert!(cut.is_empty(), "{} of {checked} are cut: {cut:#?}", cut.len());
    }

    #[test]
    fn a_for_line_is_only_as_small_as_it_must_be() {
        load_fonts();
        let room = default_line() - FIT_WIDTH;
        assert_eq!(for_line("Vim", room), ("for Vim.".into(), HEADING_SIZE));
        assert_eq!(for_line("pip, Poetry", room), ("for pip, Poetry.".into(), HEADING_SIZE));
        // Without its full stop it fits at full size.
        assert_eq!(for_line("Quick Share", room), ("for Quick Share".into(), HEADING_SIZE));
        // The programs after the first may be cut instead.
        let (shown, size) = for_line("grep, The Silver Searcher, ack", room);
        assert!(shown.starts_with("for grep, The") && shown.ends_with('…'), "{shown}");
        assert_eq!(size, HEADING_SIZE);
        let (shown, size) = for_line("Docker Desktop", room);
        assert!(shown.starts_with("for Docker Desktop"), "{shown}");
        assert!((14.0..HEADING_SIZE).contains(&size), "{size}");
        // No line holds this one; as much as possible shows.
        let (shown, size) = for_line("Adobe Substance 3D Designer", room);
        assert!(
            shown.starts_with("for Adobe Substance") && shown.ends_with('…'),
            "{shown}"
        );
        assert_eq!(size, 14.0);
    }

    /// Lays a card's line out as it is drawn: nothing may leave the card.
    #[test]
    fn a_for_line_and_its_box_stay_on_the_card() {
        use iced::advanced::{layout, renderer::Headless, widget::Tree};
        load_fonts();
        let renderer = <iced::Renderer as Headless>::new(style::UI, 16.0.into(), Some("tiny-skia"));
        let renderer = iced::futures::executor::block_on(renderer).expect("a software renderer");
        let line = default_line();
        let index = Index::parse(registry::bundled().as_bytes()).unwrap();
        for name in index.incumbents.iter().map(|i| i.name.as_str()) {
            for rel in [Relation::Direct, Relation::Partial] {
                let (shown, size) = for_line(name, line - FIT_WIDTH);
                let drawn = text(shown.clone())
                    .size(size)
                    .font(style::SEMIBOLD)
                    .wrapping(text::Wrapping::None);
                let mut row: Element<'_, Message> = row![drawn, fit_box(rel)].spacing(8).into();
                let mut tree = Tree::new(&row);
                let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(1000.0, 100.0));
                let width = row.as_widget_mut().layout(&mut tree, &renderer, &limits).size().width;
                assert!(width <= line, "{shown} at {size} is {width} wide on {line}");
            }
        }
    }

    #[test]
    fn a_line_of_wide_letters_is_cut_to_its_room() {
        load_fonts();
        for room in [156.0, 191.0, 216.0] {
            assert_cut_to_fit("for Midnight Commander, WWWW MMMM.", room);
            assert_cut_to_fit("for WWWWWWWWWWWWWWWWWWWWWWWW.", room);
        }
    }

    #[test]
    fn a_name_with_letters_outside_ascii_is_cut_between_letters() {
        load_fonts();
        assert_cut_to_fit("for Überschriftenprüfgerät, Ærlig Østers.", 191.0);
    }

    #[test]
    fn a_line_with_almost_no_room_is_only_an_ellipsis() {
        load_fonts();
        for room in [-5.0, 0.0, 1.0] {
            assert_eq!(fit_line("for Vim.", room), "…");
        }
        assert_eq!(fit_line("", 0.0), "");
    }

    #[test]
    fn the_more_rust_the_stronger_a_cards_pixel_top() {
        assert_eq!(
            [100, 95, 94, 85, 84, 70, 69, 50, 49, 0].map(rust_shade),
            [0.6, 0.6, 0.46, 0.46, 0.34, 0.34, 0.24, 0.24, 0.15, 0.15]
        );
        assert!(rust_shade(94) < rust_shade(95), "94% is a step below 95%");
    }

    #[test]
    fn an_app_gets_the_same_art_every_time() {
        assert_eq!(seed("ripgrep"), seed("ripgrep"));
        assert_ne!(seed("ripgrep"), seed("bat"));
    }
}
