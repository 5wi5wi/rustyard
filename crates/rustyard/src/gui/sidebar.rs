//! The menu on the left.

use super::*;
use iced::widget::column;

impl Rustyard {
    pub(super) fn sidebar(&self) -> Element<'_, Message> {
        let updates = self.updates().len() + usize::from(self.own_release().is_some());
        let nav = |label: &'static str, page: Page, extra: Option<Element<'static, Message>>| {
            let active = self.page == page && self.detail.is_none();
            let mut r = row![
                text(label)
                    .size(14)
                    .font(if active { style::SEMIBOLD } else { Font::DEFAULT })
                    .width(FILL)
            ]
            .align_y(Alignment::Center);
            if let Some(e) = extra {
                r = r.push(e);
            }
            button(r)
                .width(FILL)
                .padding([10, 12])
                .style(style::nav(active))
                .on_press(Message::Nav(page))
        };
        let installed = (!self.receipts.is_empty()).then(|| faint(self.receipts.len().to_string()).size(12).into());
        let pending = (updates > 0).then(|| {
            container(text(updates.to_string()).size(11).font(style::SEMIBOLD))
                .padding([1, 7])
                .style(style::count)
                .into()
        });
        let brand = row![
            logo(34.0),
            column![
                text("rustyard").size(20).font(style::BOLD),
                faint("THE RUST APP STORE").size(10)
            ]
            .spacing(0),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let items = container(
            column![
                container(brand).padding([0, 6]),
                Space::new().height(24),
                nav("Discover", Page::Discover, None),
                nav("Installed", Page::Installed, installed),
                nav("Updates", Page::Updates, pending),
                nav("Oxidize", Page::Oxidize, None),
                nav("Settings", Page::Settings, None),
                Space::new().height(FILL),
                button(
                    column![
                        text("Oxidize your app?").size(13).font(style::SEMIBOLD),
                        text("Port it to Rust and list it here →").size(11),
                    ]
                    .spacing(2)
                )
                .width(FILL)
                .padding([10, 12])
                .style(style::primary)
                .on_press(Message::Nav(Page::Port)),
                Space::new().height(12),
                container(
                    column![
                        faint(format!("{} apps", self.index.apps.len())).size(11),
                        faint(format!("Registry {}", self.sync_status)).size(11),
                        faint(self.host.platform.to_string()).size(11),
                    ]
                    .spacing(2)
                )
                .padding([0, 6]),
            ]
            .spacing(2),
        )
        .padding(iced::Padding {
            top: 0.0,
            right: 18.0,
            bottom: 22.0,
            left: 18.0,
        })
        .height(FILL);
        container(column![chrome::strip(false), items])
            .width(232)
            .height(FILL)
            .style(style::sidebar)
            .into()
    }
}
