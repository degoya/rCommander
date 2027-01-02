//! Without a graphics device a card has no shadow.

use iced::{Color, Font, Pixels, Vector};

use super::*;
use crate::theme;

#[tokio::test]
async fn drawn_in_software_the_cards_have_no_shadows() {
    let some = Shadow {
        color: Color::BLACK,
        offset: Vector::ZERO,
        blur_radius: 8.0,
    };
    assert_eq!(shadow(some), some, "nothing is drawn yet");
    let renderer = <iced::Renderer as iced::advanced::renderer::Headless>::new(
        Font::DEFAULT,
        Pixels(13.0),
        Some("tiny-skia"),
    )
    .await
    .expect("the software renderer");
    let program: &dyn canvas::Program<(), State = ()> = &Probe;
    let away = mouse::Cursor::Unavailable;
    program.draw(&(), &renderer, &Theme::Light, Rectangle::default(), away);
    assert_eq!(shadow(some), Shadow::default());
    let tokens = theme::tokens(false);
    for card in [theme::panel(tokens, true), theme::dialog(tokens)] {
        assert_eq!(card.shadow, Shadow::default());
    }
}
