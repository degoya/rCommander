//! The status bar at the window's bottom (under the function-key bar of `file_ops/fkey_bar.rs`),
//! which tells whether the MCP server runs and where, that an update is there (RC-100-05), and
//! how many port forwards run (RC-110-03, `ssh.forwards_in_status_bar`) and how many server
//! files are being edited through copies (RC-110-01), a click away from their list.
//! The ways into the connection manager, the database dialog and the settings are in the menu
//! bar (RC-080-18).

use iced::{
    Element,
    widget::{Space, text},
};
use rc_engine::Forward;
use rcubes::status;

use super::{App, Message};
use crate::{
    i18n::t,
    mcp::McpStatus,
    theme::{
        self, Tokens, cubes,
        ellipsis::visible_lines,
        fit::{self, label_or_glyph, line},
    },
};

/// One quiet line: a start-up notice (or else the latest news) on the left, cut at its end with
/// the whole text in a tooltip when it does not fit; the waiting MCP questions, the calls allowed
/// for a session and the MCP server on the right, always whole.
pub(super) fn status_bar<'a>(app: &'a App, tokens: &'static Tokens) -> Element<'a, Message> {
    let mcp = match &app.mcp {
        McpStatus::Off => t!("status.mcp_off").to_owned(),
        McpStatus::Serving(address) => t!("status.mcp_on", address = address),
        McpStatus::Failed(reason) => t!("status.mcp_failed", error = reason),
    };
    let (left, color) = match (&app.notice, &app.info) {
        // What Shift does, while entries are dragged.
        _ if app.drag_hint().is_some() => (app.drag_hint().unwrap_or_default(), tokens.text),
        _ if app.slow.text().is_some() => (app.slow.text().unwrap_or_default(), tokens.text),
        (Some(notice), _) => (notice.as_str(), theme::iced_theme(tokens).palette().danger),
        (None, Some(info)) => (info.as_str(), tokens.text_secondary),
        (None, None) => ("", tokens.text_secondary),
    };
    let mcp = line(mcp)
        .size(theme::STATUS_SIZE)
        .color(tokens.text_secondary);
    // The message is cut at its end in the room the parts on the right leave (RC-110-17).
    status::status_bar(t!("status.name"), visible_lines(left).into_owned())
        .part(app.receive_status(tokens))
        .part(super::tabs::root_offer(app, tokens))
        .part(super::update_ui::notice(app, tokens))
        .part(super::mcp_confirm::status(&app.mcp_questions, tokens))
        .part(super::mcp_confirm::grants(&app.mcp_grants, tokens))
        .part(forwards(app, tokens))
        .part(super::quit::remote_edit::status(app, tokens))
        .part(mcp)
        .one_line()
        .look(cubes::bars::status(tokens, color))
        .into()
}

/// "Forwards: 2" while port forwards run, each in the tooltip as `127.0.0.1:5432 -> db:5432
/// (name)`; nothing while none runs or the setting hides it. Read from the engine each frame: a
/// lock and the few running ones.
fn forwards<'a>(app: &App, tokens: &'static Tokens) -> Element<'a, Message> {
    let Some((shown, tip)) = forwards_text(&app.engine.status_bar_forwards()) else {
        return Space::new().into();
    };
    let face = label_or_glyph(shown)
        .size(theme::STATUS_SIZE)
        .color(tokens.text_secondary)
        .wrapping(text::Wrapping::None);
    fit::tip(face, tip, tokens)
}

/// The status bar's count of the `running` forwards and its tooltip, one forward after the
/// other with its name in brackets; `None` while none runs.
fn forwards_text(running: &[Forward]) -> Option<(String, String)> {
    if running.is_empty() {
        return None;
    }
    let lines: Vec<String> = running
        .iter()
        .map(|forward| match &forward.name {
            Some(name) => format!("{} ({name})", forward.label()),
            None => forward.label(),
        })
        .collect();
    Some((
        t!("status.forwards", count = running.len()),
        lines.join(", "),
    ))
}

#[cfg(test)]
#[path = "status_bar_tests.rs"]
mod tests;
