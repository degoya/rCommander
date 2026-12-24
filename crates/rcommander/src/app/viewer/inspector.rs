//! The inspector under the preview in the preview column (`panels.preview_inspector`, off by
//! default): the entry under the active panel's cursor in two sections, General (name, kind,
//! size, location, created, modified and accessed) and Permissions (owner, group and the mode as
//! `rwx` and octal; on Windows the attribute flags). It shows what the panel's listing holds
//! about the entry and nothing else: no disk, server or archive is asked, so an archive, a server
//! or a device shows the facts its listing carried and leaves the rest out. It describes the
//! entry the preview shows, not the one under the cursor, so on a server's panel it keeps
//! the file in step with the preview while the cursor rests, and like the preview it waits for
//! the first key or click.
//!
//! A click on a section's heading folds it; the same is `view.fold_preview_inspector` (also the
//! command palette's rows, one per section, and an MCP tool), whose `section` names one section
//! or, omitted, all. The folds are kept across restarts (`store.rs`). `view.toggle_preview_
//! inspector` shows or hides the inspector for the session.

use iced::{
    Alignment, Element, Length,
    mouse::Interaction,
    widget::{column, container, mouse_area, row, scrollable},
};
use rc_engine::{Command, Entry, EntryKind, InspectorSection, PanelView, VfsPath};

use super::{ViewerMessage, wrap};

mod store;

use crate::{
    app::{App, Effect, Message, file_list::divider},
    format,
    i18n::t,
    theme::{
        self, Tokens,
        fit::{self, line},
    },
};
pub use store::{InspectorMsg, Store};

/// The width of a label of a fact: the widest of them in English, German, French and Spanish.
const LABEL_WIDTH: f32 = 112.0;
/// The most room the inspector takes from the preview: what lies beyond it scrolls.
const MAX_HEIGHT: f32 = 12.0 * theme::ROW_HEIGHT;
/// The share of the column's height the inspector takes at most, so a short window keeps the
/// preview two thirds of it.
const MAX_SHARE: f32 = 1.0 / 3.0;

/// The most height the inspector takes in a column `height` tall.
pub fn cap(height: f32) -> f32 {
    (height * MAX_SHARE).min(MAX_HEIGHT)
}
/// The sections in the order they are drawn.
const SECTIONS: [InspectorSection; 2] = [InspectorSection::General, InspectorSection::Permissions];

/// Which sections are folded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Folds {
    general: bool,
    permissions: bool,
}

impl Folds {
    /// Whether `section` is folded.
    pub fn folded(self, section: InspectorSection) -> bool {
        match section {
            InspectorSection::General => self.general,
            InspectorSection::Permissions => self.permissions,
        }
    }

    /// `section` folded or unfolded (`folded`), every section without one; `None` turns it over,
    /// and all sections fold unless all that are `shown` (all, when none is) are folded already.
    pub fn set(
        &mut self,
        section: Option<InspectorSection>,
        folded: Option<bool>,
        shown: &[InspectorSection],
    ) {
        let chosen = section.map_or_else(|| SECTIONS.to_vec(), |one| vec![one]);
        let basis = match section {
            None if !shown.is_empty() => shown,
            _ => &chosen,
        };
        let value = folded.unwrap_or_else(|| basis.iter().any(|one| !self.folded(*one)));
        for one in chosen {
            match one {
                InspectorSection::General => self.general = value,
                InspectorSection::Permissions => self.permissions = value,
            }
        }
    }
}

/// One line of a section: what it is and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
}

fn fact(label: &'static str, value: impl Into<String>) -> Fact {
    Fact {
        label,
        value: value.into(),
    }
}

/// The General facts of `entry`, which lies in `folder`: what the listing knows of it.
pub fn general(entry: &Entry, folder: &VfsPath) -> Vec<Fact> {
    let kind = match &entry.kind {
        EntryKind::File => t!("props.kind_file").to_owned(),
        EntryKind::Dir => t!("props.kind_dir").to_owned(),
        EntryKind::Symlink { target, .. } => t!("props.kind_link", target = target.display()),
        EntryKind::Other => t!("props.kind_other").to_owned(),
    };
    let mut facts = vec![
        fact(t!("props.name"), entry.name.as_str()),
        fact(t!("props.type"), kind),
    ];
    if matches!(entry.kind, EntryKind::File | EntryKind::Symlink { .. }) && !entry.is_dir_like() {
        let size = t!(
            "props.size_bytes",
            size = format::size(entry.size),
            bytes = format::count(entry.size)
        );
        facts.push(fact(t!("props.size"), size));
    }
    facts.push(fact(
        t!("props.location"),
        rc_engine::shown_path(folder).display().to_string(),
    ));
    for (label, time) in [
        (t!("props.created"), entry.created),
        (t!("props.modified"), entry.modified),
        (t!("props.accessed"), entry.accessed),
    ] {
        if time.is_some() {
            facts.push(fact(label, format::date(time)));
        }
    }
    facts
}

