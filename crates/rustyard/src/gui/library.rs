use super::*;
use iced::widget::column;

const UPDATE_SLOT: f32 = 76.0;
const AUTO_UPDATE_SLOT: f32 = 112.0;
const STAR_SLOT: f32 = 76.0;

fn slot<'a>(width: f32, content: Option<Element<'a, Message>>) -> Element<'a, Message> {
    match content {
        Some(c) => container(c).width(width).align_x(Alignment::End).into(),
        None => Space::new().width(width).into(),
    }
}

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

    pub(super) fn installed_shown(&self) -> Vec<&Receipt> {
        let q = self.installed_query.trim().to_lowercase();
        let mut shown: Vec<&Receipt> = self
            .receipts
            .iter()
            .filter(|r| q.is_empty() || r.name.to_lowercase().contains(&q) || r.id.contains(&q))
            .collect();
        let waiting = |r: &Receipt| !self.updates().iter().any(|u| u.id == r.id);
        shown.sort_by_key(|r| (waiting(r), r.name.to_lowercase()));
        shown
    }

    /// Registry apps a package manager installed without Rustyard, each with
    /// a button to manage it here.
    fn unmanaged_apps(&self) -> Option<Element<'_, Message>> {
        let q = self.installed_query.trim().to_lowercase();
        let mut apps: Vec<(&App, &oxidize::Present)> = self
            .present
            .iter()
            .filter(|p| self.unmanaged(&p.id).is_some())
            .filter_map(|p| Some((self.index.app(&p.id)?, p)))
            .filter(|(a, _)| q.is_empty() || a.manifest.name.to_lowercase().contains(&q) || a.id().contains(&q))
            .collect();
        apps.sort_by_key(|(a, _)| a.manifest.name.to_lowercase());
        let rows: Vec<Element<'_, Message>> = apps
            .into_iter()
            .map(|(app, here)| {
                let (id, name) = (app.id(), &app.manifest.name);
                let info = mouse_area(
                    row![
                        self.framed(id, name, 40.0),
                        column![
                            text(name.clone()).size(15).font(style::SEMIBOLD),
                            muted(format!("{} package `{}`", here.manager.label(), here.package)).size(12.5),
                        ]
                        .spacing(3)
                        .width(FILL)
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center),
                )
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::Open(id.to_string()));
                let action: Element<'_, Message> = match self.busy_label(id) {
                    Some(s) => muted(s).size(13).into(),
                    None => small("Manage", style::secondary)
                        .on_press(Message::Install(vec![id.to_string()], Intent::Copy))
                        .into(),
                };
                row![info, action].spacing(16).align_y(Alignment::Center).into()
            })
            .collect();
        (!rows.is_empty()).then(|| {
            column![
                column![
                    text("Also on this computer").size(17).font(style::SEMIBOLD),
                    muted("Apps from the marketplace that you installed without Rustyard. Manage one to update and uninstall it from here. It stays as it is: nothing is reinstalled.")
                        .size(13.5),
                ]
                .spacing(2),
                list(rows, [12, 8]),
            ]
            .spacing(12)
            .into()
        })
    }

    pub(super) fn installed<'a>(&'a self) -> Element<'a, Message> {
        let sub = match self.receipts.len() {
            0 => "Apps Rustyard installed, ready to open, update or uninstall.".to_string(),
            1 => "1 app Rustyard manages.".to_string(),
            n => format!("{n} apps Rustyard manages."),
        };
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
        let mut top = row![heading("My apps", sub), Space::new().width(FILL), check]
            .spacing(10)
            .align_y(Alignment::End);
        if self.receipts.len() > 1 {
            top = top.push(
                text_input("Filter installed apps", &self.installed_query)
                    .on_input(Message::FilterInstalled)
                    .padding([9, 14])
                    .size(14)
                    .width(240)
                    .style(style::search),
            );
        }
        let waiting: Vec<String> = self
            .updates()
            .iter()
            .filter(|u| self.receipt(&u.id).is_some())
            .map(|u| u.id.clone())
            .collect();
        let mut col = column![top, self.own_update_row()].spacing(22);
        if !waiting.is_empty() {
            let names: Vec<String> = self
                .updates()
                .iter()
                .filter(|u| waiting.contains(&u.id))
                .map(|u| u.name.clone())
                .collect();
            let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
            let rest = names.len().saturating_sub(4);
            let title = match waiting.len() {
                1 => "1 update ready".to_string(),
                n => format!("{n} updates ready"),
            };
            col = col.push(
                container(
                    row![
                        column![
                            text(title).size(17).font(style::SEMIBOLD),
                            muted(if rest > 0 {
                                format!("{shown} and {rest} more")
                            } else {
                                shown
                            })
                            .size(13.5),
                        ]
                        .spacing(2)
                        .width(FILL),
                        button(
                            text(if waiting.len() == 1 { "Update" } else { "Update all" })
                                .size(14)
                                .font(style::SEMIBOLD)
                                .height(FILL)
                                .align_y(Alignment::Center),
                        )
                        .height(40)
                        .padding([0, 20])
                        .style(style::primary)
                        .on_press(Message::Install(waiting, Intent::Update)),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                )
                .padding([16, 20])
                .width(FILL)
                .style(style::callout(true)),
            );
        }
        let unmanaged = self.unmanaged_apps();
        if self.receipts.is_empty() {
            if unmanaged.is_some() {
                return col.push(unmanaged).into();
            }
            return col
                .push(empty(
                    "Nothing installed yet",
                    "Apps you install with Rustyard show up here, ready to open, update or uninstall.",
                    Some(("Explore the marketplace", Message::Nav(Page::Discover))),
                ))
                .into();
        }
        let shown = self.installed_shown();
        if shown.is_empty() {
            col = col.push(muted(format!("No installed app matches “{}”.", self.installed_query)).size(14));
        }
        let mut list_rows = Vec::new();
        for r in shown {
            let update = self.updates().iter().find(|u| u.id == r.id);
            let package = matches!(r.method, Method::Package { .. });
            let mut actions = row![].spacing(8).align_y(Alignment::Center);
            match self.busy_label(&r.id) {
                Some(s) => actions = actions.push(muted(s).size(13)),
                None => {
                    let id = r.id.clone();
                    let auto = self.config.auto_update.contains(&r.id);
                    let can_auto = match r.method {
                        Method::Managed { .. } => true,
                        Method::Assisted { .. } => auto,
                        Method::Package { .. } => false,
                    };
                    actions = actions.push(slot(
                        AUTO_UPDATE_SLOT,
                        if package {
                            Some(
                                small("Stop managing", style::quiet)
                                    .padding(0)
                                    .on_press(Message::StopManaging(id))
                                    .into(),
                            )
                        } else {
                            can_auto.then(|| {
                                checkbox(auto)
                                    .label("Auto-update")
                                    .text_size(12.5)
                                    .on_toggle(move |on| Message::AutoUpdate(id.clone(), on))
                                    .into()
                            })
                        },
                    ));
                    actions = actions.push(slot(
                        STAR_SLOT,
                        self.index.app(&r.id).map(|app| {
                            button(self.stars(app.meta.stars))
                                .padding([4, 6])
                                .style(style::quiet)
                                .on_press(Message::Url(app.manifest.repository.clone()))
                                .into()
                        }),
                    ));
                    actions = actions.push(slot(
                        UPDATE_SLOT,
                        (update.is_some() || package).then(|| {
                            small("Update", if package { style::secondary } else { style::primary })
                                .on_press(Message::Install(vec![r.id.clone()], Intent::Update))
                                .into()
                        }),
                    ));
                    actions = actions
                        .push(small("Open", style::secondary).on_press(Message::Launch(r.id.clone())))
                        .push(small("Uninstall", style::quiet).on_press(Message::AskUninstall(r.id.clone())));
                }
            }
            let mut name = row![
                text(r.name.clone()).size(15).font(style::SEMIBOLD),
                faint(version::display(&r.version).to_string())
                    .size(12)
                    .font(style::MONO),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if let Some(u) = update {
                name = name.push(pill(format!("{} available", version::display(&u.latest)), Tone::Rust));
            }
            let checked = match r.verification {
                Verification::PackageManager => None,
                v if v.is_verified() => Some("Verified"),
                _ => Some("Unverified"),
            };
            let how = rich_text![
                span::<(), _>(r.method.label()),
                span(if checked.is_some() { " · " } else { "" }),
                span(checked.unwrap_or_default()).color(style::tone(&self.theme(), verification_tone(r.verification))),
            ]
            .size(12.5)
            .wrapping(text::Wrapping::None)
            .style(|t: &Theme| text::Style {
                color: Some(style::muted(t)),
            });
            let info = mouse_area(
                row![
                    self.framed(&r.id, &r.name, 40.0),
                    column![
                        name,
                        how,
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
                    .spacing(3)
                    .width(FILL)
                ]
                .spacing(14)
                .align_y(Alignment::Center),
            )
            .interaction(mouse::Interaction::Pointer)
            .on_press(Message::Open(r.id.clone()));
            list_rows.push(row![info, actions].spacing(16).align_y(Alignment::Center).into());
        }
        if !list_rows.is_empty() {
            col = col.push(list(list_rows, [12, 8]));
        }
        col = col.push(unmanaged);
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
}
