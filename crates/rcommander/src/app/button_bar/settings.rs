//! What the bars of the window read from the settings, and what the easy view makes of it
//! (RC-130-103).

use rc_engine::{ButtonBarId, settings::DEFAULT_BUTTON_PADDING};

/// The settings the bars read, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarSettings {
    /// `appearance.easy_view` (RC-130-103): the button bars and the command line read as off.
    pub easy: bool,
    /// `appearance.button_bar`.
    pub horizontal: bool,
    /// `appearance.vertical_button_bar`.
    pub vertical: bool,
    /// `buttonbar.horizontal`: the bar shown above the panels.
    pub horizontal_bar: ButtonBarId,
    /// `buttonbar.vertical`: the bar shown between them.
    pub vertical_bar: ButtonBarId,
    /// `buttonbar.icon_size`, in pixels.
    pub icon_size: u16,
    /// `buttonbar.button_padding`: the room around a symbol, in pixels on each side.
    pub padding: u16,
    /// `buttonbar.flat`: buttons without a frame.
    pub flat: bool,
    /// `appearance.drive_bar`.
    pub drive_bar: bool,
    /// `appearance.command_line`.
    pub command_line: bool,
    /// `appearance.status_bar`.
    pub status_bar: bool,
}

impl BarSettings {
    /// These settings read after `before`: in an easy view that goes on, what a command showed or
    /// hid for the session stays (RC-130-103).
    pub(super) fn after(self, before: &Self) -> Self {
        if !(self.easy && before.easy) {
            return self;
        }
        Self {
            horizontal: before.horizontal,
            vertical: before.vertical,
            command_line: before.command_line,
            ..self
        }
    }
}

impl Default for BarSettings {
    /// The schema's defaults: the button bar on, the vertical one off, every other bar shown.
    fn default() -> Self {
        Self {
            easy: false,
            horizontal: true,
            vertical: false,
            horizontal_bar: 0,
            vertical_bar: 0,
            icon_size: 24,
            padding: DEFAULT_BUTTON_PADDING as u16,
            flat: false,
            drive_bar: true,
            command_line: true,
            status_bar: true,
        }
    }
}
