use std::f32::consts::TAU;
use std::time::Duration;

use super::{TURN, angle};

#[test]
fn the_circle_turns_once_per_turn_and_starts_over() {
    assert!(angle(Duration::ZERO).abs() < f32::EPSILON);
    assert!((angle(TURN / 4) - TAU / 4.0).abs() < 1e-4);
    assert!((angle(TURN / 2) - TAU / 2.0).abs() < 1e-4);
    assert!(angle(TURN).abs() < 1e-4, "a whole turn is where it began");
    assert!((angle(TURN * 3 + TURN / 4) - TAU / 4.0).abs() < 1e-3);
}
