//! `list_dir`'s `fields` (RC-130-04): what content plugins read from the files of the page it
//! answers. The engine reads them (`Engine::listed_fields`: nothing slow is waited for, a file the
//! read guard refuses has no value); here they are named and written.

use std::sync::Arc;

use rc_engine::{
    Engine, EngineError, Entry, EntryKind, PluginField, VfsPath,
    columns::{ContentCatalogue, ContentValue, ListedValue, MAX_LISTED_FIELDS},
};
use rmcp::model::CallToolResult;
use serde::Serialize;
use serde_json::{Map, Value};

use super::{call_cancel, plugin_field};
use crate::answer::error_result;

/// The most characters of a text value: a page has up to a thousand files with eight of them.
const TEXT_MAX: usize = 256;

/// A file's fields by the name they were asked for.
pub(crate) type FieldsView = Map<String, Value>;

/// One field as it is answered.
#[derive(Serialize)]
struct FieldView {
    /// `null` for none, and while it is pending.
    value: Value,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
}

/// The fields a call asks for.
pub(crate) struct ListedFields {
    catalogue: Arc<ContentCatalogue>,
    names: Vec<String>,
    fields: Vec<PluginField>,
}

impl ListedFields {
    /// The fields `names`, each once; `None` when the call names none.
    pub(crate) async fn named(
        engine: &Engine,
        names: &[String],
    ) -> Result<Option<Self>, CallToolResult> {
        if names.is_empty() {
            return Ok(None);
        }
        Self::of(engine.content_plugins().await, names).map(Some)
    }

    fn of(catalogue: Arc<ContentCatalogue>, names: &[String]) -> Result<Self, CallToolResult> {
        if names.len() > MAX_LISTED_FIELDS {
            return Err(error_result(
                "invalid_params",
                &format!("fields takes at most {MAX_LISTED_FIELDS} names"),
            ));
        }
        let mut asked = Self {
            catalogue,
            names: Vec::new(),
            fields: Vec::new(),
        };
        for name in names {
            let field = plugin_field::find(&asked.catalogue, name)?;
            if !asked.names.contains(name) {
                asked.names.push(name.clone());
                asked.fields.push(field);
            }
        }
        Ok(asked)
    }

    /// The fields of each of `entries` of `folder`, in their order; `None` for what is no file.
    pub(crate) async fn read(
        &self,
        engine: &Engine,
        folder: &VfsPath,
        entries: &[Entry],
    ) -> Result<Vec<Option<FieldsView>>, EngineError> {
        let read = engine
            .listed_fields(folder, entries, &self.fields, &call_cancel())
            .await?;
        Ok(entries
            .iter()
            .zip(read)
            .map(|(entry, values)| (entry.kind == EntryKind::File).then(|| self.view(values)))
            .collect())
    }

    fn view(&self, values: Vec<ListedValue>) -> FieldsView {
        let fields = self.names.iter().zip(&self.fields);
        fields
            .zip(values)
            .map(|((name, field), value)| {
                let (value, pending) = match value {
                    ListedValue::Known(Some(value)) => (self.written(field, value), false),
                    ListedValue::Known(None) => (Value::Null, false),
                    ListedValue::Pending => (Value::Null, true),
                };
                let view = serde_json::to_value(FieldView { value, pending });
                (name.clone(), view.unwrap_or_default())
            })
            .collect()
    }

    /// `value` of `field` as JSON; a choice by its key.
    fn written(&self, field: &PluginField, value: ContentValue) -> Value {
        match value {
            ContentValue::Integer(number) => Value::from(number),
            ContentValue::Float(number) => Value::from(number),
            ContentValue::Boolean(yes) => Value::Bool(yes),
            ContentValue::Date(text) | ContentValue::Time(text) | ContentValue::Datetime(text) => {
                Value::String(text)
            }
            ContentValue::Choice(at) => usize::try_from(at)
                .ok()
                .zip(self.catalogue.find(field))
                .and_then(|(at, (info, _))| info.choices.get(at))
                .map_or(Value::Null, |choice| Value::from(choice.key.as_str())),
            ContentValue::Text(text) => Value::String(shortened(text)),
        }
    }
}

/// `text` cut to [`TEXT_MAX`] characters, an ellipsis in the place of the rest.
fn shortened(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(TEXT_MAX) {
        text.truncate(end);
        text.push('\u{2026}');
    }
    text
}

#[cfg(test)]
#[path = "listed_fields_tests.rs"]
mod tests;
