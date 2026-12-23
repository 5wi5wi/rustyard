use iced::widget::{button, center, column, container, mouse_area, row, stack, text};
use iced::window::{self, Direction};
use iced::{Color, Element, Length, Size, Task, Theme, border, color, mouse};

pub const DRAWS_OWN_FRAME: bool = !cfg!(target_os = "macos");
pub const TITLE_BAR_HEIGHT: f32 = if DRAWS_OWN_FRAME { 36.0 } else { 28.0 };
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
        decorations: !DRAWS_OWN_FRAME,
        icon: icon(),
        ..window::Settings::default()
    };
    #[cfg(target_os = "macos")]
    {
        s.platform_specific.title_hidden = true;
        s.platform_specific.titlebar_transparent = true;
        s.platform_specific.fullsize_content_view = true;
    }
    // EXTERNAL: Linux desktops match a window to its .desktop file by the Wayland app id or X11 WM_CLASS; without a match the dock shows a generic icon.
    #[cfg(target_os = "linux")]
    {
        s.platform_specific.application_id = APP_ID.to_string();
    }
    s
}

#[cfg(target_os = "linux")]
const APP_ID: &str = "io.github.rustyardorg.rustyard";

pub fn icon() -> Option<window::Icon> {
    let img = image::load_from_memory(include_bytes!("../../assets/logo-64.png"))
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    window::icon::from_rgba(img.into_raw(), w, h).ok()
}

// EXTERNAL: any canvas in a window makes iced_wgpu keep two window-sized textures for antialiasing.
pub fn window_button<'a, M: Clone + From<Op> + 'a>(op: Op) -> Element<'a, M> {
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
        .height(TITLE_BAR_HEIGHT)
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

pub fn strip<'a, M: Clone + From<Op> + 'a>(trailing: bool) -> Element<'a, M> {
    let drag = mouse_area(container(row![]).width(Length::Fill).height(TITLE_BAR_HEIGHT))
        .on_press(M::from(Op::Drag))
        .on_double_click(M::from(Op::Maximize));
    if !(trailing && DRAWS_OWN_FRAME) {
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

pub fn frame<'a, M: Clone + From<Op> + 'a>(content: Element<'a, M>) -> Element<'a, M> {
    if !DRAWS_OWN_FRAME {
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
