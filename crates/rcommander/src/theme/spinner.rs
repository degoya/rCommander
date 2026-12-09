//! A turning circle beside a text that says something runs (RC-120-20): a canvas that asks for
//! its own next frame, so no message and no subscription of the window drives it, and it stops
//! with the view that shows it.

use std::f32::consts::TAU;
use std::time::Duration;

use iced::{
    Color, Element, Radians, Rectangle, Renderer, Theme, mouse,
    time::Instant,
    widget::canvas::{self, Action, Canvas, Frame, Geometry, LineCap, Path, Stroke, path::Arc},
    window,
};

/// The side of the circle, about a line of text.
const SIDE: f32 = 14.0;
/// The width of its stroke.
const STROKE: f32 = 2.0;
/// One turn.
const TURN: Duration = Duration::from_millis(1000);
/// The time between two frames, about 30 a second.
const FRAME: Duration = Duration::from_millis(33);
/// How much of the circle is drawn.
const SWEEP: f32 = TAU * 0.75;

/// The circle in `color`.
struct Spinner {
    color: Color,
}

/// When the circle was first drawn, and its angle now.
#[derive(Default)]
struct State {
    start: Option<Instant>,
    angle: f32,
}

impl<Message> canvas::Program<Message> for Spinner {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &canvas::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let canvas::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let start = *state.start.get_or_insert(*now);
        state.angle = angle(now.saturating_duration_since(start));
        Some(Action::request_redraw_at(*now + FRAME))
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let arc = Arc {
            center: frame.center(),
            radius: (bounds.width.min(bounds.height) - STROKE) / 2.0,
            start_angle: Radians(state.angle),
            end_angle: Radians(state.angle + SWEEP),
        };
        frame.stroke(
            &Path::new(|builder| builder.arc(arc)),
            Stroke::default()
                .with_color(self.color)
                .with_width(STROKE)
                .with_line_cap(LineCap::Round),
        );
        vec![frame.into_geometry()]
    }
}

/// A turning circle in `color`, one line of text high.
pub fn spinner<'a, Message: 'a>(color: Color) -> Element<'a, Message> {
    Canvas::new(Spinner { color })
        .width(SIDE)
        .height(SIDE)
        .into()
}

/// The circle's angle `elapsed` after it was first drawn: one turn per [`TURN`].
fn angle(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / TURN.as_secs_f32()).fract() * TAU
}

#[cfg(test)]
#[path = "spinner_tests.rs"]
mod tests;
