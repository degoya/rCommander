//! What lies over a window's content - an open menu, a pick list - gets its events past the scope's
//! own `update`. It is told the key that is meant all the same ([`super::events::meant`]).

use iced::{
    Event, Size, Theme,
    advanced::{
        Clipboard, Layout, Overlay, Shell, layout, mouse, overlay::Element, renderer,
        widget::Operation,
    },
};

use super::events::meant;

pub(super) struct Over<'a, Message, Renderer>(Element<'a, Message, Theme, Renderer>);

/// `overlay`, told the keys that are meant.
pub(super) fn over<'a, Message, Renderer>(
    overlay: Element<'a, Message, Theme, Renderer>,
) -> Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    Element::new(Box::new(Over(overlay)))
}

impl<Message, Renderer> Overlay<Message, Theme, Renderer> for Over<'_, Message, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        self.0.as_overlay_mut().layout(renderer, bounds)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.0
            .as_overlay()
            .draw(renderer, theme, style, layout, cursor);
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.0.as_overlay_mut().operate(layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        self.0
            .as_overlay_mut()
            .update(&meant(event), layout, cursor, renderer, clipboard, shell);
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.0
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        layout: Layout<'b>,
        renderer: &Renderer,
    ) -> Option<Element<'b, Message, Theme, Renderer>> {
        self.0.as_overlay_mut().overlay(layout, renderer).map(over)
    }

    fn index(&self) -> f32 {
        self.0.as_overlay().index()
    }
}
