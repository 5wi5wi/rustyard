//! Smooth wheel scrolling. iced moves a scrollable by a whole wheel notch
//! (60 px) in one frame, which reads as stutter. This wrapper takes each
//! notch and lets the page glide there over the next frames. Touchpads that
//! send pixel deltas pass through untouched; on Windows they send small parts
//! of a notch and glide too.

use iced::advanced::widget::operation::Scrollable;
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, touch, window};
use std::cell::Cell;
use std::time::Instant;

const NOTCH: f32 = 60.0;
/// How long a notch takes to brake when it comes on its own or in a quick
/// burst; with the push before it, about a fifth of a second in all.
const SNAPPY: f32 = 0.12;
/// The longest a notch may take: the last, far-apart notches of a wheel
/// that was let go.
const LONGEST: f32 = 0.4;
/// Notches further apart than this are separate scrolls, each snappy.
const SEPARATE: f32 = 0.3;
/// How hard the page may speed up, in pixels a second, each second.
const PUSH: f32 = 20_000.0;

/// Movement still to make. The page speeds up quickly, then brakes evenly
/// so it ends exactly where the wheel sent it. A notch that comes long after
/// the one before stretches over about twice that gap, so the slow end of a
/// spinning wheel stays one smooth glide instead of stop, then jump.
#[derive(Debug)]
struct Glide {
    left: f32,
    /// How fast the page moves towards `left`, in pixels a second.
    speed: f32,
    /// How long the notches still to go should take, in seconds.
    span: f32,
}

impl Default for Glide {
    fn default() -> Self {
        Glide {
            left: 0.0,
            speed: 0.0,
            span: SNAPPY,
        }
    }
}

impl Glide {
    /// A notch of `px`, `gap` seconds after the one before (None: the first).
    fn add(&mut self, px: f32, gap: Option<f32>) {
        if self.left * px < 0.0 {
            // Turned around: drop what was left of the other way.
            *self = Glide::default();
        }
        self.left += px;
        self.span = match gap {
            Some(g) if g <= SEPARATE => (g * 2.0).clamp(SNAPPY, LONGEST),
            _ => SNAPPY,
        };
    }

    /// Move on by `dt` seconds and return how far that is.
    fn step(&mut self, dt: f32) -> f32 {
        let (dist, sign) = (self.left.abs(), self.left.signum());
        if dist == 0.0 {
            return 0.0;
        }
        // The speed that covers what is left in `span` while braking evenly.
        let want = 2.0 * dist / self.span;
        self.speed = if self.speed < want {
            (self.speed + PUSH * dt).min(want)
        } else {
            (self.speed - self.speed * self.speed / (2.0 * dist) * dt).max(0.0)
        };
        let mut moved = (self.speed * dt).min(dist);
        if dist - moved < 0.3 {
            moved = dist;
            *self = Glide::default();
        } else {
            self.left -= moved * sign;
        }
        moved * sign
    }

    fn done(&self) -> bool {
        self.left == 0.0
    }
}

pub struct Smooth<'a, M, T, R> {
    content: Element<'a, M, T, R>,
    released_at: Option<&'a Cell<f32>>,
}

impl<'a, M, T, R> Smooth<'a, M, T, R> {
    pub fn released_at(self, offset: &'a Cell<f32>) -> Self {
        Smooth {
            released_at: Some(offset),
            ..self
        }
    }
}

struct Offset(f32);

impl Operation for Offset {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(&mut self, _: Option<&Id>, _: Rectangle, _: Rectangle, translation: Vector, _: &mut dyn Scrollable) {
        self.0 = translation.y;
    }
}

pub fn smooth<'a, M, T, R>(content: impl Into<Element<'a, M, T, R>>) -> Smooth<'a, M, T, R> {
    Smooth {
        content: content.into(),
        released_at: None,
    }
}

#[derive(Default)]
struct State {
    glide: Glide,
    last: Option<Instant>,
    notch: Option<Instant>,
}

impl<M, T, R: iced::advanced::Renderer> Widget<M, T, R> for Smooth<'_, M, T, R> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        theme: &T,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, operation: &mut dyn Operation) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x, y },
            }) if *x == 0.0 && cursor.is_over(layout.bounds()) => {
                let now = Instant::now();
                let gap = state.notch.map(|n| now.saturating_duration_since(n).as_secs_f32());
                state.notch = Some(now);
                state.glide.add(y * NOTCH, gap);
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                state.glide = Glide::default();
                state.last = None;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => {
                if let Some(released_at) = self.released_at {
                    let mut offset = Offset(0.0);
                    self.content
                        .as_widget_mut()
                        .operate(&mut tree.children[0], layout, renderer, &mut offset);
                    released_at.set(offset.0);
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) if !state.glide.done() => {
                let dt = state
                    .last
                    .map_or(1.0 / 60.0, |l| now.saturating_duration_since(l).as_secs_f32())
                    .clamp(0.001, 0.05);
                state.last = Some(*now);
                let step = state.glide.step(dt);
                if state.glide.done() {
                    state.last = None;
                } else {
                    shell.request_redraw();
                }
                let wheel = Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0.0, y: step },
                });
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    &wheel,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
            _ => {}
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &R,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &R,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, T, R>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

