//! The Yard theme of rustyard.store: warm ivory surfaces (warm charcoal in
//! the dark), hairlines between things, ink for the main action, and the logo
//! orange (#FD5501) for the logo, stars and where you are.

use super::pixels::Ink;
use iced::gradient::Linear;
use iced::widget::{button, container, progress_bar, scrollable, text_input};
use iced::{Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector, color, font, theme::Palette};

/// Geist and Geist Mono (SIL Open Font License, `assets/fonts/OFL.txt`),
/// loaded at start so every system shows the same type.
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/GeistMono-Regular.ttf"),
];

pub const UI: Font = Font::with_name("Geist");
pub const MONO: Font = Font::with_name("Geist Mono");
pub const MEDIUM: Font = Font {
    weight: font::Weight::Medium,
    ..UI
};
/// Headings, names and labels that must stand out; the theme has no bolder weight.
pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..UI
};

/// Buttons and fields.
pub const RADIUS: f32 = 9.0;
/// Cards and panels, as on the website.
pub const CARD_RADIUS: f32 = 18.0;

const SEARCH_RADIUS: f32 = 16.0;

/// The room between a list and its scrollbar, so the bar never covers a row.
pub const SCROLLBAR_GAP: f32 = 8.0;
pub const SCROLLBAR_WIDTH: f32 = 6.0;

/// The logo orange, the same in both themes: it is a mark, not text.
pub const ORANGE: Color = color!(0xfd5501);

/// The colours of the theme the iced palette has no slot for.
pub struct Forge {
    pub page: Color,
    /// The fill of a card on the page.
    pub card: Color,
    /// White in the light theme: search, buttons, logos, panels.
    pub paper: Color,
    /// A row under the pointer.
    pub hover: Color,
    /// Chips and the track of a segmented control.
    pub chip: Color,
    /// The hairline between sections.
    pub line: Color,
    /// The quieter hairline between rows of a list.
    pub soft: Color,
    /// The outline of controls on paper.
    pub edge: Color,
    pub edge_hover: Color,
    /// Running text: descriptions, subtitles.
    pub body: Color,
    /// Facts about a thing: counts, versions, labels.
    pub meta: Color,
    /// Links and small marks.
    pub accent: Color,
    pub accent_hover: Color,
    /// The fill of the main action.
    pub ink: Color,
    pub ink_hover: Color,
    pub on_ink: Color,
    pub shadow: Color,
    pub hero_top: Color,
    pub hero_mid: Color,
}

pub fn forge(theme: &Theme) -> Forge {
    if theme.extended_palette().is_dark {
        Forge {
            page: color!(0x191816),
            card: color!(0x201f1c),
            paper: color!(0x262522),
            hover: color!(0x2c2b27),
            chip: color!(0x2c2b27),
            line: color!(0x302e2a),
            soft: color!(0x292825),
            edge: color!(0x3b3934),
            edge_hover: color!(0x4c4a44),
            body: color!(0xd2cdc3),
            meta: color!(0xa8a39a),
            accent: color!(0xf0814a),
            accent_hover: color!(0xf6a67f),
            ink: color!(0xf2efe8),
            ink_hover: color!(0xffffff),
            on_ink: color!(0x191816),
            shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
            hero_top: color!(0x2a221c),
            hero_mid: color!(0x221d19),
        }
    } else {
        Forge {
            page: color!(0xfaf9f5),
            card: color!(0xfdfdfa),
            paper: color!(0xffffff),
            hover: color!(0xf4f2ea),
            chip: color!(0xefece3),
            line: color!(0xe2ddd0),
            soft: color!(0xefece3),
            edge: color!(0xe8e6dc),
            edge_hover: color!(0xd3cebf),
            body: color!(0x4a4945),
            meta: color!(0x6b6a65),
            accent: color!(0xb83c0a),
            accent_hover: color!(0x8f2e07),
            ink: color!(0x1f1e1d),
            ink_hover: color!(0x3a3936),
            on_ink: color!(0xfaf9f5),
            shadow: Color::from_rgba8(60, 40, 20, 0.35),
            hero_top: color!(0xf2e4d4),
            hero_mid: color!(0xf8f1e7),
        }
    }
}

