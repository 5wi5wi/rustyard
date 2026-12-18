use super::*;
use iced::widget::column;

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
                return button(text("Update").size(13))
                    .padding([6, 14])
                    .style(style::primary)
                    .on_press(Message::Install(vec![id], Intent::Update))
                    .into();
            }
            return button(text("Open").size(13))
                .padding([6, 14])
                .style(style::secondary)
                .on_press(Message::Launch(id))
                .into();
        }
        let available = app.supports(self.host.platform.os) || matches!(self.plans.get(&id), Some(Ok(_)));
        if !available {
            return faint(format!("Not for {}", self.host.platform.os.label()))
                .size(12)
                .into();
        }
        button(text("Install").size(13).font(style::SEMIBOLD))
            .padding([6, 16])
            .style(style::secondary)
            .on_press(Message::Install(vec![id], Intent::Copy))
            .into()
    }

    pub(super) fn platforms<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let here = self.host.platform.os;
        let mut r = row![].spacing(8);
        for os in Os::ALL {
            let label = os.label();
            r = r.push(if app.supports(os) {
                if os == here {
                    text(label).size(11).style(|t: &Theme| text::Style {
                        color: Some(style::accent(t)),
                    })
                } else {
                    muted(label).size(11)
                }
            } else {
                faint(label).size(11)
            });
        }
        r.into()
    }

    pub(super) fn card<'a>(&'a self, app: &'a App, replaces: Option<(String, Relation)>) -> Element<'a, Message> {
        let replaces = replaces.or_else(|| {
            app.manifest
                .alternatives_to
                .first()
                .map(|a| (self.index.incumbent_name(a.name()).to_string(), a.relation()))
        });
        let mut title = row![text(app.manifest.name.clone()).size(15).font(style::BOLD)]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some((name, rel)) = replaces {
            title = title.push(
                muted(match rel {
                    Relation::Direct => format!("replaces {name}"),
                    Relation::Partial => format!("alternative to {name}"),
                })
                .size(12),
            );
        }
        if app.unofficial().is_some() {
            title = title.push(pill("Unofficial", Tone::Warn));
        }
        if app.partial_rust() {
            title = title.push(partly_rust(app));
        }
        if app.new_project() {
            title = title.push(pill("New project", Tone::Warn));
        }
        if self.receipt(app.id()).is_some() {
            title = title.push(badge("Installed", Tone::Patina));
        }
        let mut desc = app.description().to_string();
        if desc.chars().count() > 140 {
            desc = desc.chars().take(139).collect::<String>() + "…";
        }
        // Platforms and versions are left to the app's page.
        let info = row![
            self.tile(app.id(), &app.manifest.name, 40.0),
            column![title, muted(desc).size(13)].spacing(3).width(FILL)
        ]
        .spacing(14)
        .align_y(Alignment::Center);
        // The whole row opens the app; the action button inside takes its
        // own clicks first.
        button(
            row![info, self.stars(app.meta.stars), self.action(app)]
                .spacing(20)
                .align_y(Alignment::Center),
        )
        .padding([10, 12])
        .width(FILL)
        .style(style::row)
        .on_press(Message::Open(app.id().to_string()))
        .into()
    }

    pub(super) fn stars<'a>(&self, n: u64) -> Element<'a, Message> {
        let theme = self.theme();
        rich_text![
            span::<(), _>("★ ").color(style::accent(&theme)),
            span(short_number(n)).color(style::muted(&theme))
        ]
        .size(12)
        .into()
    }

    pub(super) fn local_swaps(&self) -> Option<Element<'_, Message>> {
        let os = self.host.platform.os;
        let found: Vec<(&str, &App, Relation, bool)> = self
            .found
            .as_ref()?
            .iter()
            .filter_map(|f| {
                f.alternatives.iter().find_map(|(id, rel, note)| {
                    let app = self.index.app(id)?;
                    (app.manifest.kind == Kind::Application && app.supports(os)).then_some((
                        f.incumbent.as_str(),
                        app,
                        *rel,
                        note.is_some(),
                    ))
                })
            })
            .collect();
        if found.is_empty() {
            return None;
        }
        // One card per app, however many of the tools here it stands in for
        // (ripgrep for grep, ag and ack). Like Replace, a card shows the
        // direct matches when there are any.
        let mut entries: Vec<(String, &App, Relation, bool)> = Vec::new();
        for (_, app, ..) in &found {
            if entries.iter().any(|(_, a, ..)| a.id() == app.id()) {
                continue;
            }
            let mine: Vec<_> = found.iter().filter(|(_, a, ..)| a.id() == app.id()).collect();
            let rel = if mine.iter().any(|(_, _, r, _)| *r == Relation::Direct) {
                Relation::Direct
            } else {
                Relation::Partial
            };
            let mine: Vec<_> = mine.into_iter().filter(|(_, _, r, _)| *r == rel).collect();
            let names = mine.iter().map(|(inc, ..)| *inc).collect::<Vec<_>>().join(", ");
            entries.push((names, *app, rel, mine.iter().any(|(.., caveat)| *caveat)));
        }
        let todo: Vec<String> = entries
            .iter()
            // Partial ones, and those with a caveat, deserve a look one by one.
            .filter(|(_, a, rel, caveat)| *rel == Relation::Direct && !caveat && self.replaceable(a))
            .map(|(_, a, ..)| a.id().to_string())
            .filter(|id| self.receipt(id).is_none() && !self.busy.contains_key(id.as_str()))
            .collect();
        // eza and lsd both stand in for ls: the first keeps it, and the other
        // is left for the user to replace or install on its own.
        let todo = takeover::one_owner(todo.into_iter().map(|id| {
            let names = self.old_names(&id);
            (id, names)
        }));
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
        const CARD_WIDTH: f32 = 240.0;
        let page = (self.width - (SIDEBAR + 1.0) - 2.0 * PAGE_MARGIN).min(PAGE_WIDTH);
        let cols = ((page / CARD_WIDTH) as usize).clamp(1, 4);
        // Two rows here; the full list is on Oxidize.
        let shown = (cols * 2).min(entries.len());
        let mut head = row![
            column![
                group_title("On this computer"),
                muted(format!("{} tools you use have a Rust alternative.", found.len())).size(13)
            ]
            .spacing(4)
            .width(FILL)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if entries.len() > shown {
            head = head.push(
                button(text(format!("See all {}", found.len())).size(13))
                    .padding([7, 14])
                    .style(style::secondary)
                    .on_press(Message::Nav(Page::Oxidize)),
            );
        }
        if n > 0 {
            head = head.push(
                tooltip(
                    button(text(format!("Replace all ({n})")).size(13).font(style::SEMIBOLD))
                        .padding([7, 16])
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
        let card = |(inc, app, rel, _): &(String, &App, Relation, bool)| -> Element<'_, Message> {
            let id = app.id().to_string();
            let control: Element<'_, Message> = if let Some(state) = self.busy_label(app.id()) {
                muted(state).size(12).into()
            } else if self.receipt(&id).is_some_and(|r| !r.replaces.is_empty()) {
                badge("Replaced", Tone::Patina)
            } else if !self.replaceable(app) && self.receipt(&id).is_some() {
                badge("Installed", Tone::Patina)
            } else if !self.replaceable(app) {
                // A windowed program has no name in the terminal to take over.
                button(text("Install").size(12).font(style::SEMIBOLD))
                    .padding([5, 10])
                    .style(style::secondary)
                    .on_press(Message::Install(vec![id.clone()], Intent::Copy))
                    .into()
            } else {
                // Soft, not orange: a filled button on every card drowns
                // out "Replace all", the one primary action of this section.
                tooltip(
                    button(text("Replace").size(12).font(style::SEMIBOLD))
                        .padding([5, 10])
                        .style(style::secondary)
                        .on_press(Message::Install(vec![id.clone()], Intent::Replace)),
                    container(text(format!("Takes over {}", self.old_names(&id).join(", "))).size(12))
                        .padding([7, 10])
                        .style(style::hint),
                    tooltip::Position::Top,
                )
                .gap(6)
                .into()
            };
            // The whole card opens the app; the control sits top-right.
            let head = row![
                self.tile(app.id(), &app.manifest.name, 36.0),
                column![
                    rich_text![span::<(), _>(inc.to_string()).strikethrough(true)]
                        .size(12)
                        .style(|t: &Theme| text::Style {
                            color: Some(style::faint(t)),
                        }),
                    text(app.manifest.name.clone()).size(15).font(style::BOLD),
                ]
                .spacing(2)
                .width(FILL),
                control,
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            let body = column![head, relation(*rel)].spacing(12);
            button(body)
                .padding(14)
                .width(FILL)
                .style(style::swap)
                .on_press(Message::Open(id))
                .into()
        };
        let mut grid = column![].spacing(10);
        for chunk in entries[..shown].chunks(cols) {
            let mut r = row![].spacing(10);
            for e in chunk {
                r = r.push(card(e));
            }
            for _ in chunk.len()..cols {
                r = r.push(Space::new().width(FILL));
            }
            grid = grid.push(r);
        }
        Some(column![head, grid].spacing(16).into())
    }

    /// Featured swaps: what people replace most, each a shortcut to the
    /// alternative's page.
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
            let card = column![
                rich_text![span::<(), _>(inc.name.clone()).strikethrough(true)]
                    .size(13)
                    .style(|t: &Theme| text::Style {
                        color: Some(style::faint(t)),
                    }),
                text(app.manifest.name.clone()).size(20).font(style::BOLD),
                relation(rel),
            ]
            .spacing(6);
            r = r.push(
                button(card)
                    .width(FILL)
                    .padding(18)
                    .style(style::swap)
                    .on_press(Message::Open(app.id().to_string())),
            );
        }
        r.into()
    }

    pub(super) fn discover(&self) -> Element<'_, Message> {
        let hits = search::search(&self.index, &self.query, Some(self.host.platform.os));
        let search_box = text_input("Search for software you use: VS Code, grep, tmux…", &self.query)
            .on_input(Message::Query)
            .padding([14, 18])
            .size(16)
            .style(style::search);
        let mut col = column![
            Space::new().height(12),
            // "Rust" in the logo orange, its "R" being the Rust logo, as
            // tall as "ust" and on the same baseline (see HEADLINE_LOGO).
            row![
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
                    headline_word("ust", Some(iced::color!(0xfd5501))),
                ]
                .spacing(1),
                headline_word("alternative for that.", None),
            ]
            .spacing(11)
            .align_y(Alignment::Start)
            .wrap(),
            Space::new().height(10),
            search_box,
        ]
        .spacing(10);
        if self.query.is_empty() {
            col = col.push(self.own_update_row().map(panel));
        }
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
            col = col.push(Space::new().height(24));
            col = match self.local_swaps() {
                Some(local) => col.push(local),
                None => col.push(group_title("Popular swaps")).push(self.swaps()),
            };
        }
        let count = hits.len();
        let header = if self.query.is_empty() {
            group_title(&format!("All applications · {count}"))
        } else if hits.is_empty() {
            muted(format!(
                "Nothing found for “{}”. Try what the software does, like “search” or “terminal”.",
                self.query
            ))
            .size(13)
        } else {
            group_title(&format!("{count} results for “{}”", self.query))
        };
        col = col.push(Space::new().height(24)).push(header);
        let cards =
            Column::with_children(hits.into_iter().take(self.shown).map(|h| self.card(h.app, h.replaces))).spacing(2);
        col = col.push(cards);
        if count > self.shown {
            col = col.push(
                container(
                    button(text(format!("Show all {count}")).size(13))
                        .padding([7, 16])
                        .style(style::secondary)
                        .on_press(Message::More),
                )
                .center_x(FILL)
                .padding([8, 0]),
            );
        }
        col.into()
    }

    pub(super) fn detail_view(&self, id: &str) -> Element<'_, Message> {
        let back = button(text("← Back").size(13))
            .style(style::link)
            .padding(0)
            .on_press(Message::Back);
        let Some(app) = self.index.app(id) else {
            return column![back, muted("This application is no longer in the registry.")]
                .spacing(16)
                .into();
        };
        let receipt = self.receipt(id);
        let mut actions = row![].spacing(8).align_y(Alignment::Center);
        let offer = !self.busy.contains_key(id)
            && app.manifest.kind == Kind::Application
            && app.supports(self.host.platform.os)
            && self.replaceable(app);
        if offer {
            actions = actions.push(
                button(
                    text(format!("Replace {}", self.old_names(id).join(", ")))
                        .size(14)
                        .font(style::SEMIBOLD),
                )
                .padding([9, 20])
                .style(style::primary)
                .on_press(Message::Install(vec![id.into()], Intent::Replace)),
            );
        }
        actions = actions.push(if offer && receipt.is_none() {
            button(text("Install copy").size(14).font(style::SEMIBOLD))
                .padding([9, 20])
                .style(style::secondary)
                .on_press(Message::Install(vec![id.into()], Intent::Copy))
                .into()
        } else {
            self.action(app)
        });
        if receipt.is_some() {
            if self.updates().iter().any(|u| u.id == id) {
                actions = actions.push(
                    button(text("Open").size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press(Message::Launch(id.into())),
                );
            }
            if !self.busy.contains_key(id) {
                actions = actions.push(
                    button(text("Uninstall").size(13))
                        .padding([6, 14])
                        .style(style::danger)
                        .on_press(Message::AskUninstall(id.into())),
                );
            }
        }
        actions = actions.push(star(
            star_label("★ Star on GitHub", app.meta.stars),
            &app.manifest.repository,
        ));
        if let Some(h) = &app.meta.homepage {
            actions = actions.push(
                button(text("Website").size(13))
                    .padding([6, 14])
                    .style(style::secondary)
                    .on_press(Message::Url(h.clone())),
            );
        }

        let mut kind_row = row![badge(app.manifest.kind.label(), Tone::Neutral)]
            .spacing(6)
            .align_y(Alignment::Center);
        if let Some(c) = &app.manifest.category {
            kind_row = kind_row.push(faint("·").size(12));
            kind_row = kind_row.push(badge(capitalize(c), Tone::Neutral));
        }
        if app.meta.archived {
            kind_row = kind_row.push(badge("Archived", Tone::Warn));
        }
        if app.unofficial().is_some() {
            kind_row = kind_row.push(pill("Unofficial", Tone::Warn));
        }
        if app.partial_rust() {
            kind_row = kind_row.push(partly_rust(app));
        }
        if app.new_project() {
            kind_row = kind_row.push(pill("New project", Tone::Warn));
        }
        let mut about = column![
            text(app.manifest.name.clone()).size(28).font(style::BOLD),
            kind_row,
            muted(app.description()).size(14)
        ]
        .spacing(6)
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
        // Someone who has it is the most likely to star it.
        if receipt.is_some() {
            about = about.push(
                row![
                    faint(format!(
                        "Using {}? A star on GitHub tells its developers it helped.",
                        app.manifest.name
                    ))
                    .size(12),
                    button(text("Star it").size(12))
                        .padding(0)
                        .style(style::link)
                        .on_press(Message::Url(app.manifest.repository.clone())),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .wrap(),
            );
        }
        let header = row![self.tile(app.id(), &app.manifest.name, 72.0), about,]
            .spacing(18)
            .align_y(Alignment::Center);

        let fact = |k: &'static str, v: String| row![faint(k).size(12).width(120), text(v).size(13)].spacing(8);
        let facts = column![
            fact(
                "Latest version",
                app.meta
                    .latest_version
                    .as_deref()
                    .map(version::display)
                    .unwrap_or("–")
                    .to_string()
            ),
            fact(
                "Installed",
                receipt
                    .map(|r| match &r.method {
                        Method::Package { manager, .. } => format!("With {}", manager.label()),
                        _ => version::display(&r.version).to_string(),
                    })
                    .unwrap_or_else(|| "No".into())
            ),
            row![
                faint("Source code").size(12).width(120),
                button(text(app.manifest.repository.trim_start_matches("https://").to_string()).size(13))
                    .padding(0)
                    .style(style::link)
                    .on_press(Message::Url(app.manifest.repository.clone())),
            ]
            .spacing(8),
            fact("License", app.meta.license.clone().unwrap_or_else(|| "–".into())),
            fact("GitHub stars", short_number(app.meta.stars)),
            fact("Rust share", format!("{}% of the code", app.meta.rust_percent)),
            fact(
                "Last activity",
                app.meta
                    .pushed_at
                    .as_deref()
                    .map(|d| d.get(..10).unwrap_or(d))
                    .unwrap_or("–")
                    .to_string()
            ),
        ]
        .spacing(6);
        let managers = app.manifest.managers();
        let mut platforms = column![faint("Platforms").size(12), self.platforms(app)].spacing(6);
        if !managers.is_empty() {
            let (here, other): (Vec<Manager>, Vec<Manager>) = managers.into_iter().partition(|m| self.host.has(*m));
            let names = |v: Vec<Manager>| v.iter().map(|m| m.label()).collect::<Vec<_>>().join(", ");
            platforms = platforms
                .push(Space::new().height(6))
                .push(faint("Package managers").size(12));
            if !here.is_empty() {
                platforms = platforms.push(
                    row![text(names(here)).size(13), badge("On this computer", Tone::Patina)]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .wrap(),
                );
            }
            if !other.is_empty() {
                platforms = platforms.push(muted(names(other)).size(13));
            }
        }

        let mut replaces = column![group_title("Replaces")].spacing(10);
        if app.manifest.alternatives_to.is_empty() {
            replaces = replaces.push(muted("No mapping listed.").size(13));
        }
        for alt in &app.manifest.alternatives_to {
            let mut c = column![
                row![
                    text(self.index.incumbent_name(alt.name()).to_string())
                        .size(14)
                        .font(style::SEMIBOLD),
                    relation(alt.relation())
                ]
                .spacing(12)
                .align_y(Alignment::Center)
            ]
            .spacing(3);
            if let Some(n) = alt.notes() {
                c = c.push(muted(n.to_string()).size(13));
            }
            replaces = replaces.push(c);
        }

        let mut col = column![
            back,
            header,
            actions,
            receipt.filter(|r| !r.replaces.is_empty()).map(|r| self.replaced(r)),
            Space::new().height(4),
            panel(row![facts.width(FILL), platforms.width(FILL)].spacing(24)),
            panel(replaces),
        ]
        .spacing(16);

        let tech_toggle = button(
            text(if self.show_tech {
                "Hide technical details"
            } else {
                "Show technical details"
            })
            .size(13),
        )
        .style(style::link)
        .padding(0)
        .on_press(Message::ToggleTech);
        col = col.push(tech_toggle);
        if self.show_tech {
            col = col.push(self.technical(app, receipt));
        }
        col.push(
            faint("Rustyard checks where software comes from, not what it does. Being open source or written in Rust does not make software safe.")
                .size(11),
        )
        .into()
    }

    pub(super) fn technical<'a>(&'a self, app: &'a App, receipt: Option<&'a Receipt>) -> Element<'a, Message> {
        let mono = |s: String| text(s).size(12).font(style::MONO);
        let mut c = column![].spacing(4);
        match self.plans.get(app.id()) {
            None => c = c.push(muted("Working out how to install on this computer…").size(12)),
            Some(Err(e)) => c = c.push(mono(format!("install: {e}"))),
            Some(Ok(p)) => {
                c = c.push(mono(format!("method:       {}", p.method_label())));
                match &p.action {
                    Action::Download {
                        url, file_name, size, ..
                    } => {
                        c = c.push(mono(format!("asset:        {file_name} ({size} bytes)")));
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
        c = c.push(mono(format!("platform:     {}", self.host.platform)));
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
        container(c).padding(14).width(FILL).style(style::code).into()
    }
}
