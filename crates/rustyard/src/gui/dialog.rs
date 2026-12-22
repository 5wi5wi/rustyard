use super::*;
use iced::widget::column;

/// What happens to an app's old names, as shown in its row.
fn effect(choice: Choice, names: &[String], new: &str) -> String {
    let old = names.join(", ");
    match choice {
        Choice::Redirect => format!("{old} \u{2192} {new}"),
        Choice::Retire => format!("{old} retired \u{2192} {new}"),
        Choice::Alongside => format!("next to {old}"),
    }
}

/// "eza takes ls.", for names another app in the dialog takes over.
fn elsewhere(held: &[(String, String)]) -> String {
    let mut by: Vec<(&str, Vec<&str>)> = Vec::new();
    for (name, owner) in held {
        match by.iter_mut().find(|(o, _)| o == owner) {
            Some((_, names)) => names.push(name),
            None => by.push((owner, vec![name])),
        }
    }
    by.iter()
        .map(|(owner, names)| format!("{owner} takes {}.", names.join(", ")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn replace_title(apps: usize, replacing: usize) -> String {
    match replacing {
        n if n == apps => format!("Replace {n} tools?"),
        1 => format!("Install {apps} apps, 1 as a replacement?"),
        n => format!("Install {apps} apps, {n} as replacements?"),
    }
}

pub(super) fn warn<'a>(s: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(s).size(12).style(|t: &Theme| text::Style {
        color: Some(t.palette().warning),
    })
}

impl Rustyard {
    /// The small control that picks what one app does with its old names.
    /// A dot marks the recommended choice.
    fn choice_control<'a>(&self, i: usize, choices: &Choices) -> Element<'a, Message> {
        let row_ = &choices.rows[i];
        let mut options = vec![(Choice::Redirect, format!("Opens {}", row_.name))];
        if row_.alongside {
            options.push((Choice::Alongside, "Alongside".to_string()));
        }
        options.push((
            Choice::Retire,
            match row_.names.as_slice() {
                [one] => format!("Retire {one}"),
                _ => "Retire".to_string(),
            },
        ));
        let mut seg = row![].spacing(2);
        for (choice, label) in options {
            let mut content = row![text(label).size(12)].spacing(5).align_y(Alignment::Center);
            if choice == row_.recommended {
                content = content.push(container(Space::new()).width(5).height(5).style(style::meter));
            }
            seg = seg.push(
                button(content)
                    .padding([4, 9])
                    .style(style::segment(row_.choice == choice))
                    .on_press(Message::Choose(i, choice)),
            );
        }
        container(seg).padding(2).style(style::segments).into()
    }

