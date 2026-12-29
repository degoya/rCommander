//! Drawing the question a virus check asks before it loads files over a network (RC-130-65): how
//! many files and how much, what is over the limit, and what is not known beforehand. It is a
//! job's question, so it lies in the file operations' card or window (`file_ops/question.rs`).

use iced::{Element, widget::column};
use rc_engine::{JobId, ScanVolume};

use super::{ScanMsg, wrap};
use crate::{
    app::{Message, file_ops::SAFE_ID},
    format,
    i18n::t,
    theme::{Tokens, fit, layout},
};

/// The question's title.
pub fn title() -> &'static str {
    t!("scan.volume.title")
}

/// What the question says of `volume`, a sentence each.
pub fn sentences(volume: &ScanVolume) -> Vec<String> {
    let limit = format::size(volume.limit);
    let mut said = Vec::new();
    if volume.files > 0 {
        said.push(t!(
            "scan.volume.load",
            count = format::count(volume.files),
            amount = format::size(volume.bytes)
        ));
    }
    if volume.unsized_files > 0 {
        said.push(t!(
            "scan.volume.unsized",
            count = format::count(volume.unsized_files),
            limit = limit
        ));
    }
    if volume.larger_files > 0 {
        said.push(t!(
            "scan.volume.larger",
            count = format::count(volume.larger_files),
            amount = format::size(volume.larger_bytes),
            limit = limit
        ));
    }
    if volume.archives {
        said.push(t!("scan.volume.archives").to_owned());
    }
    said
}

/// The card's body for the question of a job, by its number: the ring starts on Cancel, which loads nothing.
pub fn body<'a>(
    (job, question): (JobId, u64),
    volume: &'a ScanVolume,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let place = rc_engine::shown_path(&volume.place).display().to_string();
    let mut content = column![fit::path_line(place, tokens.text, tokens)].spacing(10);
    for said in sentences(volume) {
        content = content.push(fit::prose(said));
    }
    let answer = |load| Some(wrap(ScanMsg::Load(job, question, load)));
    let load = layout::secondary_button(t!("scan.volume.yes"), answer(true));
    let cancel = layout::secondary_button_with_id(SAFE_ID, t!("scan.volume.no"), answer(false));
    content
        .push(layout::button_row(None, [load, cancel], []))
        .into()
}
