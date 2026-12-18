use super::*;
use iced::widget::{center, column};

/// What the theme switch picks: the other theme, and back to following the
/// system when that is what the system shows, as on the website.
fn switch_to(dark: bool, system_dark: Option<bool>) -> ThemeChoice {
    match system_dark {
        Some(system) if system != dark => ThemeChoice::System,
        _ if dark => ThemeChoice::Light,
        _ => ThemeChoice::Dark,
    }
}

impl Rustyard {
    /// The pages down the left, on the page's own ground with a hairline
    /// beside them: the logo, the pages, then the theme switch and Star.
    pub(super) fn sidebar(&self) -> Element<'_, Message> {
        let updates = self.updates().len() + usize::from(self.own_release().is_some());
        let link = |label: &'static str, page: Page, extra: Option<Element<'static, Message>>| {
            let active = self.page == page && self.detail.is_none();
            let mut r = row![
                text(label)
                    .size(14)
                    .font(if active { style::MEDIUM } else { style::UI })
                    .width(FILL)
            ]
            .height(FILL)
            .align_y(Alignment::Center);
            if let Some(e) = extra {
                r = r.push(e);
            }
            button(r)
                .width(FILL)
                .height(34)
                .padding([0, 10])
                .style(style::side_link(active))
                .on_press(Message::Nav(page))
        };
        let installed = (!self.receipts.is_empty()).then(|| faint(self.receipts.len().to_string()).size(12.5).into());
        let pending = (updates > 0).then(|| {
            container(text(updates.to_string()).size(11).font(style::SEMIBOLD))
                .padding([1, 6])
                .style(style::count)
                .into()
        });
        let brand = row![logo(26.0), text("rustyard").size(19).font(style::SEMIBOLD)]
            .spacing(9)
            .align_y(Alignment::Center);

        let dark = self.dark().unwrap_or(false);
        let switch = tooltip(
            button(center(pixels::glyph(
                if dark { pixels::SUN } else { pixels::MOON },
                2.0,
            )))
            .width(32)
            .height(32)
            .padding(0)
            .style(style::side_link(false))
            .on_press(Message::SetTheme(switch_to(dark, self.system_dark))),
            container(text(if dark { "Light mode" } else { "Dark mode" }).size(12))
                .padding([7, 10])
                .style(style::hint),
            tooltip::Position::Top,
        )
        .gap(6);
        let star = button(
            row![text("★").size(13).color(style::ORANGE), text("Star").size(13)]
                .spacing(6)
                .height(FILL)
                .align_y(Alignment::Center),
        )
        .height(32)
        .padding([0, 12])
        .style(style::round(style::secondary))
        .on_press(Message::Url(REPO.to_string()));

        let items = column![
            container(brand).padding(iced::Padding {
                top: 2.0,
                right: 10.0,
                bottom: 22.0,
                left: 10.0,
            }),
            column![
                link("Discover", Page::Discover, None),
                link("Installed", Page::Installed, installed),
                link("Updates", Page::Updates, pending),
                link("Oxidize", Page::Oxidize, None),
                link("Settings", Page::Settings, None),
            ]
            .spacing(2),
            Space::new().height(FILL),
            link("Oxidize your app", Page::Port, None),
            container(soft_line()).padding([12, 10]),
            row![switch, Space::new().width(FILL), star]
                .align_y(Alignment::Center)
                .padding([0, 4]),
            container(faint(format!("{} apps · {}", self.index.apps.len(), self.sync_status)).size(12)).padding(
                iced::Padding {
                    top: 10.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 10.0,
                }
            ),
        ]
        .padding(iced::Padding {
            top: 8.0,
            right: 12.0,
            bottom: 16.0,
            left: 12.0,
        })
        .height(FILL);
        container(column![chrome::strip(false), items])
            .width(SIDEBAR)
            .height(FILL)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_picks_the_other_theme_and_follows_the_system_back() {
        assert_eq!(switch_to(true, Some(true)), ThemeChoice::Light);
        assert_eq!(switch_to(false, Some(true)), ThemeChoice::System);
        assert_eq!(switch_to(false, Some(false)), ThemeChoice::Dark);
        assert_eq!(switch_to(true, Some(false)), ThemeChoice::System);
        assert_eq!(switch_to(false, None), ThemeChoice::Dark);
    }
}
