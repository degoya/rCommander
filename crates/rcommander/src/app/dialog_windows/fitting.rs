//! Each dialog window as large as its content, at most the screen (RC-120-23). A window that is
//! a form alone ([`DialogWindow::fits_content`], RC-120-15) takes its content's height, grown or
//! shrunk, at each opening and whenever its content changes. A window with a list and a form
//! beside it ([`DialogWindow::has_form`]) opens at its first height each time and grows until the
//! form ([`crate::theme::form_area`]) no longer scrolls - the list takes what is left and scrolls.
//! On Windows a fitted window stays on the monitor it lies on, no larger than its work area
//! (`platform::dialog_window::keep_on_screen`); its form scrolls there.

use iced::{Task, window};

use super::{DialogWindow, DialogWindowMsg};
use crate::{
    app::{App, Effect, Message},
    platform,
    theme::{self, form_area::FormPart},
};

/// Less than this between two heights is no difference (a sensor's rounding).
const SLACK: f32 = 0.5;

/// What a window's form area reported since the window opened.
#[derive(Debug, Clone, Copy, Default)]
pub struct FormFit {
    content: Option<f32>,
    viewport: Option<f32>,
    /// Whether the window was fitted to its form since it opened.
    fitted: bool,
}

impl FormFit {
    /// The form area reported `height` for `part`: how much higher the window gets. Once both
    /// heights are known, the window is fitted; after that only content that grew grows it, so a
    /// window a person made smaller stays as it is.
    pub fn report(&mut self, part: FormPart, height: f32) -> Option<f32> {
        let grew = match part {
            FormPart::Content => {
                let grew = self.content.is_some_and(|before| height > before + SLACK);
                self.content = Some(height);
                grew
            }
            FormPart::Viewport => {
                self.viewport = Some(height);
                false
            }
        };
        let (Some(content), Some(viewport)) = (self.content, self.viewport) else {
            return None;
        };
        if self.fitted && !grew {
            return None;
        }
        self.fitted = true;
        let missing = content - viewport;
        (missing > SLACK).then_some(missing)
    }
}

/// What the form area of the window of `kind` reports.
pub fn form_report(kind: DialogWindow) -> impl Fn(FormPart, f32) -> Message + Clone {
    move |part, height| Message::DialogWindow(DialogWindowMsg::Form { kind, part, height })
}

impl App {
    /// The form area of the window of `kind` is `height` high (`part`): the window grows by what
    /// the form misses, kept on the screen.
    pub(super) fn form_reported(
        &mut self,
        kind: DialogWindow,
        part: FormPart,
        height: f32,
    ) -> Vec<Effect> {
        match self.dialog_windows.form_report(kind, part, height) {
            Some((id, missing)) => vec![Effect::Task(grow_height(id, missing))],
            None => Vec::new(),
        }
    }
}

/// Window `id` as high as `content` and the body's padding, its width as it is, kept on the
/// screen. The content is measured in the interface's units; the window is sized without the
/// text scale, so it is multiplied in (as `subscription.rs` does for the window's place).
pub(super) fn fit_height(id: window::Id, content: f32) -> Task<Message> {
    let height = (content + 2.0 * theme::layout::DIALOG_PADDING) * theme::access::text_scale();
    window::size(id)
        .then(move |size| window::resize(id, iced::Size::new(size.width, height)))
        .chain(platform::dialog_window::keep_on_screen(id))
}

/// Window `id` `missing` interface units higher, its width as it is, kept on the screen.
fn grow_height(id: window::Id, missing: f32) -> Task<Message> {
    let more = missing * theme::access::text_scale();
    window::size(id)
        .then(move |size| window::resize(id, iced::Size::new(size.width, size.height + more)))
        .chain(platform::dialog_window::keep_on_screen(id))
}

#[cfg(test)]
#[path = "fitting_tests.rs"]
mod tests;
