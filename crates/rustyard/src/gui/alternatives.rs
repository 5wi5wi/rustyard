//! Rust alternatives to what is on this computer, and how to port a program.

use super::*;
use iced::widget::column;

impl Rustyard {
    pub(super) fn port_view(&self) -> Element<'_, Message> {
        let code = |lines: &[&str]| -> Element<'_, Message> {
            container(
                Column::with_children(
                    lines
                        .iter()
                        .map(|l| text(l.to_string()).size(12).font(Font::MONOSPACE).into()),
                )
                .spacing(2),
            )
            .padding(14)
            .width(FILL)
            .style(style::code)
            .into()
        };
        let step = |n: &str, title: &'static str, body: &'static str| {
            row![
                container(text(n.to_string()).size(12).font(style::SEMIBOLD))
                    .padding([2, 8])
                    .style(style::count),
                column![text(title).size(15).font(style::BOLD), muted(body).size(13)]
                    .spacing(3)
                    .width(FILL),
            ]
            .spacing(12)
        };
        let link = |label: &'static str, url: &'static str| {
            button(text(label).size(13))
                .padding([6, 14])
                .style(style::outline)
                .on_press(Message::Url(url.into()))
        };
        column![
            heading(
                "Oxidize your app",
                "Rewrite a tool you made in Rust, then put it in front of everyone looking for a faster one."
            ),
            label("1 · Port it to Rust"),
            muted("Rust Anything is a third-party, open-source (MIT) tool. It records how your current program behaves, replays the same inputs against the Rust port and shows where the two differ, so you can rewrite piece by piece. It runs locally with no account. Rustyard does not vouch for it; read what it does before running it.")
                .size(13),
            code(&["cargo install rust-anything", "rust-anything doctor", "rust-anything analyze ."]),
            muted("`analyze` ranks what to port first. Your coding agent writes the Rust; `diff` and `gate` check it against the recording. A pass covers only the inputs that were tested.").size(13),
            row![link("Rust Anything on GitHub", RUST_ANYTHING)].spacing(8),
            Space::new().height(12),
            label("2 · List it on Rustyard"),
            step("1", "Publish releases", "A public GitHub repository, mostly Rust, with prebuilt downloads (zip or tar.gz per platform) on each release. Add a SHA-256 checksum file so installs show as verified."),
            step("2", "Write a manifest", "A few lines of TOML in registry/apps/<id>.toml. No scripts: Rustyard only downloads and unpacks."),
            code(&[
                "name = \"mytool\"",
                "repository = \"https://github.com/you/mytool\"",
                "category = \"terminal\"",
                "alternatives_to = [\"grep\"]",
            ]),
            step("3", "Check it locally", "The registry tool resolves your latest release on all six platforms and tells you what is missing."),
            code(&["rustyard-registry validate registry"]),
            step("4", "Open a pull request", "Once merged, the daily registry build picks it up and every Rustyard sees it on the next sync."),
            row![link("Contribution guide", CONTRIBUTING)].spacing(8),
        ]
        .spacing(12)
        .into()
    }

    pub(super) fn oxidize_view(&self) -> Element<'_, Message> {
        let mut col = column![
            heading("Oxidize your stack", "Find software on this computer that has a Rust alternative."),
            muted("The scan looks for programs on your PATH and in your app menu. It runs entirely on this computer. Replacing changes what the old name opens; the old program itself stays.")
                .size(13),
            button(text(if self.found.is_some() { "Scan again" } else { "Scan this computer" }).size(13))
                .padding([6, 14])
                .style(style::primary)
                .on_press(Message::Scan),
        ]
        .spacing(12);
        let Some(found) = &self.found else { return col.into() };
        if found.is_empty() {
            return col
                .push(muted("Nothing in the registry's list was found on this computer.").size(14))
                .into();
        }
        for f in found {
            let mut alts = column![].spacing(8);
            for (id, rel, notes) in &f.alternatives {
                let Some(app) = self.index.app(id) else { continue };
                let installed = self.receipt(id).is_some();
                let available = app.supports(self.host.platform.os) && app.manifest.kind == Kind::Application;
                let tone = if *rel == Relation::Direct {
                    Tone::Patina
                } else {
                    Tone::Accent
                };
                let pick: Element<'_, Message> = if installed {
                    badge("Installed", Tone::Patina)
                } else if available {
                    let id2 = id.clone();
                    checkbox(self.picked.contains(id))
                        .on_toggle(move |on| Message::Pick(id2.clone(), on))
                        .into()
                } else {
                    faint("Not available").size(12).into()
                };
                let mut info = column![
                    row![
                        button(text(app.manifest.name.clone()).size(14).font(style::SEMIBOLD))
                            .style(style::link)
                            .padding(0)
                            .on_press(Message::Open(id.clone())),
                        badge(rel.label(), tone),
                        muted(format!("★ {}", short_number(app.meta.stars))).size(11),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    muted(app.description().to_string()).size(12),
                ]
                .spacing(2)
                .width(FILL);
                if let Some(n) = notes {
                    info = info.push(text(format!("Consider: {n}")).size(12));
                }
                alts = alts.push(row![pick, info].spacing(12).align_y(Alignment::Center));
            }
            col = col.push(
                container(
                    column![
                        row![
                            text(f.incumbent.clone()).size(16).font(style::BOLD),
                            faint(f.path.clone()).size(11)
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                        alts
                    ]
                    .spacing(10),
                )
                .padding([12, 16])
                .width(FILL)
                .style(style::card),
            );
        }
        let n = self.picked.iter().filter(|id| self.receipt(id).is_none()).count();
        let ids: Vec<String> = self
            .picked
            .iter()
            .filter(|id| self.receipt(id).is_none())
            .cloned()
            .collect();
        let choice = |intent| (n > 0).then(|| Message::Install(ids.clone(), intent));
        col.push(
            row![
                button(text(format!("Replace ({n})")).size(13))
                    .padding([6, 14])
                    .style(style::primary)
                    .on_press_maybe(choice(Intent::Replace)),
                button(text(format!("Install copy ({n})")).size(13))
                    .padding([6, 14])
                    .style(style::secondary)
                    .on_press_maybe(choice(Intent::Copy)),
            ]
            .spacing(8),
        )
        .into()
    }
}
