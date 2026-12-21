use super::*;
use iced::widget::column;
use rustyard_core::credits;

impl Rustyard {
    pub(super) fn settings(&self) -> Element<'_, Message> {
        let segment = |label: &'static str, c: ThemeChoice| {
            button(text(label).size(13))
                .padding([5, 14])
                .style(style::segment(self.config.theme == c))
                .on_press(Message::SetTheme(c))
        };
        let segments = container(
            row![
                segment("System", ThemeChoice::System),
                segment("Dark", ThemeChoice::Dark),
                segment("Light", ThemeChoice::Light)
            ]
            .spacing(2),
        )
        .padding(3)
        .style(style::segments);
        let setting = |title: String, notes: Vec<text::Text<'static>>, control: Option<Element<'static, Message>>| {
            let mut info = column![text(title).size(14.5).font(style::SEMIBOLD)]
                .spacing(2)
                .width(FILL);
            for n in notes {
                info = info.push(n);
            }
            let mut r = row![info].spacing(16).align_y(Alignment::Center);
            if let Some(c) = control {
                r = r.push(c);
            }
            Element::from(r)
        };
        // Homebrew formulae and casks are two managers with one name.
        let mut labels: Vec<&str> = self.host.managers().iter().map(|m| m.label()).collect();
        labels.dedup();
        let managers = if labels.is_empty() {
            "none".to_string()
        } else {
            labels.join(", ")
        };
        let path_control: Element<'static, Message> = if pathenv::bin_on_path(&self.paths) {
            badge("On PATH", Tone::Patina)
        } else {
            button(text("Add to PATH").size(13))
                .padding([6, 14])
                .style(style::secondary)
                .on_press(Message::AddPath)
                .into()
        };
        let mut path_notes = vec![faint(self.paths.bin.display().to_string()).size(12).font(style::MONO)];
        if let Some(s) = &self.path_status {
            path_notes.push(muted(s.clone()).size(12));
        }
        let start_menu = self.start_menu.map(|state| {
            let (what, action) = match state {
                Own::Missing | Own::Broken => ("Rustyard is not in the Start menu.", Some(("Add to Start menu", true))),
                Own::Here => ("Rustyard is in the Start menu.", Some(("Remove", false))),
                Own::Elsewhere => (
                    "The Start menu opens another copy of Rustyard.",
                    Some(("Use this copy", true)),
                ),
                Own::Scoop => ("Scoop put Rustyard in the Start menu, under Scoop Apps.", None),
            };
            setting(
                "Start menu".into(),
                vec![muted(what).size(12)],
                action.map(|(label, on)| {
                    button(text(label).size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press(Message::StartMenu(on))
                        .into()
                }),
            )
        });
        // Its own line, since some computers have many package managers.
        let choice = self.config.install_with;
        // A chosen manager stays visible when it has gone.
        let missing = choice.filter(|m| !self.host.has(*m));
        let mut tools = Manager::tools(self.host.managers());
        tools.extend(missing);
        let way = |label: &'static str, to: Option<Manager>| {
            let chosen = match (choice, to) {
                (Some(a), Some(b)) => a.same_tool(b),
                (a, b) => a.is_none() && b.is_none(),
            };
            button(text(label).size(13))
                .padding([5, 14])
                .style(style::segment(chosen))
                .on_press(Message::InstallWith(to))
        };
        let mut ways = row![way("Direct download", None)].spacing(2);
        for m in tools {
            ways = ways.push(way(m.label(), Some(m)));
        }
        let about = match (choice, missing) {
            (None, _) => "Rustyard downloads from the project itself, and checks the file when there is a checksum to check it against.".to_string(),
            (_, Some(m)) => format!("{} is not on this computer, so apps are downloaded directly.", m.label()),
            (Some(m), _) => format!(
                "{0} does the download and any checks, not Rustyard. If {0} does not have an app, it is downloaded directly; Rustyard tells you before it installs.{1}",
                m.label(),
                if m == Manager::Cargo { " Cargo builds apps from source, which is slow." } else { "" }
            ),
        };
        let install_with = column![
            setting(
                "Install new apps with".into(),
                vec![muted(format!("{about} Apps you already have are not changed.")).size(12)],
                None,
            ),
            container(ways.wrap()).padding(3).style(style::segments),
        ]
        .spacing(10);
        let mut installation = vec![
            install_with.into(),
            setting(
                "Use package managers on this computer".into(),
                vec![
                    muted(format!(
                        "When no direct download fits. Found: {managers}. Rustyard never installs a package manager."
                    ))
                    .size(12),
                ],
                Some(
                    checkbox(self.config.use_package_managers)
                        .on_toggle(Message::UsePackageManagers)
                        .into(),
                ),
            ),
            setting("Install location".into(), path_notes, Some(path_control)),
        ];
        installation.extend(start_menu);
        let auto_update: Element<'static, Message> = match self.own_managed() {
            Some(m) => setting("Updates".into(), vec![muted(m.sentence()).size(12)], None),
            None => setting(
                "Update Rustyard automatically".into(),
                vec![muted("Installs new versions of Rustyard when they come out.").size(12)],
                Some(
                    checkbox(self.config.auto_update.contains(self_update::ID))
                        .on_toggle(|on| Message::AutoUpdate(self_update::ID.into(), on))
                        .into(),
                ),
            ),
        };
        column![
            heading(
                "Settings",
                "Rustyard has no accounts, no telemetry and no background service."
            ),
            Space::new().height(4),
            caps("Appearance"),
            group(vec![setting("Theme".into(), vec![], Some(segments.into()))]),
            Space::new().height(4),
            caps("Oxidize"),
            group(vec![setting(
                "Walk through Oxidize again".into(),
                vec![muted("Look for programs here with a Rust version, and pick which to swap in.").size(12)],
                Some(
                    button(text("Start").size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press(Message::Onboard(onboard::Act::Open))
                        .into()
                ),
            )]),
            Space::new().height(4),
            caps("Installation"),
            group(installation),
            Space::new().height(4),
            caps("Registry"),
            group(vec![setting(
                format!("{} applications", self.index.apps.len()),
                vec![
                    muted(format!(
                        "{}, generated {}",
                        capitalize(&self.sync_status),
                        dates::day(&self.index.generated_at).as_deref().unwrap_or("–")
                    ))
                    .size(12),
                    faint(self.config.registry_url.clone()).size(11).font(style::MONO),
                ],
                Some(
                    button(text(if self.syncing { "Syncing…" } else { "Sync now" }).size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press_maybe((!self.syncing).then_some(Message::Sync))
                        .into()
                ),
            )]),
            Space::new().height(4),
            caps("About"),
            group(vec![
                auto_update,
                setting(
                    "Made a Rust app?".into(),
                    vec![muted("Port your tool to Rust and list it in Rustyard.").size(12)],
                    Some(
                        button(text("How to list your app \u{2192}").size(13).font(style::SEMIBOLD))
                            .padding(0)
                            .style(style::link)
                            .on_press(Message::Nav(Page::Port))
                            .into()
                    ),
                ),
                setting(
                    "Questions or ideas?".into(),
                    vec![muted("Get help, suggest apps or just chat with us and other users.").size(12)],
                    Some(
                        button(text("Join our Discord \u{2192}").size(13).font(style::SEMIBOLD))
                            .padding(0)
                            .style(style::link)
                            .on_press(Message::Url(DISCORD.to_string()))
                            .into()
                    ),
                ),
                setting(
                    format!("Rustyard {VERSION}"),
                    vec![
                        muted(format!("MIT license · {}", self.host.platform)).size(12),
                        faint(self.paths.data.display().to_string()).size(11).font(style::MONO),
                        // CC-BY asks for credit where the logo is distributed.
                        faint(
                            "Rust logo © Rust Foundation, CC-BY 4.0, from rust-lang/rust-artwork (converted to PNG and recoloured). \
                             Rustyard is not affiliated with or endorsed by the Rust Foundation."
                        )
                        .size(11),
                        faint("Geist and Geist Mono by Vercel, SIL Open Font License 1.1.").size(11),
                    ],
                    Some(star("Star Rustyard", REPO).into()),
                ),
                self.credits(),
            ]),
        ]
        .spacing(12)
        .into()
    }

    /// Who makes Rustyard: a name per line with links to their profiles.
    fn credits(&self) -> Element<'static, Message> {
        let link = |label: &'static str, url: &'static str| {
            button(text(label).size(12))
                .padding(0)
                .style(style::link)
                .on_press(Message::Url(url.into()))
        };
        let mut people = column![
            text("Made by").size(14.5).font(style::SEMIBOLD),
            muted(credits::summary()).size(12)
        ]
        .spacing(6);
        for p in credits::PEOPLE {
            let mut r = row![text(p.name).size(13).width(180)]
                .spacing(12)
                .align_y(Alignment::Center);
            if let Some(l) = p.linkedin {
                r = r.push(link("LinkedIn", l));
            }
            r = r.push(link("GitHub", p.github));
            people = people.push(r);
        }
        people.into()
    }
}
