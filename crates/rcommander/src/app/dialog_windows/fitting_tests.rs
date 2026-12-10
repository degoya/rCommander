use super::{FormFit, whole_pixels};
use crate::theme::form_area::FormPart::{Content, Viewport};

#[test]
fn a_form_taller_than_its_area_grows_the_window_once_both_heights_are_known() {
    let mut fit = FormFit::default();
    assert_eq!(
        fit.report(Content, 700.0),
        None,
        "its area is not known yet"
    );
    assert_eq!(fit.report(Viewport, 580.0), Some(120.0));
    // The window grew: the area reports its new height, nothing more to do.
    assert_eq!(fit.report(Viewport, 700.0), None);
}

#[test]
fn a_form_that_fits_leaves_the_window_as_it_opened() {
    let mut fit = FormFit::default();
    assert_eq!(fit.report(Viewport, 580.0), None);
    assert_eq!(fit.report(Content, 400.0), None);
    assert_eq!(fit.report(Content, 400.2), None, "a sensor's rounding");
}

#[test]
fn a_window_made_smaller_by_hand_stays_until_its_form_grows() {
    let mut fit = FormFit::default();
    fit.report(Content, 500.0);
    assert_eq!(fit.report(Viewport, 600.0), None);
    // Made smaller: the form scrolls, the window stays.
    assert_eq!(fit.report(Viewport, 300.0), None);
    // A tab more in the form: the window grows to it.
    assert_eq!(fit.report(Content, 560.0), Some(260.0));
    // A form that shrinks shrinks nothing.
    assert_eq!(fit.report(Content, 400.0), None);
}

/// RC-120-43: a fraction of a pixel missing shows a scroll bar - the window grows by it.
#[test]
fn a_form_a_fraction_taller_than_its_area_grows_the_window() {
    let mut fit = FormFit::default();
    fit.report(Viewport, 400.0);
    let missing = fit.report(Content, 400.25).expect("a fraction is missing");
    assert!((missing - 0.25).abs() < 1e-4, "{missing}");
}

/// RC-120-43: the system rounds a window's size to the nearest pixel; a height rounded up to a
/// whole pixel loses nothing there, at every screen scale.
#[test]
fn a_height_is_rounded_up_to_whole_pixels() {
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 1.25 * 1.1] {
        for height in [302.0_f32, 302.1, 302.2, 302.3, 302.5, 302.9] {
            let fitted = whole_pixels(height, scale);
            let pixels = (fitted * scale).round();
            assert!(
                pixels / scale >= height,
                "{height} at {scale}: {fitted} is {pixels} pixels, {} units",
                pixels / scale
            );
            assert!(
                fitted - height < 1.0 / scale + 1e-3,
                "{height} at {scale}: {fitted}"
            );
        }
    }
}
