//! The size and the turn a picture is shown at in the image view, and the keys that change them.

use super::{keys::ListerKey, lister::Lister};

/// Zoom steps of the image view.
const ZOOM_STEP: f32 = 1.25;
const ZOOM_MIN: f32 = 0.05;
const ZOOM_MAX: f32 = 16.0;

/// How the picture is shown: fit to the window, or at a scale; turned by quarters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub fit: bool,
    pub scale: f32,
    pub turns: u8,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            fit: true,
            scale: 1.0,
            turns: 0,
        }
    }
}

impl Lister {
    /// `+`, `-` and F in the image view.
    pub(super) fn zoom_key(&mut self, key: ListerKey) {
        let zoom = &mut self.zoom;
        match key {
            ListerKey::Fit => {
                zoom.fit = !zoom.fit;
                zoom.scale = 1.0;
            }
            ListerKey::ZoomIn => {
                let scale = if zoom.fit {
                    1.0
                } else {
                    zoom.scale * ZOOM_STEP
                };
                zoom.scale = scale.min(ZOOM_MAX);
                zoom.fit = false;
            }
            _ => {
                let scale = if zoom.fit {
                    1.0
                } else {
                    zoom.scale / ZOOM_STEP
                };
                zoom.scale = scale.max(ZOOM_MIN);
                zoom.fit = false;
            }
        }
    }
}
