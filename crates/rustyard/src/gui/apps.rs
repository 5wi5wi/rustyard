use super::*;
use iced::widget::column;
use pixels::Ink;
use rustyard_core::compat::Outcome;

/// A button of an app's page, as wide as its label.
fn wide<'a>(label: impl text::IntoFragment<'a>, style: ButtonStyle) -> iced::widget::Button<'a, Message> {
    button(
        text(label)
            .size(14)
            .font(style::MEDIUM)
            .height(FILL)
            .align_y(Alignment::Center),
    )
    .height(38)
    .padding([0, 16])
    .style(style)
}

/// A card of the catalog is as tall as the website's with three lines of
/// description; the name and what it replaces get a line each.
const CARD_HEIGHT: f32 = 272.0;
const CARD_MIN: f32 = 280.0;
const GAP: f32 = 18.0;
/// The size and line height of the name and the "for X." line.
const HEADING_SIZE: f32 = 21.0;
const HEADING_LINE: f32 = 1.2;

/// `s` cut to `n` characters, with an ellipsis where it was cut.
fn clip(s: &str, n: usize) -> String {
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
fn grid<'a>(cards: Vec<Element<'a, Message>>, cols: usize) -> Element<'a, Message> {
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
/// "Partial" takes about 70, the space 8.
const FIT_WIDTH: f32 = 80.0;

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
fn seed(id: &str) -> u32 {
    id.bytes()
        .fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619))
}

impl Rustyard {
    /// The single Install / Update / Open control for an application.
    pub(super) fn action<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let id = app.id().to_string();
        if let Some(state) = self.busy_label(app.id()) {
            return muted(state).size(13).into();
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
            let what_for = heading(fit_line(&format!("for {old}."), line - FIT_WIDTH), true);
            what = what.push(row![what_for, fit_box(rel)].spacing(8).align_y(Alignment::Center));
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
    fn suggested(&self) -> Vec<(&App, Listed<'_>)> {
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

    pub(super) fn local_swaps(&self) -> Option<Element<'_, Message>> {
        let found = self.suggested().len();
        if found == 0 {
            return None;
        }
        let entries = self.swap_rows();
        let todo = self.replace_all(&entries);
        let n = todo.len();
        // Say exactly what the button takes over, in the names typed today.
        let mut swaps: Vec<String> = todo
            .iter()
            .filter_map(|id| {
                let app = self.index.app(id)?;
                Some(format!(
                    "{} \u{2192} {}",
                    self.old_names(id).join(", "),
                    app.manifest.name
                ))
            })
            .collect();
        swaps.sort_by_key(|s| s.to_lowercase());
        const LISTED: usize = 6;
        let mut why = swaps.iter().take(LISTED).cloned().collect::<Vec<_>>().join("\n");
        if swaps.len() > LISTED {
            why.push_str(&format!("\nand {} more", swaps.len() - LISTED));
        }
        if entries.len() > n {
            why.push_str("\n\nThe rest work differently or come with a note, so they are replaced one at a time.");
        }
        const COLUMN_WIDTH: f32 = 380.0;
        let page = self.page_width();
        let cols = ((page / COLUMN_WIDTH) as usize).clamp(1, 2);
        // Two rows here; the full list is on Oxidize.
        let shown = (cols * 2).min(entries.len());
        let mut head = row![
            group_title(&match found {
                1 => "1 tool on this computer has a Rust alternative.".to_string(),
                n => format!("{n} tools on this computer have a Rust alternative."),
            })
            .width(FILL)
        ]
        .spacing(16)
        .align_y(Alignment::Center);
        head = head.push(
            button(text(format!("See all {found}")).size(14).font(style::SEMIBOLD))
                .padding(0)
                .style(style::link)
                .on_press(Message::Nav(Page::Oxidize)),
        );
        if n > 0 {
            head = head.push(
                tooltip(
                    button(
                        text(format!("Replace all ({n})"))
                            .size(13.5)
                            .font(style::MEDIUM)
                            .align_y(Alignment::Center),
                    )
                    .height(34)
                    .padding([0, 14])
                    .style(style::primary)
                    .on_press(Message::Install(todo, Intent::Replace)),
                    container(text(why).size(12))
                        .padding([7, 10])
                        .max_width(320)
                        .style(style::hint),
                    tooltip::Position::Bottom,
                )
                .gap(6)
                .snap_within_viewport(true),
            );
        }
        let entry = |(inc, app, rel, _): &(String, &App, Relation, bool)| -> Element<'_, Message> {
            let id = app.id().to_string();
            let control: Element<'_, Message> = if let Some(state) = self.busy_label(app.id()) {
                muted(state).size(12).into()
            } else if self.receipt(&id).is_some_and(|r| !r.replaces.is_empty()) {
                badge("Replaced", Tone::Patina)
            } else if !self.replaceable(app) && self.receipt(&id).is_some() {
                badge("Installed", Tone::Patina)
            } else if !self.replaceable(app) {
                // A windowed program has no name in the terminal to take over.
                small("Install", style::secondary)
                    .on_press(Message::Install(vec![id.clone()], Intent::Copy))
                    .into()
            } else {
                tooltip(
                    small("Replace", style::secondary).on_press(Message::Install(vec![id.clone()], Intent::Replace)),
                    container(text(format!("Takes over {}", self.old_names(&id).join(", "))).size(12))
                        .padding([7, 10])
                        .style(style::hint),
                    tooltip::Position::Top,
                )
                .gap(6)
                .into()
            };
            // The whole row opens the app; the control sits at its end.
            let swap = row![
                muted(inc.to_string()).size(13).font(style::MONO),
                faint("\u{2192}").size(13),
                self.framed(app.id(), &app.manifest.name, 26.0),
                text(app.manifest.name.clone()).size(15).font(style::SEMIBOLD),
                fit(*rel),
                Space::new().width(FILL),
                control,
            ]
            .spacing(9)
            .align_y(Alignment::Center);
            column![
                button(swap)
                    .padding([10, 4])
                    .width(FILL)
                    .style(style::row)
                    .on_press(Message::Open(id)),
                hairline(),
            ]
            .width(FILL)
            .into()
        };
        let mut grid = column![hairline()];
        for chunk in entries[..shown].chunks(cols) {
            let mut r = row![].spacing(32);
            for e in chunk {
                r = r.push(entry(e));
            }
            for _ in chunk.len()..cols {
                r = r.push(Space::new().width(FILL));
            }
            grid = grid.push(r);
        }
        Some(column![head, grid].spacing(14).into())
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

