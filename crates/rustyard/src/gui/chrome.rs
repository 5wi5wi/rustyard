//! The window frame. On Windows and Linux Rustyard draws its own title bar
//! (drag area, minimise, maximise, close) and resize edges, so the window
//! reads as one surface. macOS keeps its native traffic lights over a
//! transparent title bar, which is what users there expect.

use iced::widget::{button, center, column, container, mouse_area, row, stack, text};
use iced::window::{self, Direction};
use iced::{Color, Element, Length, Size, Task, Theme, border, color, mouse};

/// Whether Rustyard draws the frame itself.
pub const CUSTOM: bool = !cfg!(target_os = "macos");
/// Height of the title-bar strip at the top of the window.
pub const HEIGHT: f32 = if CUSTOM { 36.0 } else { 28.0 };
const EDGE: f32 = 5.0;

#[derive(Debug, Clone, Copy)]
pub enum Op {
    Drag,
    Minimize,
    Maximize,
    Close,
    Resize(Direction),
}

pub fn apply<M: Send + 'static>(op: Op) -> Task<M> {
    window::latest().and_then(move |id| match op {
        Op::Drag => window::drag(id),
        Op::Minimize => window::minimize(id, true),
        Op::Maximize => window::toggle_maximize(id),
        Op::Close => window::close(id),
        Op::Resize(d) => window::drag_resize(id, d),
    })
}

pub fn settings() -> window::Settings {
    #[allow(unused_mut)]
    let mut s = window::Settings {
        size: Size::new(1180.0, 780.0),
        min_size: Some(Size::new(860.0, 560.0)),
        decorations: !CUSTOM,
        icon: icon(),
        ..window::Settings::default()
    };
    #[cfg(target_os = "macos")]
    {
        s.platform_specific.title_hidden = true;
        s.platform_specific.titlebar_transparent = true;
        s.platform_specific.fullsize_content_view = true;
    }
    // Wayland's app id and X11's WM_CLASS. Desktops match the window to the
    // launcher the Linux packages install, packaging/linux/<APP_ID>.desktop,
    // by this name; without it the dock shows a generic icon.
    #[cfg(target_os = "linux")]
    {
        s.platform_specific.application_id = APP_ID.to_string();
    }
    s
}

/// Same as the macOS bundle id and the Linux launcher's file name.
#[cfg(target_os = "linux")]
const APP_ID: &str = "io.github.rustyardorg.rustyard";

/// The Rustyard mark as window and taskbar icon.
fn icon() -> Option<window::Icon> {
    let img = image::load_from_memory(include_bytes!("../../assets/logo-64.png"))
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    window::icon::from_rgba(img.into_raw(), w, h).ok()
}

/// One of the three window buttons. Built from plain boxes and a character:
/// a canvas would make the renderer smooth the whole window's edges, at the
/// cost of two window-sized textures, for three small icons.
fn window_button<'a, M: Clone + From<Op> + 'a>(op: Op) -> Element<'a, M> {
    let ink = |theme: &Theme| Color {
        a: 0.85,
        ..theme.palette().text
    };
    let icon: Element<'a, M> = match op {
        Op::Minimize => container(row![])
            .width(11)
            .height(1)
            .style(move |t| container::background(ink(t)))
            .into(),
        Op::Maximize => container(row![])
            .width(11)
            .height(11)
            .style(move |t| container::Style::default().border(border::color(ink(t)).width(1)))
            .into(),
        // The character sits below the middle of its line.
        _ => container(text("\u{d7}").size(25).line_height(1.0).font(iced::Font {
            weight: iced::font::Weight::Light,
            ..super::style::UI
        }))
        .padding(iced::Padding::ZERO.bottom(7))
        .into(),
    };
    let close = matches!(op, Op::Close);
    button(center(icon))
        .width(46)
        .height(HEIGHT)
        .padding(0)
        .on_press(M::from(op))
        .style(move |theme, status| {
            let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let hover = if close {
                color!(0xc42b1c)
            } else {
                Color {
                    a: 0.08,
                    ..theme.palette().text
                }
            };
            button::Style {
                background: over.then(|| hover.into()),
                text_color: if over && close { Color::WHITE } else { ink(theme) },
                ..button::Style::default()
            }
        })
        .into()
}

/// A strip that moves the window when dragged and maximises it on a
/// double click. `trailing` holds the window buttons, if this strip has them.
pub fn strip<'a, M: Clone + From<Op> + 'a>(trailing: bool) -> Element<'a, M> {
    let drag = mouse_area(container(row![]).width(Length::Fill).height(HEIGHT))
        .on_press(M::from(Op::Drag))
        .on_double_click(M::from(Op::Maximize));
    if !(trailing && CUSTOM) {
        return drag.into();
    }
    row![
        drag,
        window_button(Op::Minimize),
        window_button(Op::Maximize),
        window_button(Op::Close)
    ]
    .into()
}

/// Wraps the whole window in invisible edges that resize it.
pub fn frame<'a, M: Clone + From<Op> + 'a>(content: Element<'a, M>) -> Element<'a, M> {
    if !CUSTOM {
        return content;
    }
    let edge = |d: Direction, w: Length, h: Length, i: mouse::Interaction| {
        mouse_area(container(row![]).width(w).height(h))
            .interaction(i)
            .on_press(M::from(Op::Resize(d)))
    };
    let (fill, e) = (Length::Fill, Length::Fixed(EDGE));
    let corner = |d| edge(d, e, e, mouse::Interaction::ResizingDiagonallyDown);
    let corner2 = |d| edge(d, e, e, mouse::Interaction::ResizingDiagonallyUp);
    let horiz = mouse::Interaction::ResizingHorizontally;
    let vert = mouse::Interaction::ResizingVertically;
    let edges = column![
        row![
            corner(Direction::NorthWest),
            edge(Direction::North, fill, e, vert),
            corner2(Direction::NorthEast)
        ],
        row![
            edge(Direction::West, e, fill, horiz),
            container(row![]).width(fill).height(fill),
            edge(Direction::East, e, fill, horiz)
        ]
        .height(fill),
        row![
            corner2(Direction::SouthWest),
            edge(Direction::South, fill, e, vert),
            corner(Direction::SouthEast)
        ],
    ];
    stack![content, edges].into()
}