/// The Permissions facts of `entry`: those its listing carried, none for an archive that stores
/// none.
pub fn permissions(entry: &Entry) -> Vec<Fact> {
    let mut facts = Vec::new();
    if let Some(owner) = &entry.owner {
        facts.push(fact(t!("props.owner"), owner.user.as_str()));
        facts.push(fact(t!("inspector.group"), owner.group.as_str()));
    }
    if let Some(mode) = entry.attributes.mode {
        let rights = format::rights(&entry.kind, Some(mode));
        facts.push(fact(t!("inspector.mode"), format!("{rights} ({mode:04o})")));
    }
    if entry.attributes.windows.is_some() {
        facts.push(fact(t!("props.attributes"), format::attributes(entry)));
    }
    facts
}

impl App {
    /// `view.fold_preview_inspector`: `section` (every one without) folded, unfolded or turned
    /// over, and stored.
    pub(super) fn fold_inspector(
        &mut self,
        section: Option<InspectorSection>,
        folded: Option<bool>,
    ) -> Vec<Effect> {
        let shown = self.shown_sections();
        let before = self.viewers.dock.folds;
        self.viewers.dock.folds.set(section, folded, &shown);
        if self.viewers.dock.folds == before {
            return Vec::new();
        }
        self.folds_changed()
    }

    /// The sections the inspector draws now: those with facts for the entry it describes.
    fn shown_sections(&self) -> Vec<InspectorSection> {
        let Some((entry, _)) = self.inspected() else {
            return Vec::new();
        };
        let mut shown = vec![InspectorSection::General];
        if !permissions(entry).is_empty() {
            shown.push(InspectorSection::Permissions);
        }
        shown
    }

    /// A click on `section`'s heading: the command, as a key or the palette runs it.
    pub(super) fn fold_click(&self, section: InspectorSection) -> Vec<Effect> {
        let fold = Command::FoldPreviewInspector {
            section: Some(section),
            folded: None,
        };
        vec![Effect::Dispatch(self.active, vec![fold])]
    }

    /// The entry the inspector describes and its folder: the one the preview shows, which lies in
    /// the files the active panel lists.
    fn inspected(&self) -> Option<(&Entry, VfsPath)> {
        let quick = self.viewers.quick.as_ref().filter(|quick| quick.docked)?;
        let shown = quick.path()?;
        let pane = self.pane(quick.source);
        if pane.state.view != PanelView::Files {
            return None;
        }
        // By the path the preview was given, so a branch view's `sub/a.txt` is found too. This runs
        // at every drawing: the entry under the cursor is nearly always the one, and the others are
        // passed over by the end of the path, without building one for each entry of the folder.
        let is_shown = |entry: &&Entry| {
            shown.path.ends_with(&entry.name) && pane.state.path.join(&entry.name) == *shown
        };
        let entries = pane.entries();
        let entry = entries
            .get(pane.cursor())
            .filter(is_shown)
            .or_else(|| entries.iter().find(is_shown))?;
        Some((entry, shown.parent()?))
    }

    /// The sections under the preview, at most `cap` high, while the setting is on and the
    /// preview shows an entry.
    pub(in crate::app) fn inspector(
        &self,
        tokens: &'static Tokens,
        cap: f32,
    ) -> Option<Element<'_, Message>> {
        if !self.viewers.dock.wanted.inspector {
            return None;
        }
        let (entry, folder) = self.inspected()?;
        let folds = self.viewers.dock.folds;
        let mut sections = column![].spacing(2);
        for section in SECTIONS {
            let (name, facts) = match section {
                InspectorSection::General => (t!("inspector.general"), general(entry, &folder)),
                InspectorSection::Permissions => (t!("inspector.permissions"), permissions(entry)),
            };
            if facts.is_empty() {
                continue;
            }
            let folded = folds.folded(section);
            sections = sections.push(heading(section, name, folded, tokens));
            if !folded {
                sections = sections.push(facts_view(facts, tokens));
            }
        }
        let body = container(scrollable(sections.padding([4, 0])).width(Length::Fill))
            .max_height(cap)
            .clip(true);
        Some(column![divider(tokens), body].into())
    }
}

/// A section's heading, a button of the pointer that folds it.
fn heading<'a>(
    section: InspectorSection,
    name: &'static str,
    folded: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let sign = if folded { "\u{25B8}" } else { "\u{25BE}" };
    let face = row![
        line(sign).width(16).color(tokens.accent_text),
        line(name).font(theme::UI_FONT_STRONG)
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    // focus-ring: pointer only (a section heading, which view.fold_preview_inspector folds from the command palette)
    mouse_area(
        container(face)
            .padding([0, 8])
            .width(Length::Fill)
            .height(theme::ROW_HEIGHT)
            .align_y(Alignment::Center),
    )
    .on_press(wrap(ViewerMessage::Inspector(InspectorMsg::Fold(section))))
    .interaction(Interaction::Pointer)
    .into()
}

/// The facts of a section, a label and its value on a line, a long value shortened in the middle
/// with the whole of it in a tooltip.
fn facts_view<'a>(facts: Vec<Fact>, tokens: &'static Tokens) -> Element<'a, Message> {
    let rows = facts.into_iter().map(|Fact { label, value }| {
        row![
            line(label).color(tokens.text_secondary).width(LABEL_WIDTH),
            fit::path_line(value, tokens.text, tokens)
        ]
        .spacing(8)
        .into()
    });
    column(rows).spacing(2).padding([0, 8]).into()
}

#[cfg(test)]
#[path = "inspector_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "inspector_flat_tests.rs"]
mod flat_tests;
