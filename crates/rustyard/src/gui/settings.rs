//! Settings.

use super::*;
use iced::widget::column;

impl Rustyard {
    pub(super) fn settings(&self) -> Element<'_, Message> {
        let theme_btn = |label: &'static str, c: ThemeChoice| {
            button(text(label).size(13))
                .padding([6, 14])
                .style(if self.config.theme == c {
                    style::primary
                } else {
                    style::secondary
                })
                .on_press(Message::SetTheme(c))
        };
        let section = |title: &'static str| text(title).size(16).font(style::SEMIBOLD);
        let managers = if self.host.managers.is_empty() {
            "None found.".to_string()
        } else {
            self.host
                .managers
                .iter()
                .map(|m| m.label())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let on_path = pathenv::bin_on_path(&self.paths);
        let mut path_row = row![
            muted(format!("Programs are installed to {}", self.paths.bin.display()))
                .size(13)
                .width(FILL)
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if on_path {
            path_row = path_row.push(badge("On PATH", Tone::Patina));
        } else {
            path_row = path_row.push(
                button(text("Add to PATH").size(13))
                    .padding([6, 14])
                    .style(style::secondary)
                    .on_press(Message::AddPath),
            );
        }
        let start_menu = self.start_menu.map(|state| {
            let (what, label, on) = match state {
                Own::Missing | Own::Broken => ("Rustyard is not in the Start menu.", "Add to Start menu", true),
                Own::Here => ("Rustyard is in the Start menu.", "Remove", false),
                Own::Elsewhere => ("The Start menu opens another copy of Rustyard.", "Use this copy", true),
            };
            row![
                muted(what).size(13).width(FILL),
                button(text(label).size(13))
                    .padding([6, 14])
                    .style(style::secondary)
                    .on_press(Message::StartMenu(on))
            ]
            .spacing(12)
            .align_y(Alignment::Center)
        });
        let mut col = column![
            heading(
                "Settings",
                "Rustyard has no accounts, no telemetry and no background service."
            ),
            section("Appearance"),
            row![
                theme_btn("System", ThemeChoice::System),
                theme_btn("Dark", ThemeChoice::Dark),
                theme_btn("Light", ThemeChoice::Light)
            ]
            .spacing(8),
            rule::horizontal(1),
            section("Installation"),
            checkbox(self.config.use_package_managers)
                .label("Use package managers already on this computer when no direct download fits")
                .on_toggle(Message::UsePackageManagers),
            muted(format!(
                "Detected: {managers}. Rustyard never installs a package manager."
            ))
            .size(12),
            path_row,
            start_menu,
        ]
        .spacing(12);
        if let Some(s) = &self.path_status {
            col = col.push(muted(s.clone()).size(12));
        }
        col.push(rule::horizontal(1))
            .push(section("Registry"))
            .push(
                row![
                    muted(format!(
                        "{} applications · {} · generated {}",
                        self.index.apps.len(),
                        self.sync_status,
                        self.index.generated_at.get(..10).unwrap_or("–")
                    ))
                    .size(13)
                    .width(FILL),
                    button(text("Sync now").size(13))
                        .padding([6, 14])
                        .style(style::secondary)
                        .on_press_maybe((!self.syncing).then_some(Message::Sync)),
                ]
                .align_y(Alignment::Center),
            )
            .push(faint(self.config.registry_url.clone()).size(11).font(Font::MONOSPACE))
            .push(rule::horizontal(1))
            .push(section("About"))
            .push(muted(format!("Rustyard {VERSION} · MIT license · {}", self.host.platform)).size(13))
            .push(match self.own_managed() {
                Some(why) => Element::from(muted(why).size(12)),
                None => checkbox(self.config.auto_update.contains(self_update::ID))
                    .label("Update Rustyard automatically")
                    .on_toggle(|on| Message::AutoUpdate(self_update::ID.into(), on))
                    .into(),
            })
            .push(
                faint(format!("Data: {}", self.paths.data.display()))
                    .size(11)
                    .font(Font::MONOSPACE),
            )
            .into()
    }
}
