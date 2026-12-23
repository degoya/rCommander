//! What the files say for the `[=prefix.field.unit]` of a multi-rename (RC-130-02): the fields of
//! the enabled content plugins, read before the plan is made - `rc-rename` opens no file.
//!
//! The files are read through [`FieldReader`], so a plugin sees what a column would show and
//! nothing else: plain files on this machine, never a key or credential file. A file nobody may
//! read has no value, the same answer as one without. The quick values come first, the slow ones
//! after them; a caller that does not want to wait sets a limit, gets what was read by then and
//! asks again - what was read is in the cache.
//!
//! How a value is written into a name: numbers ungrouped with a point, at most three places; a
//! date `2025-11-19`, a time `10.00.00` as `[t]` has it, an instant both of them in local time;
//! `yes` and `no`; a choice in the plugin's words. [`FieldValue::of`] then makes it fit for a name.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_rename::{FieldValue, FieldValues, RenameRule};
use rc_vfs::{Entry, VfsPath};

use crate::{
    Engine,
    columns::{ContentCatalogue, ContentValue, FieldReader, PluginField, Slow},
    dispatch::call_token,
};

/// Raised when it goes: a plugin's call left in the middle stops.
#[derive(Default)]
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The values of the fields `rule`'s masks name for `entries` of `dir`, read for at most `within`
/// (`None`: until every file has answered) and until the call is cancelled; the rest is pending.
/// With a field no enabled plugin has no file is read: the plan refuses the mask.
pub(super) async fn values(
    engine: &Engine,
    dir: &VfsPath,
    rule: &RenameRule,
    entries: &[&Entry],
    within: Option<Duration>,
) -> FieldValues {
    let wanted = rc_rename::fields_of(rule);
    if wanted.is_empty() {
        return FieldValues::default();
    }
    let stop = Stop::default();
    let mut reader = FieldReader::new(engine, Arc::clone(&stop.0)).await;
    let (names, fields): (Vec<String>, Vec<PluginField>) = wanted
        .iter()
        .filter_map(|name| Some((name.clone(), reader.catalogue().named(name)?)))
        .unzip();
    let mut values = FieldValues::pending(&names, entries.len());
    if names.len() < wanted.len() {
        return values;
    }
    let cancelled = call_token();
    let reading = Box::pin(read(&mut reader, dir, entries, &fields, &mut values));
    tokio::select! {
        () = limited(within, reading) => {}
        () = cancelled.cancelled() => {}
    }
    values
}

async fn limited(within: Option<Duration>, reading: impl Future<Output = ()>) {
    match within {
        // What is not read by then stays pending.
        Some(within) => {
            let _ = tokio::time::timeout(within, reading).await;
        }
        None => reading.await,
    }
}

/// Every file asked for its quick values, then those with slow ones again.
async fn read(
    reader: &mut FieldReader,
    dir: &VfsPath,
    entries: &[&Entry],
    fields: &[PluginField],
    values: &mut FieldValues,
) {
    let catalogue = Arc::clone(reader.catalogue());
    let mut slow = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let Ok(found) = reader.quick(dir, entry, fields).await else {
            return;
        };
        let mut waits = false;
        for ((number, field), value) in fields.iter().enumerate().zip(found) {
            match value {
                Ok(value) => values.set(at, number, written(&catalogue, field, value)),
                Err(Slow) => waits = true,
            }
        }
        if waits {
            slow.push((at, *entry));
        }
    }
    for (at, entry) in slow {
        let Ok(found) = reader.read(dir, entry, fields).await else {
            return;
        };
        for ((number, field), value) in fields.iter().enumerate().zip(found) {
            values.set(at, number, written(&catalogue, field, value));
        }
    }
}

/// `value` of `field` as a new name has it.
fn written(
    catalogue: &ContentCatalogue,
    field: &PluginField,
    value: Option<ContentValue>,
) -> FieldValue {
    let text = match value {
        None => return FieldValue::Missing,
        Some(ContentValue::Integer(number)) => number.to_string(),
        Some(ContentValue::Float(number)) => fraction(number),
        Some(ContentValue::Date(day)) => day,
        Some(ContentValue::Time(time)) => time.replace(':', "."),
        Some(ContentValue::Datetime(at)) => at.parse::<jiff::Timestamp>().map_or(at, |at| {
            jiff::tz::TimeZone::system()
                .to_datetime(at)
                .strftime("%Y-%m-%d %H.%M.%S")
                .to_string()
        }),
        Some(ContentValue::Boolean(yes)) => String::from(if yes { "yes" } else { "no" }),
        Some(ContentValue::Choice(at)) => {
            let choice = usize::try_from(at)
                .ok()
                .and_then(|at| catalogue.find(field)?.0.choices.get(at));
            match choice {
                Some(choice) => choice.label.clone(),
                None => return FieldValue::Missing,
            }
        }
        Some(ContentValue::Text(text)) => text,
    };
    FieldValue::of(&text)
}

/// `number` with at most three places and no zeros at the end.
fn fraction(number: f64) -> String {
    let text = format!("{number:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    String::from(if text == "-0" { "0" } else { text })
}

#[cfg(test)]
#[path = "multi_rename_fields_tests.rs"]
mod tests;