impl<'a, M: 'a, T: 'a, R: iced::advanced::Renderer + 'a> From<Smooth<'a, M, T, R>> for Element<'a, M, T, R> {
    fn from(s: Smooth<'a, M, T, R>) -> Self {
        Element::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    /// Feed notches at these millisecond gaps, a frame at a time, and
    /// return the speed of every frame and how far the page went.
    fn spin(gaps: &[u32], frames: usize) -> (Vec<f32>, f32, Glide) {
        let mut at: Vec<f32> = gaps
            .iter()
            .scan(0, |t, g| Some(std::mem::replace(t, *t + g) as f32 / 1000.0))
            .collect();
        let (mut glide, mut moved, mut speeds, mut prev) = (Glide::default(), 0.0, Vec::new(), None::<f32>);
        for frame in 0..frames {
            let now = frame as f32 * FRAME;
            at.retain(|t| {
                if *t > now {
                    return true;
                }
                glide.add(NOTCH, prev.map(|p| t - p));
                prev = Some(*t);
                false
            });
            let step = glide.step(FRAME);
            moved += step;
            speeds.push(step / FRAME);
        }
        (speeds, moved, glide)
    }

    #[test]
    fn one_notch_is_done_quickly() {
        let (speeds, moved, glide) = spin(&[0], 60);
        assert!(glide.done() && (moved - NOTCH).abs() < 0.01, "moved {moved}");
        let frames = speeds.iter().rposition(|s| *s > 0.0).unwrap() + 1;
        assert!(frames as f32 * FRAME <= 0.21, "took {frames} frames");
        // It starts moving at once, not after a slow wind-up.
        assert!(speeds[0] > 200.0, "first frame {}", speeds[0]);
    }

    #[test]
    fn a_wheel_spinning_down_does_not_jerk_the_page() {
        // Milliseconds between the notches of a fast scroll that is let go.
        let (speeds, moved, glide) = spin(&[18, 20, 25, 32, 45, 65, 95, 140, 190], 120);
        assert!(glide.done());
        assert!((moved - 9.0 * NOTCH).abs() < 0.01, "moved {moved}");
        // Once it is slowing down, no frame may go much faster than the one before.
        let top = (0..speeds.len())
            .max_by(|a, b| speeds[*a].total_cmp(&speeds[*b]))
            .unwrap();
        let jump = speeds[top..].windows(2).map(|w| w[1] - w[0]).fold(0.0, f32::max);
        assert!(jump < 400.0, "{jump} px/s faster in one frame");
    }

    #[test]
    fn turning_the_wheel_back_goes_back() {
        let mut glide = Glide::default();
        glide.add(NOTCH, None);
        glide.step(FRAME);
        glide.add(-NOTCH, Some(0.05));
        let moved: f32 = (0..60).map(|_| glide.step(FRAME)).sum();
        assert!(glide.done() && (moved + NOTCH).abs() < 0.01, "moved {moved}");
    }

    #[test]
    fn a_slow_frame_neither_overshoots_nor_gets_stuck() {
        let mut glide = Glide::default();
        glide.add(NOTCH, None);
        let mut moved = 0.0;
        for _ in 0..40 {
            let step = glide.step(0.05);
            assert!(step >= 0.0);
            moved += step;
        }
        assert!(glide.done() && (moved - NOTCH).abs() < 0.01);
    }

    use iced::advanced::clipboard;
    use iced::widget::{Space, scrollable};
    use std::time::Duration;

    struct Page {
        element: Element<'static, ()>,
        renderer: iced::Renderer,
        tree: Tree,
        node: layout::Node,
        released_at: &'static Cell<f32>,
    }

    impl Page {
        fn new() -> Page {
            let renderer =
                <iced::Renderer as renderer::Headless>::new(iced::Font::DEFAULT, 16.0.into(), Some("tiny-skia"));
            let renderer = iced::futures::executor::block_on(renderer).expect("a software renderer");
            let released_at: &'static Cell<f32> = Box::leak(Box::default());
            let content = scrollable(Space::new().width(100).height(5000)).height(300);
            let mut element = Element::from(smooth(content).released_at(released_at));
            let mut tree = Tree::new(&element);
            let limits = layout::Limits::new(Size::ZERO, Size::new(100.0, 300.0));
            let node = element.as_widget_mut().layout(&mut tree, &renderer, &limits);
            Page {
                element,
                renderer,
                tree,
                node,
                released_at,
            }
        }

        fn send(&mut self, event: Event) {
            self.element.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&self.node),
                mouse::Cursor::Available(iced::Point::new(50.0, 150.0)),
                &self.renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &Rectangle::with_size(Size::new(100.0, 300.0)),
            );
        }

        fn notch(&mut self) {
            self.send(Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
            }));
        }

        fn redraw(&mut self, at: Instant) {
            self.send(Event::Window(window::Event::RedrawRequested(at)));
        }

        fn offset(&mut self) -> f32 {
            let mut offset = Offset(f32::NAN);
            let layout = Layout::new(&self.node);
            self.element
                .as_widget_mut()
                .operate(&mut self.tree, layout, &self.renderer, &mut offset);
            offset.0
        }
    }

    #[test]
    fn a_click_tells_how_far_the_page_was_scrolled() {
        let mut page = Page::new();
        page.notch();
        page.redraw(Instant::now());
        assert_eq!(page.released_at.get(), 0.0);
        page.send(Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)));
        page.send(Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)));
        assert!(page.released_at.get() > 0.0);
        assert_eq!(page.released_at.get(), page.offset());
    }

    #[test]
    fn a_click_stops_the_glide() {
        let mut page = Page::new();
        page.notch();
        let now = Instant::now();
        page.redraw(now);
        let clicked_at = page.offset();
        page.send(Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)));
        for frame in 1..30 {
            page.redraw(now + Duration::from_millis(16 * frame));
        }
        assert_eq!(page.offset(), clicked_at);
    }
}