/// `primary` is the ink, so iced's own controls (checkboxes) match the main
/// action instead of turning orange.
pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme::custom(
            "Rustyard Dark",
            Palette {
                background: color!(0x191816),
                text: color!(0xf2efe8),
                primary: color!(0xf2efe8),
                success: color!(0x6dbba6),
                warning: color!(0xd9a441),
                danger: color!(0xf07f6c),
            },
        )
    } else {
        Theme::custom(
            "Rustyard Light",
            Palette {
                background: color!(0xfaf9f5),
                text: color!(0x1f1e1d),
                primary: color!(0x1f1e1d),
                success: color!(0x1d7a5e),
                warning: color!(0x8f6212),
                danger: color!(0xb0412d),
            },
        )
    }
}

/// Section titles, a shade softer than the text.
pub fn heading(theme: &Theme) -> Color {
    if theme.extended_palette().is_dark {
        theme.palette().text
    } else {
        color!(0x2b2a27)
    }
}

pub fn accent(theme: &Theme) -> Color {
    forge(theme).accent
}

pub fn muted(theme: &Theme) -> Color {
    forge(theme).body
}

pub fn faint(theme: &Theme) -> Color {
    forge(theme).meta
}

/// Work that has not started: quieter than work under way, still easy to read.
pub fn pending(theme: &Theme) -> Color {
    let f = forge(theme);
    Color { a: 0.5, ..f.body }.mix_over(f.meta)
}

fn hovered(status: button::Status) -> bool {
    matches!(status, button::Status::Hovered | button::Status::Pressed)
}

fn soft_shadow(theme: &Theme, y: f32, blur: f32, strength: f32) -> Shadow {
    let c = forge(theme).shadow;
    Shadow {
        color: Color { a: c.a * strength, ..c },
        offset: Vector::new(0.0, y),
        blur_radius: blur,
    }
}

pub fn divider(theme: &Theme) -> container::Style {
    container::background(forge(theme).line)
}

/// The quieter line between rows of a list.
pub fn rule(theme: &Theme) -> container::Style {
    container::background(forge(theme).soft)
}

/// A block on the page: the card fill with an edge, no shadow.
pub fn card(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.card.into()),
        border: Border {
            color: f.edge,
            width: 1.0,
            radius: CARD_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

pub fn hero(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(
            Linear::new(Radians(std::f32::consts::PI))
                .add_stop(0.0, f.hero_top)
                .add_stop(0.7, f.hero_mid)
                .add_stop(1.0, f.page),
        ))),
        ..container::Style::default()
    }
}

pub fn key(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        text_color: Some(f.meta),
        background: Some(f.page.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

/// A short explanation beside the mouse.
pub fn hint(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        text_color: Some(theme.palette().text),
        background: Some(f.paper.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: soft_shadow(theme, 6.0, 18.0, 0.5),
        ..container::Style::default()
    }
}

pub fn panel(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.paper.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: 16.0.into(),
        },
        shadow: soft_shadow(theme, 24.0, 48.0, 1.0),
        ..container::Style::default()
    }
}

