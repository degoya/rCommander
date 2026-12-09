//! A form beside a list in a dialog's window (RC-120-23): it scrolls in the height it gets, and
//! tells how high its content is and how high it is itself, so the window can grow until the
//! form no longer scrolls - the list beside it takes what is left and scrolls.

use iced::{
    Element, Length, Size,
    widget::{scrollable, sensor},
};

/// Which of the two heights a form's area reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormPart {
    /// Its content's height: what it needs not to scroll.
    Content,
    /// Its own height: what it shows.
    Viewport,
}

/// `content` in a scrolling area of the whole width and height it gets, `report` told each
/// height of its content and of the area as it first shows and whenever it changes.
pub fn form_area<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    report: impl Fn(FormPart, f32) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let reported = |part: FormPart| {
        let report = report.clone();
        move |size: Size| report(part, size.height)
    };
    let measured = sensor(content)
        .on_show(reported(FormPart::Content))
        .on_resize(reported(FormPart::Content));
    let area = scrollable(measured)
        .width(Length::Fill)
        .height(Length::Fill);
    sensor(area)
        .on_show(reported(FormPart::Viewport))
        .on_resize(reported(FormPart::Viewport))
        .into()
}
