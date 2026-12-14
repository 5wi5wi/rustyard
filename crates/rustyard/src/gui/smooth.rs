//! Smooth wheel scrolling. iced moves a scrollable by a whole wheel notch
//! (60 px) in one frame, which reads as stutter. This wrapper takes each
//! notch and hands it to the scrollable in shrinking steps over the next
//! frames, an exponential ease that settles in about 150 ms. Touchpads
//! already send pixel deltas and pass through untouched.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};
use std::time::Instant;

const NOTCH: f32 = 60.0;
/// Higher settles faster. 18/s leaves about 7% after 150 ms.
const RATE: f32 = 18.0;

pub struct Smooth<'a, M, T, R> {
    content: Element<'a, M, T, R>,
}

pub fn smooth<'a, M, T, R>(content: impl Into<Element<'a, M, T, R>>) -> Smooth<'a, M, T, R> {
    Smooth {
        content: content.into(),
    }
}

#[derive(Default)]
struct State {
    pending: f32,
    last: Option<Instant>,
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
                state.pending += y * NOTCH;
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            Event::Window(window::Event::RedrawRequested(now)) if state.pending != 0.0 => {
                let dt = state
                    .last
                    .map_or(1.0 / 60.0, |l| now.saturating_duration_since(l).as_secs_f32())
                    .clamp(0.001, 0.05);
                state.last = Some(*now);
                let mut step = state.pending * (1.0 - (-dt * RATE).exp());
                if (state.pending - step).abs() < 0.5 {
                    step = state.pending;
                }
                state.pending -= step;
                if state.pending == 0.0 {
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
