use super::*;
use iced::widget::column;

impl Rustyard {
    pub(super) fn port_view(&self) -> Element<'_, Message> {
        let code = |lines: &[&str]| -> Element<'_, Message> {
            container(Column::with_children(lines.iter().map(|l| {
                text(l.to_string()).size(12.5).font(style::MONO).line_height(1.8).into()
            })))
            .padding([12, 18])
            .width(FILL)
            .style(style::code)
            .into()
        };
        let step = |n: &str, title_: &'static str, body: &'static str, extra: Option<Element<'static, Message>>| {
            let mut words = column![text(title_).size(15).font(style::SEMIBOLD), muted(body).size(13.5)]
                .spacing(3)
                .width(FILL);
            if let Some(e) = extra {
                words = words.push(Space::new().height(8)).push(e);
            }
            column![
                row![
                    text(n.to_string())
                        .size(22)
                        .font(style::MONO)
                        .line_height(1.3)
                        .width(28)
                        .style(|t: &Theme| text::Style {
                            color: Some(style::accent(t)),
                        }),
                    words,
                ]
                .spacing(18)
                .padding([16, 2]),
                hairline(),
            ]
        };
        let link = |label: &'static str, url: &'static str| {
            button(text(format!("{label} \u{2192}")).size(14).font(style::SEMIBOLD))
                .padding(0)
                .style(style::link)
                .on_press(Message::Url(url.into()))
        };
        column![
            heading(
                "Oxidize your app",
                "Rewrite a tool you made in Rust, then put it in front of everyone looking for a faster one."
            ),
            column![
                caps("1 · Port it to Rust"),
                muted("Rust Anything is a third-party, open-source (MIT) tool. It records how your current program behaves, replays the same inputs against the Rust port and shows where the two differ, so you can rewrite piece by piece. It runs locally with no account. Rustyard does not vouch for it; read what it does before running it.")
                    .size(13.5),
                code(&["cargo install rust-anything", "rust-anything doctor", "rust-anything analyze ."]),
                muted("`analyze` ranks what to port first. Your coding agent writes the Rust; `diff` and `gate` check it against the recording. A pass covers only the inputs that were tested.").size(13.5),
                link("Rust Anything on GitHub", RUST_ANYTHING),
            ]
            .spacing(12),
            column![
                caps("2 · List it on Rustyard"),
                Space::new().height(10),
                hairline(),
                step("1", "Publish releases", "A public GitHub repository, mostly Rust, with prebuilt downloads (zip or tar.gz per platform) on each release. Add a SHA-256 checksum file so installs show as verified.", None),
                step("2", "Write a manifest", "A few lines of TOML in registry/apps/<id>.toml. No scripts: Rustyard only downloads and unpacks.", Some(code(&[
                    "name = \"mytool\"",
                    "repository = \"https://github.com/you/mytool\"",
                    "category = \"terminal\"",
                    "alternatives_to = [\"grep\"]",
                ]))),
                step("3", "Check it locally", "The registry tool resolves your latest release on all six platforms and tells you what is missing.", Some(code(&["rustyard-registry validate registry"]))),
                step("4", "Open a pull request", "Once merged, the registry build picks it up and every Rustyard sees it on the next sync.", None),
            ],
            link("Contribution guide", CONTRIBUTING),
        ]
        .spacing(22)
        .into()
    }

    pub(super) fn oxidize_view(&self) -> Element<'_, Message> {
        let scanned = self.found.is_some();
        let mut top = row![
            container(heading(
                self.oxidize_label(),
                "Programs on this computer that have a Rust version, and what each would swap in."
            ))
            .width(FILL),
        ]
        .spacing(16)
        .align_y(Alignment::End);
        top = top.push(
            button(
                text("Walk me through it")
                    .size(13.5)
                    .font(style::MEDIUM)
                    .align_y(Alignment::Center),
            )
            .height(34)
            .padding([0, 14])
            .style(style::primary)
            .on_press(Message::Onboard(onboard::Act::Open)),
        );
        if scanned {
            top = top.push(
                button(
                    text("Scan again")
                        .size(13.5)
                        .font(style::MEDIUM)
                        .align_y(Alignment::Center),
                )
                .height(34)
                .padding([0, 14])
                .style(style::secondary)
                .on_press(Message::Scan),
            );
        }
        let note = container(
            faint(
                "The scan checks programs on your PATH and in your app menu, and runs only on this computer. \
                 Replacing changes what the old name opens; the old program stays installed.",
            )
            .size(12.5),
        )
        .max_width(620);
        let col = column![column![top, note].spacing(12)].spacing(22);
        let Some(found) = &self.found else {
            return col
                .push(panel(
                    row![
                        muted("Find the programs you use that have a Rust alternative.")
                            .size(14)
                            .width(FILL),
                        button(
                            text("Scan this computer")
                                .size(13.5)
                                .font(style::MEDIUM)
                                .align_y(Alignment::Center)
                        )
                        .height(36)
                        .padding([0, 16])
                        .style(style::primary)
                        .on_press(Message::Scan),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                ))
                .into();
        };
        if found.is_empty() {
            return col
                .push(panel(
                    muted("None of the programs the registry knows about are on this computer.").size(14),
                ))
                .into();
        }
        let os = self.host.platform.os;
        let mut groups = column![].spacing(10);
        for f in found {
            let mut alts = column![].spacing(4);
            for (id, rel, notes) in &f.alternatives {
                let Some(app) = self.index.app(id) else { continue };
                let installed = self.receipt(id).is_some();
                let available = app.supports(os) && app.manifest.kind == Kind::Application;
                let picked = self.picked.contains(id);
                let pick: Element<'_, Message> = if available && !installed {
                    let id2 = id.clone();
                    checkbox(picked)
                        .size(18)
                        .on_toggle(move |on| Message::Pick(id2.clone(), on))
                        .into()
                } else {
                    Space::new().width(18).into()
                };
                let mut name = row![
                    text(app.manifest.name.clone()).size(15).font(style::SEMIBOLD),
                    fit(*rel),
                    self.stars(app.meta.stars),
                ]
                .spacing(10)
                .align_y(Alignment::Center);
                if installed || self.unmanaged(id).is_some() {
                    name = name.push(badge("Installed", Tone::Patina));
                }
                let mut info = column![name.wrap().vertical_spacing(4)].spacing(2).width(FILL);
                if let Some(n) = notes {
                    info = info.push(muted(n.clone()).size(13));
                }
                let trailing: Element<'_, Message> = if !available {
                    faint(format!("Not for {}", os.label())).size(12.5).into()
                } else {
                    button(text("Details").size(13).font(style::SEMIBOLD))
                        .padding(0)
                        .style(style::link)
                        .on_press(Message::Open(id.clone()))
                        .into()
                };
                let line = row![pick, self.framed(id, &app.manifest.name, 28.0), info, trailing]
                    .spacing(12)
                    .align_y(Alignment::Center);
                let press = if installed || !available {
                    Message::Open(id.clone())
                } else {
                    Message::Pick(id.clone(), !picked)
                };
                alts = alts.push(
                    button(line)
                        .width(FILL)
                        .padding([6, 8])
                        .style(style::pick_row)
                        .on_press(press),
                );
            }
            // Partly Rust alternatives are named, so people know they exist,
            // but cannot be picked as replacements.
            let partial: Vec<&App> = f.partial.iter().filter_map(|id| self.index.app(id)).collect();
            if !partial.is_empty() {
                let mut also = row![
                    pill("Partly Rust", Tone::Rust),
                    muted("Also partly written in Rust:").size(12.5)
                ]
                .spacing(4)
                .align_y(Alignment::Center);
                for app in partial {
                    also = also.push(
                        button(text(app.manifest.name.clone()).size(12.5))
                            .padding([2, 6])
                            .style(style::quiet)
                            .on_press(Message::Open(app.id().to_string())),
                    );
                }
                alts = alts.push(container(also.wrap()).padding([4, 8]));
            }
            let program = column![
                text(f.incumbent.clone()).size(15).font(style::SEMIBOLD),
                faint(f.path.clone())
                    .size(12)
                    .font(style::MONO)
                    .wrapping(text::Wrapping::Glyph),
            ]
            .spacing(2)
            .width(220);
            groups = groups.push(
                container(
                    row![container(program).padding(iced::Padding::ZERO.top(6)), alts]
                        .spacing(20)
                        .padding([10, 16]),
                )
                .width(FILL)
                .style(style::card),
            );
        }
        col.push(groups).into()
    }

    pub(super) fn picked_ids(&self) -> Vec<String> {
        self.picked
            .iter()
            .filter(|id| self.receipt(id).is_none())
            .cloned()
            .collect()
    }

    /// The bar pinned to the bottom of Oxidize once something is picked,
    /// so picks can be acted on without scrolling to the end.
    pub(super) fn oxidize_bar(&self) -> Option<Element<'_, Message>> {
        if self.page != Page::Oxidize || self.detail.is_some() || self.found.as_ref().is_none_or(|f| f.is_empty()) {
            return None;
        }
        let ids = self.picked_ids();
        let n = ids.len();
        if n == 0 {
            return None;
        }
        let choice = |intent| Some(Message::Install(ids.clone(), intent));
        let summary = if n == 1 {
            text("1 alternative picked").size(14).font(style::SEMIBOLD)
        } else {
            text(format!("{n} alternatives picked")).size(14).font(style::SEMIBOLD)
        };
        let content = row![
            summary,
            faint("Replace makes the old name open the Rust one. Install copy keeps both side by side.")
                .size(12.5)
                .width(FILL),
            button(
                text("Install copy")
                    .size(13.5)
                    .font(style::MEDIUM)
                    .align_y(Alignment::Center)
            )
            .height(36)
            .padding([0, 14])
            .style(style::secondary)
            .on_press_maybe(choice(Intent::Copy)),
            button(
                text("Replace")
                    .size(13.5)
                    .font(style::MEDIUM)
                    .align_y(Alignment::Center)
            )
            .height(36)
            .padding([0, 16])
            .style(style::primary)
            .on_press_maybe(choice(Intent::Replace)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        Some(
            column![
                hairline(),
                container(container(content).width(FILL).max_width(PAGE_WIDTH))
                    .padding([14, PAGE_MARGIN as u16])
                    .center_x(FILL)
                    .style(style::bar),
            ]
            .into(),
        )
    }
}
