use super::*;
use iced::widget::column;

const UPDATE_SLOT: f32 = 76.0;
const AUTO_UPDATE_SLOT: f32 = 112.0;
const STAR_SLOT: f32 = 84.0;

/// One quiet line about Rustyard itself: an orange mark, what happened, and
/// the step to take, with the details beside the mouse.
fn notice<'a>(
    headline: String,
    aside: Option<String>,
    act: Option<(String, Option<Message>)>,
    detail: Option<String>,
) -> Element<'a, Message> {
    let action: Option<Element<'a, Message>> = act.map(|(label, message)| {
        let link = button(text(format!("{label} \u{2192}")).size(13).font(style::SEMIBOLD))
            .padding(0)
            .style(style::link)
            .on_press_maybe(message);
        match detail {
            Some(d) => tooltip(
                link,
                container(text(d).size(12))
                    .padding([7, 10])
                    .max_width(360)
                    .style(style::hint),
                tooltip::Position::Bottom,
            )
            .gap(8)
            .snap_within_viewport(true)
            .into(),
            None => link.into(),
        }
    });
    container(
        row![
            container(Space::new()).width(7).height(7).style(style::mark),
            text(headline).size(13).font(style::SEMIBOLD),
            aside.map(|a| muted(a).size(13)),
            action.map(|a| container(a).padding(iced::Padding::ZERO.left(6))),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([7, 16])
    .style(style::notice)
    .into()
}

impl Rustyard {
    /// One line about a newer Rustyard, with the step to take, and how the
    /// update goes once it runs.
    pub(super) fn own_update_row(&self) -> Option<Element<'_, Message>> {
        let head = self.own_update_head()?;
        Some(match &self.own_run {
            Some(run) => column![head, run.view()].spacing(12).into(),
            None => head,
        })
    }

    fn own_update_head(&self) -> Option<Element<'_, Message>> {
        if self.own_update == OwnUpdate::Done {
            let restart = self.busy.is_empty().then_some(Message::Restart);
            return Some(notice(
                "Rustyard is updated".into(),
                None,
                Some(("Restart".into(), restart)),
                None,
            ));
        }
        let new = version::display(&self.own_release()?.version);
        let running = self.own_update == OwnUpdate::Running;
        let headline = format!("Rustyard {new} is out");
        let have = format!("You have {VERSION}");
        let Some(managed) = self.own_managed() else {
            let act = (!running).then(|| ("Update".to_string(), Some(Message::UpdateSelf)));
            return Some(notice(headline, Some(have), act, None));
        };
        let mut why = managed.advice.to_string();
        if managed.admin && managed.package.is_some() {
            why.push_str(" macOS asks for your administrator password to replace it.");
        }
        let (act, detail) = match (managed.package, &managed.command) {
            (Some((manager, _)), command) => (
                (!running).then(|| (format!("Update with {}", manager.label()), Some(Message::UpdateSelf))),
                match command {
                    Some(c) => format!("{why}\nRuns {c}"),
                    None => why,
                },
            ),
            (None, Some(command)) => (
                Some(("Copy update command".to_string(), Some(Message::Copy(command.clone())))),
                format!("{why}\n{command}"),
            ),
            (None, None) => (
                Some((
                    "Open release page".to_string(),
                    Some(Message::Url(self_update::RELEASES.into())),
                )),
                why,
            ),
        };
        Some(notice(headline, Some(have), act, Some(detail)))
    }

    /// What an app replaced, and the way back.
    pub(super) fn replaced<'a>(&self, r: &'a Receipt) -> Element<'a, Message> {
        let names = |mode| {
            let v: Vec<&str> = r
                .replaces
                .iter()
                .filter(|t| t.mode == mode)
                .map(|t| t.command.as_str())
                .collect();
            (!v.is_empty()).then(|| v.join(", "))
        };
        let mut line = row![].spacing(8).align_y(Alignment::Center);
        if let Some(n) = names(NameMode::Redirect) {
            line = line.push(muted(format!("Replaces {n}: the old name opens {}.", r.name)).size(12));
        }
        if let Some(n) = names(NameMode::Retire) {
            line = line.push(muted(format!("Replaces {n}: the old name is retired.")).size(12));
        }
        if !self.busy.contains_key(&r.id) {
            line = line.push(
                button(text("Undo").size(12))
                    .padding(0)
                    .style(style::link)
                    .on_press(Message::Restore(r.id.clone())),
            );
        }
        line.into()
    }

    pub(super) fn installed<'a>(&'a self) -> Element<'a, Message> {
        let sub = match self.receipts.len() {
            0 => "Applications Rustyard installed and keeps track of.".to_string(),
            1 => "1 application Rustyard installed and keeps track of.".to_string(),
            n => format!("{n} applications Rustyard installed and keeps track of."),
        };
        let mut col = column![heading("Installed", sub)].spacing(22);
        if self.receipts.is_empty() {
            return col
                .push(empty(
                    "Nothing installed yet",
                    "Apps you install with Rustyard show up here, ready to open, update or uninstall.",
                    Some(("Browse apps", Message::Nav(Page::Discover))),
                ))
                .into();
        }
        let mut list_rows = Vec::new();
        for r in &self.receipts {
            let busy = self.busy_label(&r.id);
            let mut actions = row![].spacing(8).align_y(Alignment::Center);
            match busy {
                Some(s) => actions = actions.push(muted(s).size(13)),
                None => {
                    let slot = |width: f32, content: Option<Element<'a, Message>>| -> Element<'a, Message> {
                        match content {
                            Some(c) => container(c).width(width).align_x(Alignment::End).into(),
                            None => Space::new().width(width).into(),
                        }
                    };
                    let has_update =
                        matches!(r.method, Method::Package { .. }) || self.updates().iter().any(|u| u.id == r.id);
                    let update_style: ButtonStyle = if matches!(r.method, Method::Package { .. }) {
                        style::secondary
                    } else {
                        style::primary
                    };
                    actions = actions.push(slot(
                        UPDATE_SLOT,
                        has_update.then(|| {
                            small("Update", update_style)
                                .on_press(Message::Install(vec![r.id.clone()], Intent::Update))
                                .into()
                        }),
                    ));
                    let id = r.id.clone();
                    actions = actions.push(slot(
                        AUTO_UPDATE_SLOT,
                        (!matches!(r.method, Method::Package { .. })).then(|| {
                            checkbox(self.config.auto_update.contains(&r.id))
                                .label("Auto-update")
                                .text_size(12.5)
                                .on_toggle(move |on| Message::AutoUpdate(id.clone(), on))
                                .into()
                        }),
                    ));
                    actions = actions.push(slot(
                        STAR_SLOT,
                        self.index.app(&r.id).map(|app| {
                            small(star_label("★", app.meta.stars), style::secondary)
                                .width(FILL)
                                .on_press(Message::Url(app.manifest.repository.clone()))
                                .into()
                        }),
                    ));
                    actions = actions
                        .push(small("Open", style::secondary).on_press(Message::Launch(r.id.clone())))
                        .push(small("Uninstall", style::secondary).on_press(Message::AskUninstall(r.id.clone())));
                }
            }
            let info = mouse_area(
                row![
                    self.framed(&r.id, &r.name, 40.0),
                    column![
                        row![
                            text(r.name.clone()).size(15).font(style::SEMIBOLD),
                            faint(version::display(&r.version).to_string())
                                .size(12)
                                .font(style::MONO),
                            badge(r.verification.label(), verification_tone(r.verification))
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                        muted(r.method.label()).size(13),
                        (!r.replaces.is_empty()).then(|| self.replaced(r)),
                        self.index
                            .block(&r.id, Some(&r.version), r.sha256.as_deref())
                            .map(|b| row![
                                badge("Pulled from Rustyard", Tone::Danger),
                                text(format!("{} Uninstall it.", b.reason)).size(12),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center)),
                    ]
                    .spacing(2)
                    .width(FILL)
                ]
                .spacing(14)
                .align_y(Alignment::Center),
            )
            .interaction(mouse::Interaction::Pointer)
            .on_press(Message::Open(r.id.clone()));
            list_rows.push(row![info, actions].spacing(16).align_y(Alignment::Center).into());
        }
        col = col.push(list(list_rows, [13, 8]));
        if !pathenv::bin_on_path(&self.paths) && self.receipts.iter().any(|r| !r.executables.is_empty()) {
            col = col.push(
                row![
                    muted(format!(
                        "Terminal programs are in {}, which is not on your PATH.",
                        self.paths.bin.display()
                    ))
                    .size(13)
                    .width(FILL),
                    small("Add to PATH", style::secondary).on_press(Message::AddPath)
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
            if let Some(s) = &self.path_status {
                col = col.push(muted(s.clone()).size(12.5));
            }
        } else if self.receipts.iter().any(|r| !r.executables.is_empty()) {
            col = col.push(
                faint(format!(
                    "Command-line tools are on your PATH in {}.",
                    self.paths.bin.display()
                ))
                .size(12.5),
            );
        }
        col.into()
    }

    pub(super) fn updates_view(&self) -> Element<'_, Message> {
        let updates = self.updates();
        let check = button(
            text(if self.syncing {
                "Checking…"
            } else {
                "Check for updates"
            })
            .size(13.5)
            .font(style::MEDIUM)
            .align_y(Alignment::Center),
        )
        .height(36)
        .padding([0, 14])
        .style(style::secondary)
        .on_press_maybe((!self.syncing).then_some(Message::Sync));
        let mut top = row![
            heading("Updates", "New versions of applications Rustyard installed."),
            Space::new().width(FILL),
            check
        ]
        .spacing(8)
        .align_y(Alignment::End);
        if !updates.is_empty() {
            let ids: Vec<String> = updates.iter().map(|u| u.id.clone()).collect();
            top = top.push(
                button(
                    text("Update all")
                        .size(14)
                        .font(style::MEDIUM)
                        .align_y(Alignment::Center),
                )
                .height(36)
                .padding([0, 16])
                .style(style::primary)
                .on_press(Message::Install(ids, Intent::Update)),
            );
        }
        let mut col = column![top].spacing(22);
        let own = self.own_update_row();
        if updates.is_empty() && own.is_none() {
            col = col.push(empty(
                "Everything is up to date",
                "New versions of the apps Rustyard installed show up here.",
                None,
            ));
        }
        col = col.push(own);
        let mut rows = Vec::new();
        for u in updates {
            let Some(app) = self.index.app(&u.id) else { continue };
            let through = match self.receipt(&u.id).map(|r| &r.method) {
                Some(Method::Package { manager, .. }) => format!(" · through {}", manager.label()),
                _ => String::new(),
            };
            rows.push(
                row![
                    self.framed(&u.id, &u.name, 40.0),
                    column![
                        text(u.name.clone()).size(15).font(style::SEMIBOLD),
                        rich_text![
                            span::<(), _>(format!("{} \u{2192} ", version::display(&u.installed))),
                            span(version::display(&u.latest).to_string()).color(self.theme().palette().success),
                            span(through),
                        ]
                        .size(12.5)
                        .font(style::MONO)
                        .style(|t: &Theme| text::Style {
                            color: Some(style::muted(t)),
                        }),
                    ]
                    .spacing(2)
                    .width(FILL),
                    self.action(app),
                ]
                .spacing(16)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        if !rows.is_empty() {
            col = col.push(list(rows, [13, 8]));
        }
        col.push(faint(format!("Registry {}.", self.sync_status)).size(12.5))
            .into()
    }
}
