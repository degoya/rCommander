//! The columns content plugins fill (RC-120-42), as the window has them: the fields the enabled
//! plugins offer, read off its thread when a column set shows one or the settings are open, and
//! the rows on screen handed to the engine whenever they change ([`App::request_content`]). The
//! engine reads the files in the background and announces the values as `PanelChange::Content`.

use std::{ops::Range, sync::Arc};

use iced::Task;
use rc_engine::{
    Entry, Field, ListMode, PanelId, PanelView, PluginField, VfsPath,
    columns::{ContentCatalogue, ContentFieldInfo, ContentLabel, ContentScreen},
};

use super::{ResizeMsg, wrap};
use crate::{
    app::{App, Message, panel::Pane},
    i18n::t,
    locale::{self, Lang},
};

/// The plugins' fields and what was asked of the engine last.
#[derive(Debug, Default)]
pub(in crate::app) struct Content {
    /// `None` until read.
    catalogue: Option<Arc<ContentCatalogue>>,
    /// The rows of each panel handed over last, by [`PanelId::index`].
    asked: [Option<Asked>; 2],
}

/// The rows of a panel handed to the engine.
#[derive(Debug, Clone)]
struct Asked {
    folder: VfsPath,
    entries: Arc<[Entry]>,
    rows: Range<usize>,
    fields: Vec<PluginField>,
}

impl Asked {
    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.entries, &other.entries)
            && self.rows == other.rows
            && self.fields == other.fields
            && self.folder == other.folder
    }
}

impl Content {
    /// The fields the enabled plugins offer, once read.
    pub(in crate::app) fn catalogue(&self) -> Option<&ContentCatalogue> {
        self.catalogue.as_deref()
    }

    /// The fields read again: what a panel shows is asked for again too.
    pub(super) fn read(&mut self, catalogue: Arc<ContentCatalogue>) {
        self.catalogue = Some(catalogue);
        self.asked = [None, None];
    }
}

/// A plugin's field in its plugin's words, with its unit: `Width (cm)`.
pub(in crate::app) fn field_label(info: &ContentFieldInfo, unit: Option<&ContentLabel>) -> String {
    match unit {
        Some(unit) => t!("column.with_unit", field = info.label, unit = unit.label),
        None => info.label.clone(),
    }
}

/// Every field the enabled plugins offer with its name in the window, `Image facts: Width (cm)`,
/// one entry per unit.
pub(in crate::app) fn offered_fields(catalogue: &ContentCatalogue) -> Vec<(PluginField, String)> {
    let mut offered = Vec::new();
    for plugin in &catalogue.plugins {
        for info in &plugin.fields {
            let units: Vec<_> = if info.units.is_empty() {
                vec![None]
            } else {
                info.units.iter().map(Some).collect()
            };
            for unit in units {
                let unit_key = unit.map(|unit| unit.key.as_str());
                let Ok(field) = PluginField::new(&plugin.id, &info.key, unit_key) else {
                    continue;
                };
                let name = t!(
                    "settings.columns.plugin_field",
                    plugin = plugin.name,
                    field = field_label(info, unit)
                );
                offered.push((field, name));
            }
        }
    }
    offered
}

/// The window's language as the engine and the plugins' texts name it.
pub(in crate::app) fn fields_language() -> &'static str {
    match locale::current() {
        Lang::En => "en",
        Lang::De => "de",
        Lang::Fr => "fr",
        Lang::Es => "es",
    }
}

impl App {
    /// The plugins' fields read off the window's thread, when something shows them: a column set
    /// or the settings' Columns tab. No plugin runs for a window without either.
    pub(in crate::app) fn content_task(&self) -> Task<Message> {
        let shown = self.resize.sets().iter().any(|set| {
            set.spec
                .columns
                .iter()
                .any(|column| matches!(column.field, Field::Plugin(_)))
        });
        if !shown && self.settings.is_none() {
            return Task::none();
        }
        self.read_content_fields(|catalogue| wrap(ResizeMsg::Content(catalogue)))
    }

    /// The plugins' fields in the window's language, read off its thread and handed on as `told`.
    pub(in crate::app) fn read_content_fields(
        &self,
        told: impl Fn(Arc<ContentCatalogue>) -> Message + Send + 'static,
    ) -> Task<Message> {
        let engine = self.engine.clone();
        engine.name_fields_in(fields_language());
        Task::perform(async move { engine.content_plugins().await }, told)
    }

    /// Hands the engine the rows each panel shows, when they or its plugin columns changed since
    /// the last message; it takes them and returns. Asked after every message, as the thumbnails.
    pub(in crate::app) fn request_content(&mut self) {
        // Without the fields nothing can be asked.
        if self.resize.content.catalogue.is_none() {
            return;
        }
        for side in PanelId::BOTH {
            let pane = self.pane(side);
            let fields = plugin_fields(pane, &self.resize);
            let asked = (!fields.is_empty()).then(|| Asked {
                folder: pane.state.path.clone(),
                entries: Arc::clone(&pane.state.entries),
                rows: pane.visible_range(),
                fields,
            });
            let before = &self.resize.content.asked[side.index()];
            let same = match (before, &asked) {
                (Some(before), Some(now)) => before.same(now),
                (before, now) => before.is_none() && now.is_none(),
            };
            if same {
                continue;
            }
            let screen = asked.as_ref().map(|asked| ContentScreen {
                folder: asked.folder.clone(),
                files: asked
                    .rows
                    .clone()
                    .filter_map(|row| pane.entry_index(row))
                    .filter_map(|index| asked.entries.get(index).cloned())
                    .collect(),
                fields: asked.fields.clone(),
            });
            self.engine.content_screen(side, screen);
            self.resize.content.asked[side.index()] = asked;
        }
    }
}

/// The plugin fields `pane` shows, each once; none beside a terminal.
fn plugin_fields(pane: &Pane, resize: &super::Resize) -> Vec<PluginField> {
    let ListMode::Custom { set } = pane.state.mode else {
        return Vec::new();
    };
    if pane.state.view == PanelView::Terminal {
        return Vec::new();
    }
    let mut fields = Vec::new();
    for column in resize.set(set).iter().flat_map(|set| &set.spec.columns) {
        if let Field::Plugin(field) = column.field
            && !fields.contains(&field)
        {
            fields.push(field);
        }
    }
    fields
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