    /// The category chips over the list: all, then each category with how
    /// many of the apps listed are in it.
    fn categories<'a>(&self, hits: &[search::Hit<'_>]) -> Option<Element<'a, Message>> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for h in hits {
            let Some(c) = &h.app.manifest.category else { continue };
            match counts.iter_mut().find(|(name, _)| name == c) {
                Some((_, n)) => *n += 1,
                None => counts.push((c.clone(), 1)),
            }
        }
        if let Some(c) = &self.category
            && !counts.iter().any(|(name, _)| name == c)
        {
            counts.push((c.clone(), 0));
        }
        if counts.len() < 2 && self.category.is_none() {
            return None;
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let chip = |label: String, n: usize, pick: Option<String>| {
            let active = self.category == pick;
            button(
                row![
                    text(label).size(13),
                    text(n.to_string()).size(12).style(move |t: &Theme| text::Style {
                        color: Some(if active {
                            style::forge(t).on_ink
                        } else {
                            style::faint(t)
                        }),
                    }),
                ]
                .spacing(7)
                .height(FILL)
                .align_y(Alignment::Center),
            )
            .height(32)
            .padding([0, 11])
            .style(style::filter(active))
            .on_press(Message::Category(pick))
        };
        let mut r = row![chip("All".into(), hits.len(), None)].spacing(6);
        for (c, n) in counts {
            r = r.push(chip(capitalize(&c), n, Some(c)));
        }
        Some(r.wrap().vertical_spacing(6).into())
    }

    /// Whether Discover lists `app` under the category picked.
    pub(super) fn in_category(&self, app: &App) -> bool {
        self.category
            .as_deref()
            .is_none_or(|c| app.manifest.category.as_deref() == Some(c))
    }

    pub(super) fn discover(&self) -> Element<'_, Message> {
        let all = search::search(&self.index, &self.query, Some(self.host.platform.os));
        let chips = self.categories(&all);
        let unfiltered = all.len();
        let hits: Vec<_> = all.into_iter().filter(|h| self.in_category(h.app)).collect();
        let category = self.category.as_deref().map(capitalize);
        let search_box = container(
            text_input("Search a program you use, like VS Code, grep or tmux", &self.query)
                .on_input(Message::Query)
                .padding([15, 16])
                .size(16)
                .style(style::search),
        )
        .style(style::search_shadow);
        // "Rust" in the logo orange, its "R" being the Rust logo, as tall as
        // "ust" and on the same baseline (see HEADLINE_LOGO).
        let headline = row![
            headline_word("There’s a", None),
            row![
                container(
                    img::Image::new(RUST_LOGO.clone())
                        .width(HEADLINE_LOGO)
                        .height(HEADLINE_LOGO)
                )
                .padding(iced::Padding {
                    top: HEADLINE_LOGO_TOP,
                    ..iced::Padding::ZERO
                }),
                headline_word("ust", Some(style::ORANGE)),
            ],
            headline_word("alternative for that.", None),
        ]
        .spacing(10)
        .align_y(Alignment::Start)
        .wrap();
        let own = self.query.is_empty().then(|| self.own_update_row()).flatten();
        let mut col = column![column![own, headline, search_box].spacing(16)].spacing(32);
        // A copy run from a download is offered a lasting home instead.
        if self.installable && !self.config.start_menu_answered && self.query.is_empty() {
            col = col.push(panel(
                row![
                    muted(
                        "Install Rustyard on this computer, so it stays in the Start menu and Windows search finds it."
                    )
                    .size(13)
                    .width(FILL),
                    button(text("Not now").size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press(Message::SkipStartMenu),
                    button(text("Install").size(13).font(style::SEMIBOLD))
                        .padding([6, 14])
                        .style(style::primary)
                        .on_press(Message::InstallSelf),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ));
        } else if self.start_menu == Some(Own::Missing) && !self.config.start_menu_answered && self.query.is_empty() {
            col = col.push(panel(
                row![
                    muted("Add Rustyard to the Start menu, so you can search for it?")
                        .size(13)
                        .width(FILL),
                    button(text("Not now").size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press(Message::SkipStartMenu),
                    button(text("Add").size(13).font(style::SEMIBOLD))
                        .padding([6, 14])
                        .style(style::primary)
                        .on_press(Message::StartMenu(true)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ));
        }
        if self.query.is_empty() {
            col = col.push(match self.local_swaps() {
                Some(local) => local,
                None => column![group_title("Popular swaps"), self.swaps()].spacing(14).into(),
            });
        }
        let count = hits.len();
        let header: Element<'_, Message> = if self.query.is_empty() {
            row![
                group_title(category.as_deref().unwrap_or("All applications")),
                text(format!("· {count}"))
                    .size(22)
                    .font(style::SEMIBOLD)
                    .line_height(1.2)
                    .style(|t: &Theme| text::Style {
                        color: Some(style::faint(t)),
                    }),
            ]
            .spacing(7)
            .into()
        } else if hits.is_empty()
            && unfiltered > 0
            && let Some(c) = &category
        {
            muted(format!("No {c} apps match “{}”. Pick All to see the rest.", self.query))
                .size(14)
                .into()
        } else if hits.is_empty() {
            muted(format!(
                "Nothing found for “{}”. Try what the software does, like “search” or “terminal”.",
                self.query
            ))
            .size(14)
            .into()
        } else {
            group_title(&match &category {
                Some(c) => format!("{count} results for “{}” in {c}", self.query),
                None => format!("{count} results for “{}”", self.query),
            })
            .into()
        };
        let (cols, width) = self.columns();
        let cards: Vec<Element<'_, Message>> = hits
            .into_iter()
            .take(self.shown)
            .map(|h| self.card(h.app, h.replaces, width))
            .collect();
        let mut section = column![header].spacing(16);
        if let Some(chips) = chips {
            section = section.push(container(chips).padding(12).width(FILL).style(style::card));
        }
        if count > 0 {
            section =
                section.push(muted(format!("Showing {} of {count} applications", count.min(self.shown))).size(14));
        }
        if !cards.is_empty() {
            section = section.push(grid(cards, cols));
        }
        if count > self.shown {
            section = section.push(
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
                .padding([8, 0]),
            );
        }
        col.push(section).into()
    }

    fn back_label(&self) -> &'static str {
        match self.page {
            Page::Discover => "Discover",
            Page::Installed => "Installed",
            Page::Updates => "Updates",
            Page::Oxidize => "Oxidize",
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
                    wide(format!("Replace {}", self.old_names(id).join(", ")), style::primary)
                        .on_press(Message::Install(vec![id.into()], Intent::Replace))
                        .into(),
                );
                out.push(match (receipt, update) {
                    (None, _) => wide("Install copy", style::secondary)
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
            trail = trail.push(muted(capitalize(c)).size(14)).push(slash());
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
        if app.meta.stars > 0 {
            chips = chips.push(chip(self.stars(app.meta.stars)));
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
        let header = row![self.framed(app.id(), &app.manifest.name, 72.0), about]
            .spacing(20)
            .align_y(Alignment::Start);

        let mut steps = row![].spacing(8).align_y(Alignment::Center);
        for b in self.detail_actions(app) {
            steps = steps.push(b);
        }
        let actions = panel(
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

        let main = column![header, actions, replaces, installs].spacing(32).width(FILL);
        let stack_columns = self.page_width() < 760.0;
        let side = column![self.app_details(app, receipt), donate(app), self.found_here(app)]
            .spacing(16)
            .width(if stack_columns { FILL } else { Length::Fixed(300.0) });
        let body: Element<'_, Message> = if stack_columns {
            column![main, side].spacing(32).into()
        } else {
            row![main, side].spacing(32).align_y(Alignment::Start).into()
        };
        column![trail, body].spacing(24).into()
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
