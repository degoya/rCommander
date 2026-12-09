//! The line index (`rc_plugin_kit::lines`, RC-120-29): a checkpoint every so many lines or
//! bytes, from which `tokens` reads only the lines it is asked for; each keeps the state
//! this viewer's lexer is in at its line's start.

use crate::classify::LineState;

/// The line index over this viewer's lexer state.
pub(crate) type LineIndex = rc_plugin_kit::lines::LineIndex<LineState>;