    /// One app in a confirmation: its logo and name, a line of facts, its
    /// choice on the right when it has one, and anything else to know below.
    fn dialog_row<'a>(
        &self,
        id: &str,
        name: &str,
        badge: Option<Element<'a, Message>>,
        facts: Element<'a, Message>,
        control: Option<Element<'a, Message>>,
        extra: Vec<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let head = row![
            self.tile(id, name, 32.0),
            column![
                row![text(name.to_string()).size(14).font(style::SEMIBOLD)]
                    .push(badge)
                    .spacing(8)
                    .align_y(Alignment::Center),
                facts
            ]
            .spacing(2)
            .width(FILL),
        ]
        .push(control)
        .spacing(12)
        .align_y(Alignment::Center);
        let mut col = column![head].spacing(2);
        if !extra.is_empty() {
            // Under the name, clear of the logo.
            col = col.push(row![Space::new().width(32), Column::with_children(extra).spacing(4)].spacing(12));
        }
        col.into()
    }

    /// The facts line: what the old names do and the download's size, as
    /// `ls → eza · 1.4 MB`.
    fn facts<'a>(&self, effect: Option<String>, plan: Option<&Plan>) -> Element<'a, Message> {
        let theme = self.theme();
        let (muted_c, sep) = (style::muted(&theme), " \u{b7} ");
        let mut parts: Vec<iced::widget::text::Span<'a, (), iced::Font>> = Vec::new();
        let mut push = |s: String, c: iced::Color| {
            if !parts.is_empty() {
                parts.push(span(sep).color(style::faint(&theme)));
            }
            parts.push(span(s).color(c));
        };
        if let Some(e) = effect {
            push(e, muted_c);
        }
        if let Some(p) = plan {
            match &p.action {
                Action::Download { size, .. } if *size > 0 => {
                    push(format!("{:.1} MB", *size as f64 / 1_048_576.0), muted_c);
                }
                Action::Download { .. } => {}
                Action::Package { manager, .. } => push(format!("with {}", manager.label()), muted_c),
            }
        }
        rich_text(parts).size(12).into()
    }

    /// Who checked the download, short beside the name; the full label and
    /// what will happen show while the mouse is over it.
    fn verification_badge<'a>(&self, p: &Plan) -> Element<'a, Message> {
        let short = match p.verification {
            Verification::PackageManager => "package manager",
            v if v.is_verified() => "verified",
            _ => "not verified",
        };
        tooltip(
            badge(short, verification_tone(p.verification)),
            container(text(format!("{}\n{}", p.verification.label(), p.summary())).size(12))
                .padding([7, 10])
                .max_width(360)
                .style(style::hint),
            tooltip::Position::Top,
        )
        .gap(6)
        .into()
    }

    /// The short explanation under a Replace list, and what stops it working.
    fn replace_footer<'a>(&self, blocked: &Option<String>) -> Element<'a, Message> {
        let theme = self.theme();
        let mut col = column![
            rich_text![
                span::<(), _>("\u{25cf} ").color(style::accent(&theme)),
                span("Recommended. Only names typed in a terminal change: the old programs stay installed, scripts keep using them, and you can undo this any time.")
                    .color(style::faint(&theme)),
            ]
            .size(12)
        ]
        .spacing(8);
        if blocked.is_some() {
            col = col.push(
                row![
                    warn(super::actions::short_blocked()).width(FILL),
                    button(text("Copy the command").size(12))
                        .padding(0)
                        .style(style::link)
                        .on_press(Message::Copy(replace::ALLOW_COMMAND.into())),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    fn buttons<'a>(&self, verb: &str, danger: bool) -> Element<'a, Message> {
        row![
            Space::new().width(FILL),
            button(text("Cancel").size(13))
                .padding([6, 14])
                .style(style::secondary)
                .on_press(Message::Cancel),
            button(text(verb.to_string()).size(13))
                .padding([6, 18])
                .style(if danger { style::danger } else { style::primary })
                .on_press(Message::Confirm),
        ]
        .spacing(8)
        .into()
    }

    pub(super) fn dialog_view(&self, d: &Dialog) -> Element<'_, Message> {
        match d {
            Dialog::Install {
                plans,
                update,
                add_path,
                choices,
                blocked,
            } => {
                let replacing = choices.as_ref().is_some_and(|c| !c.all_alongside());
                let adopting = plans.iter().all(Plan::adopts);
                let taking = choices.as_ref().map_or(0, |c| c.takeovers().len());
                let verb = match (update, replacing) {
                    (true, _) => "Update",
                    _ if replacing && taking < plans.len() => "Install",
                    (_, true) => "Replace",
                    _ if adopting => "Manage with Rustyard",
                    _ => "Install",
                };
                let title = match (plans.as_slice(), choices) {
                    ([p], Some(c)) if replacing => {
                        format!("Replace {} with {}?", c.taken(0).join(", "), p.name)
                    }
                    (_, Some(_)) if replacing => replace_title(plans.len(), taking),
                    ([p], _) if adopting => format!("Let Rustyard manage {}?", p.name),
                    _ if adopting => format!("Let Rustyard manage {} apps?", plans.len()),
                    ([p], _) => format!("{verb} {}?", version::titled(&p.name, &p.version)),
                    _ => format!("{verb} {} apps?", plans.len()),
                };
                let mut col = column![text(title).size(20).font(style::SEMIBOLD)].spacing(16);
                let mut list = column![].spacing(14);
                for (i, p) in plans.iter().enumerate() {
                    let row_ = choices.as_ref().and_then(|c| c.rows.get(i).filter(|r| r.id == p.id));
                    let mut extra: Vec<Element<'_, Message>> = Vec::new();
                    let mut effect_ = None;
                    let mut control = None;
                    if let (Some(c), Some(r)) = (choices, row_) {
                        if r.open() {
                            let held = c.held(i);
                            let names = match r.choice {
                                Choice::Alongside => r.names.clone(),
                                _ => c.taken(i),
                            };
                            effect_ = Some(effect(r.choice, &names, &r.name));
                            control = Some(self.choice_control(i, c));
                            if !held.is_empty() {
                                extra.push(faint(elsewhere(&held)).size(12).into());
                            }
                            if let Some(n) = &r.note {
                                extra.push(faint(n.clone()).size(12).into());
                            }
                        } else if !p.is_automatic() {
                            extra.push(
                                faint("It has its own installer, so the old name is left alone.")
                                    .size(12)
                                    .into(),
                            );
                        }
                    }
                    if let Some(cmd) = p.command() {
                        extra.push(text(cmd).size(12).font(style::MONO).into());
                    }
                    if !p.verification.is_verified() {
                        extra.push(warn(p.verification.explain()).into());
                    }
                    if let Some(app) = self.index.app(&p.id) {
                        let warning = app.new_project_warning(p.sha256(), rustyard_core::policy::now_secs());
                        if !warning.is_empty() {
                            let mut w = column![].spacing(4);
                            for line in warning {
                                w = w.push(text(line).size(12));
                            }
                            if let Some(url) = p.virustotal_url() {
                                w = w.push(
                                    button(text("Check this file on VirusTotal").size(12))
                                        .padding(0)
                                        .style(style::link)
                                        .on_press(Message::Url(url)),
                                );
                            }
                            extra.push(container(w).padding([6, 10]).style(style::tint(Tone::Warn)).into());
                        }
                    }
                    for n in &p.notes {
                        extra.push(muted(dates::in_text(n)).size(12).into());
                    }
                    if p.elevated {
                        extra.push(
                            muted("Your system will ask for an administrator password.")
                                .size(12)
                                .into(),
                        );
                    }
                    list = list.push(self.dialog_row(
                        &p.id,
                        &p.name,
                        Some(self.verification_badge(p)),
                        self.facts(effect_, Some(p)),
                        control,
                        extra,
                    ));
                }
                // Many at once must not push the buttons out of the window.
                col = col.push(if plans.len() > 3 {
                    container(scrolled(list).spacing(style::SCROLLBAR_GAP).width(FILL)).max_height(320)
                } else {
                    container(list)
                });
                if choices.is_none() && plans.iter().any(|p| p.command().is_some()) {
                    col = col.push(muted(Verification::PackageManager.explain()).size(12));
                }
                if choices.is_some() {
                    col = col.push(self.replace_footer(blocked));
                }
                // A package manager puts programs in its own folder.
                let ours = choices.is_some() || plans.iter().any(|p| matches!(p.action, Action::Download { .. }));
                if ours && !pathenv::bin_on_path(&self.paths) {
                    col = col.push(
                        checkbox(*add_path)
                            .label(format!(
                                "Let terminals find installed programs (adds {} to your PATH)",
                                self.paths.bin.display()
                            ))
                            .text_size(13)
                            .on_toggle(Message::SetAddPath),
                    );
                }
                col.push(self.buttons(verb, false)).into()
            }
            Dialog::Replace { choices, blocked } => {
                let r = &choices.rows[0];
                let names = choices.taken(0);
                let mut extra: Vec<Element<'_, Message>> = Vec::new();
                if let Some(n) = &r.note {
                    extra.push(faint(n.clone()).size(12).into());
                }
                column![
                    text(format!("Replace {} with {}?", r.names.join(", "), r.name))
                        .size(20)
                        .font(style::SEMIBOLD),
                    self.dialog_row(
                        &r.id,
                        &r.name,
                        None,
                        self.facts(Some(effect(r.choice, &names, &r.name)), None),
                        Some(self.choice_control(0, choices)),
                        extra,
                    ),
                    self.replace_footer(blocked),
                    self.buttons("Replace", false),
                ]
                .spacing(16)
                .into()
            }
            Dialog::Uninstall(r) => {
                let command = match &r.method {
                    Method::Package { manager, package, .. } => {
                        manager.command(Job::Remove, package).ok().map(|c| c.display())
                    }
                    _ => None,
                };
                let keep = r
                    .may_be_the_users()
                    .map(|why| format!("{why}. To keep it, choose Stop managing in My apps instead."));
                let what = match &r.method {
                    Method::Package { manager, package, .. } => format!("Rustyard will ask {} to remove `{package}`.", manager.label()),
                    Method::Assisted { .. } => {
                        "Rustyard will delete the installer it downloaded. Remove the application itself where your system lists its apps; on Windows, Rustyard opens that page for you.".into()
                    }
                    Method::Managed { .. } => format!(
                        "Rustyard will delete the {} files and folders it installed. Your settings and data are not touched.",
                        r.files.len() + r.executables.len()
                    ),
                };
                column![
                    text(format!("Uninstall {}?", r.name)).size(20).font(style::SEMIBOLD),
                    muted(what).size(13),
                    keep.map(|k| muted(k).size(13)),
                    command.map(|c| text(c).size(12).font(style::MONO)),
                    self.buttons("Uninstall", true),
                ]
                .spacing(14)
                .into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_counts_only_the_apps_that_replace_something() {
        assert_eq!(replace_title(3, 3), "Replace 3 tools?");
        assert_eq!(replace_title(3, 1), "Install 3 apps, 1 as a replacement?");
        assert_eq!(replace_title(3, 2), "Install 3 apps, 2 as replacements?");
    }
}
