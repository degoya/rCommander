use super::FormFit;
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
