//! Each dialog window as large as its content, at most the screen (RC-120-23). A window that is
//! a form alone ([`DialogWindow::fits_content`], RC-120-15) takes its content's height, grown or
//! shrunk, at each opening and whenever its content changes. A window with a list and a form
//! beside it ([`DialogWindow::has_form`]) opens at its first height each time and grows until the
//! form ([`crate::theme::form_area`]) no longer scrolls - the list takes what is left and scrolls.
//! On Windows a fitted window stays on the monitor it lies on, no larger than its work area
//! (`platform::dialog_window::keep_on_screen`); its form scrolls there. On Wayland no window is
//! fitted (`platform::dialog_window::resizes`): it opens where a person left its height, at first
//! at [`DialogWindow::default_size`], and its form scrolls.

use iced::{Task, window};

use super::{DialogWindow, DialogWindowMsg};
use crate::{
    app::{App, Effect, Message},
    platform,
    theme::{self, form_area::FormPart},
};

/// Less than this between two heights of the content is no growth (a sensor's rounding).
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
        // Any fraction missing shows a scroll bar (RC-120-43).
        let missing = content - viewport;
        (missing > 0.0).then_some(missing)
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
            Some((id, missing)) if !self.dialog_windows.keeps_size => {
                vec![Effect::Task(grow_height(id, missing))]
            }
            _ => Vec::new(),
        }
    }

    /// The content of the window of `kind` is `height` high: the window gets as high.
    pub(super) fn content_reported(&mut self, kind: DialogWindow, height: f32) -> Vec<Effect> {
        match self.dialog_windows.id_of(kind) {
            Some(id) if !self.dialog_windows.keeps_size => {
                vec![Effect::Task(fit_height(id, height))]
            }
            _ => Vec::new(),
        }
    }
}

/// Window `id` as high as `content` and the body's padding, its width as it is, kept on the
/// screen.
fn fit_height(id: window::Id, content: f32) -> Task<Message> {
    resize_height(id, move |_| content + 2.0 * theme::layout::DIALOG_PADDING)
}

/// Window `id` `missing` interface units higher, its width as it is, kept on the screen.
fn grow_height(id: window::Id, missing: f32) -> Task<Message> {
    resize_height(id, move |now| now + missing)
}

/// Window `id` as high as `height` of its height now, its width as it is, kept on the screen.
/// iced sizes a window in the interface's units - the screen's scale and the text scale both
/// in them -, and the system rounds the size to the nearest pixel: the height is rounded up to
/// a whole pixel, or the fraction lost scrolls the content (RC-120-43).
fn resize_height(
    id: window::Id,
    height: impl Fn(f32) -> f32 + Copy + Send + 'static,
) -> Task<Message> {
    let text = theme::access::text_scale();
    window::scale_factor(id)
        .then(move |screen| {
            window::size(id).then(move |size| {
                let height = whole_pixels(height(size.height), screen * text);
                window::resize(id, iced::Size::new(size.width, height))
            })
        })
        .chain(platform::dialog_window::keep_on_screen(id))
}

/// `height` rounded up to whole pixels at `scale` pixels per unit.
fn whole_pixels(height: f32, scale: f32) -> f32 {
    (height * scale).ceil() / scale
}

#[cfg(test)]
#[path = "fitting_tests.rs"]
mod tests;
