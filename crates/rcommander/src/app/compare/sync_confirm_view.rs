//! The question before the synchronize-dirs dialog's jobs start: what is copied each way, what is
//! deleted, and its buttons - on its card over the dialog, or in a window of its own.

use iced::{
    Element,
    widget::{Column, button},
};

use super::{CompareMsg, Confirm, Flag, SyncDialog, diff_view::flag, wrap};
use crate::{
    app::Message,
    format,
    i18n::t,
    theme::{Tokens, fit, icon::Icon, layout, settle},
};

/// The question before synchronizing, over the dialog while it is asked.
pub fn question<'a>(
    dialog: &'a SyncDialog,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    dialog
        .confirm
        .as_ref()
        .map(|confirm| confirmation(confirm, tokens))
}

/// The question before the jobs start, on its card over the dialog.
fn confirmation<'a>(confirm: &'a Confirm, tokens: &'static Tokens) -> Element<'a, Message> {
    Message::overlay(
        t!("sync.confirm_title"),
        confirmation_body(confirm),
        layout::SMALL_DIALOG_WIDTH,
        tokens,
    )
}

/// The question before synchronizing while it is asked, filling a window of its own (RC-080-23,
/// `dialog_windows/questions.rs`).
pub fn confirm_body(dialog: &SyncDialog) -> Option<Element<'_, Message>> {
    dialog.confirm.as_ref().map(confirmation_body)
}

/// A switch of the question with its access key.
fn keyed_switch<'a>(label: &'static str, on: bool, which: Flag) -> Element<'a, Message> {
    layout::check(label, on, true, move |on| {
        wrap(CompareMsg::SyncFlag(which, on))
    })
}

/// What the question says and asks, and its buttons: on its card, or filling its window.
fn confirmation_body(confirm: &Confirm) -> Element<'_, Message> {
    let summary = &confirm.summary;
    let switch = |label: String, on: bool, which: Flag| {
        flag(label, on, move |on| wrap(CompareMsg::SyncFlag(which, on)))
    };
    let mut body = Column::new().spacing(10);
    let right = summary.copy_to_right;
    if right.files > 0 {
        body = body.push(fit::prose(t!(
            "sync.confirm_copy_right",
            count = format::count(right.files),
            size = format::size(right.bytes)
        )));
    }
    let left = summary.copy_to_left;
    if left.files > 0 {
        body = body.push(fit::prose(t!(
            "sync.confirm_copy_left",
            count = format::count(left.files),
            size = format::size(left.bytes)
        )));
    }
    if confirm.has_deletes() {
        let deletes = t!(
            "sync.confirm_deletes",
            right = format::count(summary.delete_right),
            left = format::count(summary.delete_left)
        );
        body = body
            .push(switch(deletes, confirm.deletes, Flag::Deletes))
            .push(keyed_switch(
                t!("sync.confirm_permanent"),
                confirm.permanent,
                Flag::Permanent,
            ));
    }
    body = body.push(keyed_switch(
        t!("sync.confirm_ask_overwrite"),
        confirm.ask_overwrite,
        Flag::AskOverwrite,
    ));
    // Enter runs.
    let body = body.push(layout::button_row(
        Some(layout::primary_icon_button(
            Icon::Synchronize,
            t!("sync.confirm_run"),
            Some(wrap(CompareMsg::SyncRun)),
        )),
        [layout::safe_button(
            Icon::Close,
            t!("sync.confirm_cancel"),
            button::secondary,
            Some(wrap(CompareMsg::SyncCancelConfirm)),
        )],
        [],
    ));
    settle::question("sync", body)
}
