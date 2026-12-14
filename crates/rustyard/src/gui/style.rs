//! Rustyard's visual identity ("Forge"): warm charcoal or paper grounds,
//! one copper accent, verdigris for relations and success. The mark is a
//! copper hex nut. Flat surfaces with thin borders, no gradients.

use iced::widget::{button, container, text_input};
use iced::{Border, Color, Font, Shadow, Theme, color, font, theme::Palette};

pub const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..Font::DEFAULT
};
pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};
pub const RADIUS: f32 = 8.0;

/// Surface colours the iced palette has no slot for.
pub struct Forge {
    pub sidebar: Color,
    pub surface: Color,
    pub line: Color,
    pub field: Color,
    pub field_line: Color,
    pub tile: Color,
    pub tile_line: Color,
    pub tile_text: Color,
    pub active: Color,
    pub on_primary: Color,
}

pub fn forge(theme: &Theme) -> Forge {
    if theme.extended_palette().is_dark {
        Forge {
            sidebar: color!(0x1b1713),
            surface: color!(0x1e1915),
            line: color!(0x2e2720),
            field: color!(0x1f1a15),
            field_line: color!(0x3a3128),
            tile: color!(0x2a2119),
            tile_line: color!(0x4a3a2b),
            tile_text: color!(0xf3c49c),
            active: color!(0x2a2119),
            on_primary: color!(0x15120f),
        }
    } else {
        Forge {
            sidebar: color!(0xede6db),
            surface: color!(0xfdfaf5),
            line: color!(0xe3d9ca),
            field: color!(0xfffdf9),
            field_line: color!(0xd3c6b3),
            tile: color!(0xf5e6d7),
            tile_line: color!(0xe2c6aa),
            tile_text: color!(0x8a4519),
            active: color!(0xf3e1cf),
            on_primary: color!(0xffffff),
        }
    }
}

pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme::custom(
            "Rustyard Forge Dark",
            Palette {
                background: color!(0x15120f),
                text: color!(0xefe7dc),
                primary: color!(0xd0773a),
                success: color!(0x6dbba6),
                warning: color!(0xd9a441),
                danger: color!(0xe0705c),
            },
        )
    } else {
        Theme::custom(
            "Rustyard Forge Light",
            Palette {
                background: color!(0xf6f1ea),
                text: color!(0x231d17),
                primary: color!(0xa65424),
                success: color!(0x2b7060),
                warning: color!(0x8f6212),
                danger: color!(0xb0412d),
            },
        )
    }
}

pub fn muted(theme: &Theme) -> Color {
    Color {
        a: 0.68,
        ..theme.palette().text
    }
}

pub fn faint(theme: &Theme) -> Color {
    Color {
        a: 0.5,
        ..theme.palette().text
    }
}

pub fn sidebar(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.sidebar.into()),
        border: Border {
            color: f.line,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

/// The one-pixel rule between the sidebar and the content.
pub fn divider(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(forge(theme).line.into()),
        ..container::Style::default()
    }
}

pub fn card(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.surface.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn panel(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(theme.palette().background.into()),
        border: Border {
            color: f.field_line,
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: iced::Vector::new(0.0, 8.0),
            blur_radius: 28.0,
        },
        ..container::Style::default()
    }
}

pub fn backdrop(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.55).into()),
        ..container::Style::default()
    }
}

pub fn code(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        background: Some(f.field.into()),
        border: Border {
            color: f.line,
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..container::Style::default()
    }
}

#[derive(Clone, Copy)]
pub enum Tone {
    Copper,
    Patina,
    Warn,
    Danger,
    Neutral,
}

fn tone_color(theme: &Theme, tone: Tone) -> Color {
    let p = theme.palette();
    match tone {
        Tone::Copper => p.primary,
        Tone::Patina => p.success,
        Tone::Warn => p.warning,
        Tone::Danger => p.danger,
        Tone::Neutral => muted(theme),
    }
}

pub fn badge(tone: Tone) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = tone_color(theme, tone);
        container::Style {
            text_color: Some(c),
            background: Some(Color { a: 0.1, ..c }.into()),
            border: Border {
                color: Color { a: 0.4, ..c },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        }
    }
}

/// A small filled copper count, as on the Updates entry.
pub fn count(theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(forge(theme).on_primary),
        background: Some(theme.palette().primary.into()),
        border: Border {
            radius: 10.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// Monogram tiles share one copper-tinted look, so the accent stays the
/// only strong colour on screen.
pub fn tile(theme: &Theme) -> container::Style {
    let f = forge(theme);
    container::Style {
        text_color: Some(f.tile_text),
        background: Some(f.tile.into()),
        border: Border {
            color: f.tile_line,
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..container::Style::default()
    }
}

pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let p = theme.extended_palette();
    let base = p.primary.base.color;
    let bg = match status {
        button::Status::Hovered => p.primary.strong.color,
        button::Status::Pressed => p.primary.weak.color,
        button::Status::Disabled => Color { a: 0.4, ..base },
        button::Status::Active => base,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: forge(theme).on_primary,
        border: Border {
            radius: RADIUS.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// The copper outline used for Install in lists: visible, but quieter
/// than a filled button repeated down the page.
pub fn outline(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hovered.then(|| f.active.into()),
        text_color: if theme.extended_palette().is_dark {
            f.tile_text
        } else {
            theme.palette().primary
        },
        border: Border {
            color: f.tile_line,
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..button::Style::default()
    }
}

pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Some(f.surface.into()),
        _ => None,
    };
    button::Style {
        background: bg,
        text_color: if status == button::Status::Disabled {
            faint(theme)
        } else {
            theme.palette().text
        },
        border: Border {
            color: f.field_line,
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..button::Style::default()
    }
}

pub fn danger(theme: &Theme, status: button::Status) -> button::Style {
    let c = theme.palette().danger;
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Color { a: 0.12, ..c }.into()),
        text_color: c,
        border: Border {
            color: Color { a: 0.6, ..c },
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..button::Style::default()
    }
}

pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let c = theme.palette().primary;
    button::Style {
        background: None,
        text_color: if status == button::Status::Hovered {
            theme.extended_palette().primary.strong.color
        } else {
            c
        },
        ..button::Style::default()
    }
}

/// A featured swap on Discover: a card that is also a button.
pub fn swap(theme: &Theme, status: button::Status) -> button::Style {
    let f = forge(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(f.surface.into()),
        text_color: theme.palette().text,
        border: Border {
            color: if hovered { f.tile_line } else { f.line },
            width: 1.0,
            radius: 10.0.into(),
        },
        ..button::Style::default()
    }
}

pub fn nav(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let f = forge(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if active {
                Some(f.active.into())
            } else if hovered {
                Some(f.surface.into())
            } else {
                None
            },
            text_color: if active {
                f.tile_text
            } else {
                Color {
                    a: 0.86,
                    ..theme.palette().text
                }
            },
            border: Border {
                radius: 6.0.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }
}

pub fn search(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let f = forge(theme);
    let p = theme.palette();
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: f.field.into(),
        border: Border {
            color: if focused { p.primary } else { f.field_line },
            width: if focused { 2.0 } else { 1.0 },
            radius: RADIUS.into(),
        },
        icon: muted(theme),
        placeholder: faint(theme),
        value: p.text,
        selection: Color { a: 0.35, ..p.primary },
    }
}
