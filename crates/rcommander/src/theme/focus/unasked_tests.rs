use std::time::{Duration, Instant};

use iced::{
    event::Event,
    keyboard::{
        self, Key, Modifiers,
        key::{Named, NativeCode, Physical},
    },
};

use super::{Guard, PAUSE, is_arrow};

const STEP: Duration = Duration::from_millis(150);

#[test]
fn an_arrow_right_after_the_opening_is_ignored() {
    let opened = Instant::now();
    assert!(Guard::new(opened).ignores(opened));
    let almost = opened + PAUSE - Duration::from_millis(1);
    assert!(Guard::new(opened).ignores(almost));
    assert!(!Guard::new(opened).ignores(opened + PAUSE), "a pause");
}

/// Ten arrows over a second and a half, far past the pause counted from the opening: each is
/// ignored, and the first after a pause is the question's, as is every one from then on.
#[test]
fn a_burst_is_ignored_as_a_whole() {
    let opened = Instant::now();
    let mut guard = Guard::new(opened);
    let mut now = opened;
    for step in 0..10 {
        now += STEP;
        assert!(guard.ignores(now), "step {step}");
    }
    assert!(now > opened + PAUSE, "the burst crossed the pause");
    now += PAUSE;
    assert!(!guard.ignores(now), "after a pause");
    for _ in 0..3 {
        now += STEP;
        assert!(!guard.ignores(now), "the guard is over");
    }
}

#[test]
fn every_arrow_counts_and_no_other_key() {
    let key = |named, modifiers, repeat| {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(named),
            modified_key: Key::Named(named),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat,
        })
    };
    let none = Modifiers::default();
    for arrow in [
        Named::ArrowLeft,
        Named::ArrowRight,
        Named::ArrowUp,
        Named::ArrowDown,
    ] {
        assert!(is_arrow(&key(arrow, none, false)));
        assert!(is_arrow(&key(arrow, none, true)), "held");
        assert!(is_arrow(&key(arrow, Modifiers::SHIFT, false)), "marking");
    }
    for other in [Named::Enter, Named::Tab, Named::Space, Named::Escape] {
        assert!(!is_arrow(&key(other, none, false)), "{other:?}");
    }
}
