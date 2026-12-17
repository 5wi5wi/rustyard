//! Smooth wheel scrolling. iced moves a scrollable by a whole wheel notch
//! (60 px) in one frame, which reads as stutter. This wrapper takes each
//! notch and lets the page glide there over the next frames. Touchpads that
//! send pixel deltas pass through untouched; on Windows they send small parts
//! of a notch and glide too.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};
use std::time::Instant;

const NOTCH: f32 = 60.0;
/// Higher settles faster. At 16/s a notch is done in about a third of a second,
/// longer than the gaps between the last notches of a spinning wheel.
const RATE: f32 = 16.0;

/// Movement still to make, as a critically damped spring. Its speed never
/// jumps. An ease that starts at full speed does: the last notches of a fast
/// scroll come far apart, and each gave a page that had almost stopped a jerk.
#[derive(Debug, Default)]
struct Glide {
    left: f32,
    /// How fast `left` changes, in pixels a second.
    speed: f32,
}

impl Glide {
    /// Move on by `dt` seconds and return how far that is.
    fn step(&mut self, dt: f32) -> f32 {
        let pull = self.speed + RATE * self.left;
        let decay = (-RATE * dt).exp();
        let left = (self.left + pull * dt) * decay;
        let speed = (self.speed - RATE * pull * dt) * decay;
        let step = self.left - left;
        if left.abs() < 0.5 && speed.abs() < 10.0 {
            let rest = self.left;
            *self = Glide::default();
            return rest;
        }
        *self = Glide { left, speed };
        step
    }

    fn done(&self) -> bool {
        self.left == 0.0 && self.speed == 0.0
    }
}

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
    glide: Glide,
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
                state.glide.left += y * NOTCH;
                shell.capture_event();
                shell.request_redraw();
                return;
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

    #[test]
    fn a_wheel_spinning_down_does_not_jerk_the_page() {
        // Milliseconds between the notches of a fast scroll that is let go.
        let gaps = [18, 20, 25, 32, 45, 65, 95, 140, 190];
        let mut notches: Vec<f32> = gaps
            .iter()
            .scan(0, |t, g| Some(std::mem::replace(t, *t + g) as f32 / 1000.0))
            .collect();
        let (mut glide, mut moved, mut speeds) = (Glide::default(), 0.0, Vec::new());
        for frame in 0..120 {
            let now = frame as f32 * FRAME;
            notches.retain(|t| {
                let due = *t <= now;
                glide.left += if due { NOTCH } else { 0.0 };
                !due
            });
            let step = glide.step(FRAME);
            moved += step;
            speeds.push(step / FRAME);
        }
        assert!(glide.done());
        assert!((moved - 9.0 * NOTCH).abs() < 0.01, "moved {moved}");
        // Once it is slowing down, no frame may suddenly go much faster.
        let top = (0..speeds.len())
            .max_by(|a, b| speeds[*a].total_cmp(&speeds[*b]))
            .unwrap();
        let jump = speeds[top..].windows(2).map(|w| w[1] - w[0]).fold(0.0, f32::max);
        assert!(jump < 200.0, "{jump} px/s faster in one frame");
    }

    #[test]
    fn a_slow_frame_neither_overshoots_nor_gets_stuck() {
        let mut glide = Glide {
            left: NOTCH,
            speed: 0.0,
        };
        let mut moved = 0.0;
        for _ in 0..40 {
            let step = glide.step(0.05);
            assert!(step >= 0.0);
            moved += step;
        }
        assert!(glide.done() && (moved - NOTCH).abs() < 0.01);
    }
}
