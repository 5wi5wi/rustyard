//! The window frame. On Windows and Linux Rustyard draws its own title bar
//! (drag area, minimise, maximise, close) and resize edges, so the window
//! reads as one surface. macOS keeps its native traffic lights over a
//! transparent title bar, which is what users there expect.

use iced::mouse::{self, Cursor};
use iced::widget::{canvas, column, container, mouse_area, row, stack};
use iced::window::{self, Direction};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Task, Theme, color};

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

/// One of the three window buttons, drawn so hover states match the theme
/// on every platform.
struct Button {
    op: Op,
}

impl<M: Clone> canvas::Program<M> for Button
where
    M: From<Op>,
{
    type State = bool;

    fn update(
        &self,
        hovered: &mut bool,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<canvas::Action<M>> {
        let over = cursor.is_over(bounds);
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if over => {
                Some(canvas::Action::publish(M::from(self.op)).and_capture())
            }
            canvas::Event::Mouse(_) if over != *hovered => {
                *hovered = over;
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        hovered: &bool,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let text = theme.palette().text;
        let close = matches!(self.op, Op::Close);
        if *hovered {
            let bg = if close {
                color!(0xc42b1c)
            } else {
                Color { a: 0.08, ..text }
            };
            f.fill_rectangle(Point::ORIGIN, bounds.size(), bg);
        }
        let ink = if *hovered && close {
            Color::WHITE
        } else {
            Color { a: 0.85, ..text }
        };
        let stroke = canvas::Stroke::default().with_color(ink).with_width(1.0);
        let c = Point::new((bounds.width / 2.0).round() + 0.5, (bounds.height / 2.0).round() + 0.5);
        let s = 5.0;
        let path = match self.op {
            Op::Minimize => canvas::Path::line(Point::new(c.x - s, c.y), Point::new(c.x + s, c.y)),
            Op::Maximize => canvas::Path::rectangle(Point::new(c.x - s, c.y - s), Size::new(2.0 * s, 2.0 * s)),
            _ => canvas::Path::new(|b| {
                b.move_to(Point::new(c.x - s, c.y - s));
                b.line_to(Point::new(c.x + s, c.y + s));
                b.move_to(Point::new(c.x + s, c.y - s));
                b.line_to(Point::new(c.x - s, c.y + s));
            }),
        };
        f.stroke(&path, stroke);
        vec![f.into_geometry()]
    }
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
    let button = |op| canvas(Button { op }).width(46).height(HEIGHT);
    row![drag, button(Op::Minimize), button(Op::Maximize), button(Op::Close)].into()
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