/// A line about Rustyard itself: a hairline capsule on the page.
pub fn notice(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.paper.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: 999.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn backdrop(theme: &Theme) -> container::Style {
    let dark = theme.extended_palette().is_dark;
    container::background(if dark {
        Color::from_rgba(0.0, 0.0, 0.0, 0.55)
    } else {
        Color::from_rgba8(31, 30, 29, 0.35)
    })
}

/// Commands and install plans, in Geist Mono on paper.
pub fn code(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        text_color: Some(theme.palette().text),
        background: Some(f.paper.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: CARD_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

/// A message at the foot of the window: ink, like the main action.
pub fn toast(error: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let f = forge(theme);
        container::Style {
            text_color: Some(f.on_ink),
            background: Some(f.ink.into()),
            border: Border {
                color: if error { theme.palette().danger } else { f.ink },
                width: if error { 2.0 } else { 0.0 },
                radius: CARD_RADIUS.into(),
            },
            shadow: soft_shadow(theme, 18.0, 40.0, 1.0),
            ..container::Style::default()
        }
    }
}

pub fn toast_button(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    button::Style {
        background: Some(
            Color {
                a: if hovered(status) { 0.24 } else { 0.12 },
                ..f.on_ink
            }
            .into(),
        ),
        text_color: f.on_ink,
        border: Border {
            radius: 7.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

#[derive(Clone, Copy)]
pub enum Tone {
    Patina,
    Warn,
    Danger,
    Neutral,
    /// The accent as text, for "Partly Rust".
    Rust,
}

fn tone_color(theme: &Theme, tone: Tone) -> Color {
    let p = theme.palette();
    match tone {
        Tone::Patina => p.success,
        Tone::Warn => p.warning,
        Tone::Danger => p.danger,
        Tone::Neutral => muted(theme),
        Tone::Rust => accent(theme),
    }
}

pub fn tone(theme: &Theme, tone: Tone) -> Color {
    tone_color(theme, tone)
}

pub fn relation(theme: &Theme, direct: bool) -> Color {
    if direct {
        theme.palette().success
    } else {
        theme.palette().warning
    }
}

/// The relation mark: a filled dot for direct, a ring for partial, so the
/// two differ in shape as well as colour.
pub fn relation_dot(direct: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = relation(theme, direct);
        container::Style {
            background: direct.then(|| c.into()),
            border: Border {
                color: c,
                width: 1.5,
                radius: 999.0.into(),
            },
            ..container::Style::default()
        }
    }
}

pub fn tint(tone: Tone) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = tone_color(theme, tone);
        container::Style {
            text_color: Some(c),
            background: Some(match tone {
                Tone::Neutral => forge(theme).chip.into(),
                _ => Color { a: 0.1, ..c }.into(),
            }),
            border: Border {
                radius: 8.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }
}

/// A box around something to know, as on the website: the page with a little
/// of the tone in it, and an edge with more.
pub fn notice_box(tone: Tone) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let page = forge(theme).page;
        let c = tone_color(theme, tone);
        container::Style {
            text_color: Some(theme.palette().text),
            background: Some(blend(page, c, 0.08).into()),
            border: Border {
                color: blend(page, c, 0.4),
                width: 1.0,
                radius: CARD_RADIUS.into(),
            },
            ..container::Style::default()
        }
    }
}

fn blend(base: Color, over: Color, share: f32) -> Color {
    let mix = |a: f32, b: f32| a + (b - a) * share;
    Color::from_rgb(mix(base.r, over.r), mix(base.g, over.g), mix(base.b, over.b))
}

/// Outlined, not filled, so it stands out without reading as a button.
pub fn pill(tone: Tone) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = tone_color(theme, tone);
        container::Style {
            text_color: Some(c),
            border: Border {
                color: Color { a: 0.6, ..c },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        }
    }
}

/// A fact about an app in a small box on paper: its kind, its category.
pub fn chip(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        text_color: Some(f.body),
        background: Some(f.paper.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

/// How many updates wait, beside Updates in the sidebar.
pub fn count(theme: &Theme) -> container::Style {
    let f = forge(theme);
    let dark = theme.extended_palette().is_dark;
    container::Style {
        text_color: Some(if dark { f.on_ink } else { Color::WHITE }),
        background: Some(f.accent.into()),
        border: Border {
            radius: 10.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// Monogram tiles are neutral, so real logos and the accent carry colour.
pub fn tile(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        text_color: Some(f.meta),
        background: Some(f.chip.into()),
        border: Border {
            radius: RADIUS.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// The paper frame around an app's logo.
pub fn frame(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let f = forge(theme);
        container::Style {
            text_color: Some(f.meta),
            background: Some(f.paper.into()),
            border: Border {
                color: f.line,
                width: 1.0,
                radius: radius.into(),
            },
            ..container::Style::default()
        }
    }
}

fn plain(background: Option<Color>, text: Color, edge: Option<Color>) -> button::Style {
    button::Style {
        background: background.map(Into::into),
        text_color: text,
        border: Border {
            color: edge.unwrap_or(Color::TRANSPARENT),
            width: if edge.is_some() { 1.0 } else { 0.0 },
            radius: RADIUS.into(),
        },
        ..button::Style::default()
    }
}

/// The main action of a page: ink fill.
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    let fill = match status {
        button::Status::Hovered | button::Status::Pressed => f.ink_hover,
        button::Status::Disabled => Color { a: 0.35, ..f.ink },
        button::Status::Active => f.ink,
    };
    button::Style {
        shadow: soft_shadow(theme, 1.0, 2.0, 0.3),
        ..plain(Some(fill), f.on_ink, None)
    }
}

/// Every other action: paper with an outline.
pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    match status {
        button::Status::Disabled => plain(Some(f.paper), f.meta, Some(f.line)),
        s if hovered(s) => plain(Some(f.hover), theme.palette().text, Some(f.edge_hover)),
        _ => plain(Some(f.paper), theme.palette().text, Some(f.edge)),
    }
}

pub fn danger(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    let c = theme.palette().danger;
    plain(
        Some(if hovered(status) {
            Color { a: 0.08, ..c }
        } else {
            f.paper
        }),
        c,
        Some(if hovered(status) { Color { a: 0.5, ..c } } else { f.edge }),
    )
}

pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    button::Style {
        background: None,
        text_color: if hovered(status) { f.accent_hover } else { f.accent },
        ..button::Style::default()
    }
}

/// A card that is also a button, as the website's app cards: the card
/// fill with an edge, which darkens under the pointer.
pub fn swap(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    button::Style {
        background: Some(f.card.into()),
        text_color: theme.palette().text,
        border: Border {
            color: if hovered(status) { f.edge_hover } else { f.edge },
            width: 1.0,
            radius: CARD_RADIUS.into(),
        },
        ..button::Style::default()
    }
}

/// How closely an app replaces another, in an outlined box on its card.
pub fn fit(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.paper.into()),
        border: Border {
            color: f.edge,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..container::Style::default()
    }
}

/// A page in the sidebar: the current one sits on a quiet fill, the others
/// fill only under the pointer.
pub fn side_link(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let f = forge(theme);
        button::Style {
            background: if active {
                Some(f.chip.into())
            } else if hovered(status) {
                Some(f.hover.into())
            } else {
                None
            },
            text_color: if active { heading(theme) } else { f.body },
            border: Border {
                radius: 8.0.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }
}

/// A small orange mark, as beside a step that is running.
pub fn mark(_: &Theme) -> container::Style {
    container::background(ORANGE)
}

/// A row of a list: it fills under the pointer.
pub fn row(theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: hovered(status).then(|| forge(theme).hover.into()),
        text_color: theme.palette().text,
        border: Border {
            radius: 8.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// A row that can be picked: it fills under the pointer. The checkbox
/// alone shows whether it is picked.
pub fn pick_row(theme: &Theme, status: button::Status) -> button::Style {
    row(theme, status)
}

pub fn quiet(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    button::Style {
        background: hovered(status).then(|| f.hover.into()),
        text_color: if hovered(status) { theme.palette().text } else { f.body },
        border: Border {
            radius: 8.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// The bar along the bottom of Oxidize.
pub fn bar(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::background(Color { a: 0.97, ..f.page })
}

/// A progress bar: an orange fill on a quiet track.
pub fn gauge(theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: forge(theme).chip.into(),
        bar: ORANGE.into(),
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
    }
}

/// The groove a progress bar fills.
pub fn track(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(forge(theme).chip.into()),
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// What fills a progress bar.
pub fn meter(_: &Theme) -> container::Style {
    container::Style {
        background: Some(ORANGE.into()),
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// The track of a segmented control.
pub fn segments(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(forge(theme).chip.into()),
        border: Border {
            radius: 10.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// The fill of the chosen option: paper is lighter than the track only in the
/// light theme.
fn raised(theme: &Theme) -> Color {
    let f = forge(theme);
    if theme.extended_palette().is_dark {
        f.edge_hover
    } else {
        f.paper
    }
}

/// One option of a segmented control; the chosen one is raised.
pub fn segment(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let f = forge(theme);
        button::Style {
            background: if active {
                Some(raised(theme).into())
            } else if hovered(status) {
                Some(
                    Color {
                        a: 0.5,
                        ..raised(theme)
                    }
                    .into(),
                )
            } else {
                None
            },
            text_color: if active { theme.palette().text } else { f.body },
            border: Border {
                radius: 8.0.into(),
                ..Border::default()
            },
            shadow: if active {
                soft_shadow(theme, 1.0, 2.0, 0.4)
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }
}

/// A category filter: ink when chosen, paper otherwise, faint when it
/// cannot be pressed.
pub fn filter(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let f = forge(theme);
        let mut s = if active {
            plain(Some(f.ink), f.on_ink, Some(f.ink))
        } else if status == button::Status::Disabled {
            plain(None, faint(theme), Some(f.line))
        } else if hovered(status) {
            plain(Some(f.hover), theme.palette().text, Some(f.edge_hover))
        } else {
            plain(None, heading(theme), Some(f.line))
        };
        s.border.radius = 999.0.into();
        s
    }
}

/// The search field: paper with a hairline and a soft shadow, the edge
/// turning the link orange while it has focus, as on the website.
pub fn search(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let f = forge(theme);
    let focused = matches!(status, text_input::Status::Focused { .. });
    let hover = matches!(status, text_input::Status::Hovered);
    text_input::Style {
        background: f.paper.into(),
        border: Border {
            color: if focused {
                f.accent
            } else if hover {
                f.edge_hover
            } else {
                f.line
            },
            width: 1.0,
            radius: SEARCH_RADIUS.into(),
        },
        icon: f.meta,
        placeholder: f.meta,
        value: theme.palette().text,
        selection: Color { a: 0.28, ..ORANGE },
    }
}

/// A card that can be picked: an orange edge once it is.
pub fn pick_card(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let f = forge(theme);
        button::Style {
            background: Some(
                if on {
                    Color { a: 0.06, ..ORANGE }.mix_over(f.card)
                } else {
                    f.card
                }
                .into(),
            ),
            text_color: theme.palette().text,
            border: Border {
                color: if on {
                    ORANGE
                } else if hovered(status) {
                    f.edge_hover
                } else {
                    f.edge
                },
                width: if on { 1.5 } else { 1.0 },
                radius: CARD_RADIUS.into(),
            },
            shadow: if hovered(status) {
                soft_shadow(theme, 6.0, 18.0, 0.5)
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }
}

/// The round tick on a card that can be picked.
pub fn check(on: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let f = forge(theme);
        container::Style {
            text_color: Some(Color::WHITE),
            background: on.then(|| ORANGE.into()),
            border: Border {
                color: if on { ORANGE } else { f.edge_hover },
                width: 1.5,
                radius: 999.0.into(),
            },
            ..container::Style::default()
        }
    }
}

/// A step of the walkthrough: done or current in orange.
pub fn dot(on: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(if on { ORANGE } else { forge(theme).edge_hover }.into()),
        border: Border {
            radius: 999.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// A soft orange disc behind the Rust gear, `strength` from 0 to 1.
pub fn glow(strength: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(
            Color {
                a: 0.16 * strength,
                ..ORANGE
            }
            .into(),
        ),
        border: Border {
            radius: 999.0.into(),
            ..Border::default()
        },
        shadow: Shadow {
            color: Color {
                a: 0.35 * strength,
                ..ORANGE
            },
            offset: Vector::ZERO,
            blur_radius: 60.0 * strength,
        },
        ..container::Style::default()
    }
}

/// A terminal window, dark in both themes.
pub fn terminal(_: &Theme) -> container::Style {
    container::Style {
        text_color: Some(color!(0xe7dccb)),
        background: Some(color!(0x191816).into()),
        border: Border {
            color: color!(0x302e2a),
            width: 1.0,
            radius: 12.0.into(),
        },
        ..container::Style::default()
    }
}

/// A note on an app's page: green for a drop-in, amber for something that
/// works differently.
pub fn callout(direct: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = relation(theme, direct);
        container::Style {
            text_color: Some(theme.palette().text),
            background: Some(Color { a: 0.12, ..c }.into()),
            border: Border {
                color: Color { a: 0.4, ..c },
                width: 1.0,
                radius: 12.0.into(),
            },
            ..container::Style::default()
        }
    }
}

/// A category tile on Discover, in its category's ink.
pub fn category_tile(ink: Ink) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let f = forge(theme);
        let ink = ink.base(theme);
        button::Style {
            background: Some(Color { a: 0.07, ..ink }.mix_over(f.card).into()),
            text_color: theme.palette().text,
            border: Border {
                color: if hovered(status) {
                    Color { a: 0.5, ..ink }
                } else {
                    f.edge
                },
                width: 1.0,
                radius: 14.0.into(),
            },
            ..button::Style::default()
        }
    }
}

trait MixOver {
    fn mix_over(self, ground: Color) -> Color;
}

impl MixOver for Color {
    /// This colour, with its alpha, laid over an opaque `ground`.
    fn mix_over(self, ground: Color) -> Color {
        let a = self.a;
        Color {
            r: ground.r + (self.r - ground.r) * a,
            g: ground.g + (self.g - ground.g) * a,
            b: ground.b + (self.b - ground.b) * a,
            a: 1.0,
        }
    }
}

/// A button that fills up as an install goes on.
pub fn fill_button(theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: forge(theme).chip.into(),
        bar: Color { a: 0.4, ..ORANGE }.into(),
        border: Border {
            radius: RADIUS.into(),
            ..Border::default()
        },
    }
}

/// The bar of anything that scrolls: a rounded piece in the edge colour with
/// no groove, stronger under the pointer and while it is dragged.
pub fn scrollbar(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let f = forge(theme);
    let rail = |over: bool, dragged: bool| {
        let share = match (dragged, over) {
            (true, _) => 0.4,
            (false, true) => 0.2,
            (false, false) => 0.0,
        };
        let border = Border {
            radius: (SCROLLBAR_WIDTH / 2.0).into(),
            ..Border::default()
        };
        scrollable::Rail {
            background: None,
            border,
            scroller: scrollable::Scroller {
                background: blend(f.edge_hover, f.body, share).into(),
                border,
            },
        }
    };
    let (vertical_rail, horizontal_rail) = match status {
        scrollable::Status::Active { .. } => (rail(false, false), rail(false, false)),
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: vertical,
            is_horizontal_scrollbar_hovered: horizontal,
            ..
        } => (rail(vertical, false), rail(horizontal, false)),
        scrollable::Status::Dragged {
            is_vertical_scrollbar_dragged: vertical,
            is_horizontal_scrollbar_dragged: horizontal,
            ..
        } => (rail(false, vertical), rail(false, horizontal)),
    };
    scrollable::Style {
        vertical_rail,
        horizontal_rail,
        ..scrollable::default(theme, status)
    }
}

/// The featured app on Discover: the website's warm hero in a card.
pub fn featured(theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: forge(theme).edge,
            width: 1.0,
            radius: CARD_RADIUS.into(),
        },
        ..hero(theme)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        let lin = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn fill(style: button::Style, ground: Color) -> Color {
        match style.background {
            Some(Background::Color(c)) => c.mix_over(ground),
            None => ground,
            other => panic!("not a plain fill: {other:?}"),
        }
    }

    #[test]
    fn the_chosen_segment_stands_out_from_its_track() {
        for (dark, floor) in [(false, 1.15), (true, 1.4)] {
            let t = theme(dark);
            let track = forge(&t).chip;
            let chosen = segment(true)(&t, button::Status::Active);
            let raised = contrast(fill(chosen, track), track);
            assert!(raised >= floor, "dark {dark}: {raised:.2}:1");
            let hover = segment(false)(&t, button::Status::Hovered);
            let hint = contrast(fill(hover, track), track);
            assert!(1.0 < hint && hint < raised, "dark {dark}: hover is {hint:.2}:1");
            for s in [chosen, hover, segment(false)(&t, button::Status::Active)] {
                let label = contrast(s.text_color, fill(s, track));
                assert!(label >= 4.5, "dark {dark}: the label is {label:.2}:1");
            }
        }
    }

    #[test]
    fn actions_are_rounded_rectangles_and_only_filters_are_pills() {
        let t = theme(false);
        for action in [primary, secondary, danger] {
            assert_eq!(action(&t, button::Status::Active).border.radius, RADIUS.into());
        }
        assert_eq!(fill_button(&t).border.radius, RADIUS.into());
        assert_eq!(filter(true)(&t, button::Status::Active).border.radius, 999.0.into());
    }

    #[test]
    fn a_scrollbar_takes_the_edge_colour_and_strengthens_when_used() {
        let status = |hovered, dragged| match (hovered, dragged) {
            (_, true) => scrollable::Status::Dragged {
                is_horizontal_scrollbar_dragged: false,
                is_vertical_scrollbar_dragged: true,
                is_horizontal_scrollbar_disabled: true,
                is_vertical_scrollbar_disabled: false,
            },
            (over, false) => scrollable::Status::Hovered {
                is_horizontal_scrollbar_hovered: false,
                is_vertical_scrollbar_hovered: over,
                is_horizontal_scrollbar_disabled: true,
                is_vertical_scrollbar_disabled: false,
            },
        };
        for dark in [false, true] {
            let t = theme(dark);
            let page = forge(&t).page;
            let bar = |s| match scrollbar(&t, s).vertical_rail.scroller.background {
                Background::Color(c) => c,
                other => panic!("not a plain fill: {other:?}"),
            };
            let [rest, hover, drag] = [(false, false), (true, false), (false, true)].map(|(h, d)| bar(status(h, d)));
            assert_eq!(rest, forge(&t).edge_hover);
            assert!(contrast(rest, page) < contrast(hover, page), "dark {dark}");
            assert!(contrast(hover, page) < contrast(drag, page), "dark {dark}");
        }
    }

    #[test]
    fn pending_reads_well_on_a_dialog_yet_stays_quieter_than_work_under_way() {
        for dark in [false, true] {
            let t = theme(dark);
            let paper = forge(&t).paper;
            let pending = contrast(pending(&t), paper);
            assert!(pending >= 4.5, "dark {dark}: {pending:.2}:1 is under WCAG AA");
            assert!(
                pending < contrast(muted(&t), paper),
                "dark {dark}: as loud as a running step"
            );
        }
    }
}
