//! What a drag over the window does where it is let go, while the system runs it: on Windows the
//! window stands still while its own entries are dragged, so the drop target
//! (`platform/windows/drop_target.rs`) cannot ask the app. The app leaves it here, after every
//! message (`App::update`), and the drop target's sign at the pointer says it (RC-130-110).

use std::sync::Mutex;

use iced::{
    Color, Element, Length, Rectangle, Theme, mouse,
    widget::{
        canvas::{self, Canvas},
        stack,
    },
};
use rc_engine::{PanelId, PanelView};

use super::dropped::target_panel;
use crate::{
    app::{App, Message},
    i18n::t,
    recover::LockOrRecover as _,
    theme::{self, ellipsis},
};

/// The most characters of the folder; a longer one loses its middle.
const MAX_FOLDER: usize = 60;

static PLACES: Mutex<Option<Places>> = Mutex::new(None);

/// The window and the two panels in it, as drawn last.
static AREA: Mutex<(Rectangle, [Rectangle; 2])> = Mutex::new((NOWHERE, [NOWHERE; 2]));
const NOWHERE: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 0.0,
    height: 0.0,
};

/// Whether the point `across` and `down` the window (0 to 1) lies on a panel: the button bars and
/// the rest of the window take a drop in their own way, or not at all.
fn on_a_panel(across: f32, down: f32) -> bool {
    let (window, panels) = *AREA.lock_or_recover("drag.area");
    let at = iced::Point::new(across * window.width, down * window.height);
    panels.iter().any(|panel| panel.contains(at))
}

/// What is measured while it is drawn.
#[derive(Debug, Clone, Copy)]
pub(in crate::app) enum Part {
    Window,
    Panel(PanelId),
}

/// `content`, which fills its room, measured as `part` with every picture.
pub(in crate::app) fn measured<'a>(
    part: Part,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let measure = Canvas::new(part).width(Length::Fill).height(Length::Fill);
    stack![measure, content.into()].into()
}

impl canvas::Program<Message> for Part {
    type State = ();

    fn draw(
        &self,
        (): &(),
        _: &iced::Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut area = AREA.lock_or_recover("drag.area");
        match self {
            Self::Window => area.0 = bounds,
            Self::Panel(panel) => area.1[panel.index()] = bounds,
        }
        Vec::new()
    }
}

/// The panels under a drag.
#[derive(Debug, Clone, PartialEq)]
pub struct Places {
    /// As `dropped::target_panel` takes them.
    left_share: u16,
    maximized: Option<PanelId>,
    /// The folders of the panels that show one.
    folders: [Option<String>; 2],
    /// The panel whose own entries the system drags now.
    from: Option<PanelId>,
    look: Look,
}

/// The sign's colours, the window's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub back: Color,
    pub text: Color,
    pub edge: Color,
}

/// What letting go does.
#[derive(Debug, Clone, PartialEq)]
pub struct Sign {
    pub text: String,
    /// Whether the files go anywhere: not over the entries' own panel.
    pub goes: bool,
    pub look: Look,
}

impl Places {
    /// The sign `across` and `down` the window (0 to 1), for a move or a copy; `None` where the window
    /// has nothing to add to the system's own pointer, as over a terminal or a button bar.
    #[cfg_attr(
        not(any(windows, test)),
        allow(dead_code, reason = "asked by the Windows drop target only")
    )]
    pub fn sign(&self, across: f32, down: f32, moves: bool) -> Option<Sign> {
        if !on_a_panel(across, down) {
            return None;
        }
        let panel = target_panel(Some(across), self.left_share, self.maximized)?;
        if self.from == Some(panel) {
            return Some(Sign {
                text: t!("drag.sign_nothing").to_owned(),
                goes: false,
                look: self.look,
            });
        }
        let folder = self.folders[panel.index()].as_ref()?;
        let text = if moves {
            t!("drag.system_move", folder = folder)
        } else {
            t!("drag.system_copy", folder = folder)
        };
        Some(Sign {
            text,
            goes: true,
            look: self.look,
        })
    }
}

/// What the app left last.
#[cfg_attr(
    not(any(windows, test)),
    allow(dead_code, reason = "asked by the Windows drop target only")
)]
pub fn places() -> Option<Places> {
    PLACES.lock_or_recover("drag.places").clone()
}

impl App {
    /// Leaves the panels as they are now for a drag over the window.
    pub(in crate::app) fn leave_places(&self) {
        let now = self.drag_places();
        let mut left = PLACES.lock_or_recover("drag.places");
        if left.as_ref() != Some(&now) {
            *left = Some(now);
        }
    }

    fn drag_places(&self) -> Places {
        let folder = |panel| {
            let state = &self.pane(panel).state;
            (state.view == PanelView::Files).then(|| {
                let text = self.location_text(&state.path);
                middle(&ellipsis::visible(&text))
            })
        };
        let own = self.drag.own.as_ref().filter(|own| own.runs());
        let tokens = theme::tokens(self.dark);
        Places {
            left_share: self.resize.left_share(),
            maximized: self.maximized(),
            folders: PanelId::BOTH.map(folder),
            from: own.map(|own| own.from),
            look: Look {
                back: tokens.surface,
                text: tokens.text,
                edge: tokens.stroke,
            },
        }
    }
}

/// `text` without its middle when it is longer than [`MAX_FOLDER`].
fn middle(text: &str) -> String {
    let count = text.chars().count();
    if count <= MAX_FOLDER {
        return text.to_owned();
    }
    let half = MAX_FOLDER / 2;
    let start: String = text.chars().take(half - 1).collect();
    let end: String = text.chars().skip(count - half).collect();
    format!("{start}\u{2026}{end}")
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
