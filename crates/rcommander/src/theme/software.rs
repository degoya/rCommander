//! Drawing without a graphics device (RC-130-110). The software renderer draws only the part of the
//! window that changed, but the shadow of a card in it whole, so each partial picture laid the same
//! shadow over itself once more: the active panel's surroundings went dark and then black, until the
//! whole window was drawn again. So there are no shadows without a graphics device; the cards keep
//! their borders.

use std::sync::atomic::{AtomicBool, Ordering};

use iced::{
    Element, Length, Rectangle, Shadow, Theme,
    advanced::renderer::Headless as _,
    mouse,
    widget::canvas::{self, Canvas},
};

/// The software renderer draws the windows.
static SOFTWARE: AtomicBool = AtomicBool::new(false);

/// `shadow`, or none without a graphics device.
pub fn shadow(shadow: Shadow) -> Shadow {
    if SOFTWARE.load(Ordering::Relaxed) {
        Shadow::default()
    } else {
        shadow
    }
}

/// Draws nothing, and learns from the renderer it is given what draws. To lie under the window, so
/// that it is asked before the cards.
pub fn probe<'a, Message: 'a>() -> Element<'a, Message> {
    Canvas::new(Probe)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

struct Probe;

impl<Message> canvas::Program<Message> for Probe {
    type State = ();

    fn draw(
        &self,
        (): &(),
        renderer: &iced::Renderer,
        _: &Theme,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        SOFTWARE.store(renderer.name() == "tiny-skia", Ordering::Relaxed);
        Vec::new()
    }
}

#[cfg(test)]
#[path = "software_tests.rs"]
mod tests;
