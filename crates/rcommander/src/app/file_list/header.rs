//! The head of the full view: each title's whole cell sorts (a click by the column,
//! again the other way round, as in Total Commander), filled while the pointer is on it; the
//! sorted column's title carries an arrow. Inside an archive the packed size, on a server the rights,
//! where switched on the owner, which sort by nothing. The gap left of each fixed column's title is
//! its grip (RC-010-20): dragged, it sets the column's width - a column set's in the set
//! (RC-100-90); double-clicked, the default (`app/resize.rs`). A column set's titles are its own; a
//! plugin's column counts the files a sort by it still asks, and says in a tooltip why it is empty. A
//! right click on the head opens the menu of the column sets (Total Commander's
//! `cm_SrcCustomViewMenu`).

use rc_engine::{PanelId, SortKey};
use rcubes::table::{self, Event, Width};

use super::{columns::Column, shown::Shown};
use crate::{
    app::{Message, panel::Pane, resize::ResizeMsg},
    format::percent,
    i18n::t,
    theme::ellipsis,
};

/// The columns of `shown` for the table, which knows each by its place; their widths, held at the
/// default list font size, at `scale`.
pub(super) fn columns(pane: &Pane, shown: &[Shown], scale: f32) -> Vec<table::Column<usize>> {
    let column = |(at, shown): (usize, &Shown)| {
        let width = shown.width.map_or(Width::REST, |now| Width::Fixed {
            now: now * scale,
            least: shown.least * scale,
            most: shown.most * scale,
        });
        let words = words(pane, shown);
        let words = ellipsis::visible_text(words.into(), false).into_owned();
        let mut column = table::Column::new(at, words, width).leaves(None);
        if shown.right {
            column = column.right();
        }
        if sort_key(shown).is_none() {
            column = column.unsorted();
        }
        if shown.grip.is_none() {
            column = column.fixed_width();
        }
        match shown.notice {
            Some(notice) => column.tip(notice),
            None => column,
        }
    };
    shown.iter().enumerate().map(column).collect()
}

/// What the head of `side` over `shown` sends.
pub(super) fn on_columns(
    side: PanelId,
    shown: &[Shown],
    scale: f32,
) -> impl Fn(Event<usize>) -> Message + use<> {
    let sorts: Vec<_> = shown.iter().map(sort_key).collect();
    let grips: Vec<_> = shown.iter().map(|shown| shown.grip).collect();
    move |event| {
        let resize = match event {
            Event::Sort(at) => {
                return sorts[at].map_or(Message::Press, |key| Message::SortBy(side, key));
            }
            Event::Width(at, Some(width)) => {
                grips[at].map(|target| ResizeMsg::Width(target, width / scale))
            }
            Event::Width(at, None) => grips[at].map(ResizeMsg::Reset),
            Event::Held(at) => grips[at].map(ResizeMsg::Held),
            Event::Menu { .. } | Event::Beside { .. } => Some(ResizeMsg::Menu(side)),
            // The columns keep their order. Every button that goes down sends this one already.
            _ => None,
        };
        resize.map_or(Message::Press, Message::Resize)
    }
}

/// The key a click on the title of `shown` sorts by. A plugin's column without its plugin has none.
fn sort_key(shown: &Shown) -> Option<SortKey> {
    shown.column.sort_key().filter(|_| shown.notice.is_none())
}

/// The title of `shown`, with the arrow of the sorted column.
fn words(pane: &Pane, shown: &Shown) -> String {
    let sort = pane.state.sort;
    let name = shown.title.as_deref().unwrap_or(title(shown.column));
    let progress = pane.state.columns.content_progress;
    match sort_key(shown) {
        // Sorted by a plugin's field once every file has answered (RC-120-42).
        Some(SortKey::Plugin(field))
            if sort.key == SortKey::Plugin(field) && progress.is_some() =>
        {
            let share = progress.map_or(0.0, |at| at.done as f32 / at.total.max(1) as f32);
            t!("column.sorting", percent = percent(share), column = name)
        }
        Some(key) if key == sort.key && sort.descending => t!("column.sorted_down", column = name),
        Some(key) if key == sort.key => t!("column.sorted_up", column = name),
        _ => name.to_owned(),
    }
}

fn title(shown: Column) -> &'static str {
    match shown {
        Column::Name => t!("column.name"),
        Column::Ext => t!("column.ext"),
        Column::Size => t!("column.size"),
        Column::Packed => t!("column.packed"),
        Column::Date => t!("column.date"),
        Column::Rights => t!("column.rights"),
        Column::Owner => t!("column.owner"),
        Column::Created => t!("column.field.created"),
        Column::Accessed => t!("column.field.accessed"),
        Column::Attributes => t!("column.field.attributes"),
        Column::User => t!("column.field.owner"),
        Column::Group => t!("column.field.group"),
        Column::Comment => t!("column.field.comment"),
        Column::Git => t!("column.field.git"),
        // Named by `plugin_cell::named`, which every list's columns pass.
        Column::Plugin(_) => "",
    }
}
