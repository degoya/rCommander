//! A saved search and the dialog's fields (RC-130-75): what of the form is saved, and the form a
//! saved search fills.
//!
//! The form shows texts, the search holds numbers, and a search an agent saved may hold what the
//! dialog has no field for (Unix permission bits, a moment within a day). [`restored`] therefore
//! reads the form it filled back: only a form that means exactly the saved search is handed out,
//! so nobody starts one that lost a condition on the way.

use rc_engine::{
    SearchQuery,
    search::{FieldQuery, SavedSearch, TextEncoding, day_beginning_at, day_ending_at},
};

use super::{
    form::{DAY_SECS, EVERYTHING_PREFIX, Field, Form, Tri},
    plugin::{self, PluginOffer},
};

impl Form {
    /// The search of the fields under `name`; the start folders only when `with_folders`.
    ///
    /// # Errors
    ///
    /// The field that does not read, as [`Form::query`] names it.
    pub(super) fn to_saved(&self, name: &str, with_folders: bool) -> Result<SavedSearch, Field> {
        let mut query = self.query()?;
        // The days themselves, not the seconds they are in today's time zone.
        let day = |typed: &str, seconds: Option<u64>| seconds.map(|_| typed.trim().to_owned());
        let modified_from = day(&self.after, query.filters.modified_after.take());
        let modified_to = day(&self.before, query.filters.modified_before.take());
        Ok(SavedSearch {
            name: name.trim().to_owned(),
            paths: if with_folders {
                self.start_folders()
            } else {
                Vec::new()
            },
            everything: self.wants_everything(),
            query,
            modified_from,
            modified_to,
        })
    }

    /// The form that means `search`, starting in `folder` when it names no start folders; `None`
    /// when the dialog cannot show all of it. `offers` are the plugins' fields where they are
    /// read.
    pub(super) fn restored(
        search: &SavedSearch,
        folder: String,
        offers: Option<&[PluginOffer]>,
    ) -> Option<Self> {
        let mut wanted = search.resolved().ok()?;
        if let (Some(field), Some(offers)) = (wanted.field.as_mut(), offers)
            && let Some(offer) = plugin::offer_of(offers, &field.field)
        {
            field.field.clone_from(&offer.name);
        }
        let form = filled(search, &wanted, folder, offers)?;
        settle_encodings(&mut wanted);
        let same_folders = search.paths.is_empty() || form.start_folders() == search.paths;
        let same = form.query().as_ref() == Ok(&wanted)
            && form.wants_everything() == search.everything
            && same_folders;
        same.then_some(form)
    }
}

/// The encodings in the order of the boxes; "automatic" alone is none ticked.
fn settle_encodings(query: &mut SearchQuery) {
    if let Some(content) = query.content.as_mut() {
        let encodings = &mut content.encodings;
        if encodings.as_slice() == [TextEncoding::Auto] {
            encodings.clear();
        }
        encodings.sort_by_key(|encoding| match encoding {
            TextEncoding::Auto => 0,
            TextEncoding::Utf8 => 1,
            TextEncoding::Utf16Le => 2,
            TextEncoding::Utf16Be => 3,
            TextEncoding::Windows1252 => 4,
        });
        encodings.dedup();
    }
}

/// Every field from `query`, which is `search` with its days as seconds; `None` for a value no
/// field can show.
fn filled(
    search: &SavedSearch,
    query: &SearchQuery,
    folder: String,
    offers: Option<&[PluginOffer]>,
) -> Option<Form> {
    let filters = &query.filters;
    let mut form = Form::starting_in(folder);
    form.name.clone_from(&query.name);
    // The prefix is the box's; masks that begin with it need one of their own in front.
    if query
        .name
        .to_ascii_lowercase()
        .starts_with(EVERYTHING_PREFIX)
    {
        form.name.insert_str(0, EVERYTHING_PREFIX);
    }
    form.name_regex = query.name_regex;
    form.name_case = query.case_sensitive;
    if !search.paths.is_empty() {
        form.start = search.paths.join(";");
    }
    form.depth = query
        .max_depth
        .map(|depth| depth.to_string())
        .unwrap_or_default();
    if let Some(content) = &query.content {
        let ticked = |encoding| content.encodings.contains(&encoding);
        form.text.clone_from(&content.text);
        form.text_case = content.case_sensitive;
        form.text_words = content.whole_words;
        form.text_regex = content.regex;
        form.not_containing = content.not_containing;
        form.skip_binary = content.skip_binary;
        form.utf8 = ticked(TextEncoding::Utf8);
        form.utf16_le = ticked(TextEncoding::Utf16Le);
        form.utf16_be = ticked(TextEncoding::Utf16Be);
        form.windows1252 = ticked(TextEncoding::Windows1252);
    }
    form.min_size = filters.min_size.map(size_text).unwrap_or_default();
    form.max_size = filters.max_size.map(size_text).unwrap_or_default();
    form.days = match filters.max_age_secs {
        Some(secs) if secs % DAY_SECS != 0 => return None,
        Some(secs) => (secs / DAY_SECS).to_string(),
        None => String::new(),
    };
    form.after = day_text(
        search.modified_from.as_ref(),
        filters.modified_after,
        day_beginning_at,
    )?;
    form.before = day_text(
        search.modified_to.as_ref(),
        filters.modified_before,
        day_ending_at,
    )?;
    form.kind = filters.kind;
    form.hidden = Tri::of(filters.hidden);
    form.readonly = Tri::of(filters.readonly);
    form.system = Tri::of(filters.system);
    form.archive = Tri::of(filters.archive);
    form.follow_links = query.follow_symlinks;
    form.skip_hidden = query.skip_hidden;
    form.archives = query.archives;
    form.everything = search.everything;
    if let Some(duplicates) = query.duplicates {
        form.duplicates = true;
        form.same_name = duplicates.name;
        form.same_size = duplicates.size;
        form.same_contents = duplicates.content;
    }
    if let Some(FieldQuery {
        field,
        compare,
        value,
    }) = &query.field
    {
        form.plugin = Some(PluginOffer::unread(field, *compare));
        form.plugin_compare = *compare;
        form.plugin_value.clone_from(value);
        if let Some(offers) = offers {
            form.read_plugin(offers);
        }
    }
    Some(form)
}

/// A day as the field takes it: the one saved, or the one `seconds` begin or end.
fn day_text(
    saved: Option<&String>,
    seconds: Option<u64>,
    day: fn(u64) -> Option<String>,
) -> Option<String> {
    match (saved, seconds) {
        (Some(saved), _) => Some(saved.clone()),
        (None, Some(seconds)) => day(seconds),
        (None, None) => Some(String::new()),
    }
}

/// `bytes` as the size fields read them, in the largest unit that keeps them whole: `10M`.
fn size_text(bytes: u64) -> String {
    for (shift, unit) in [(30, "G"), (20, "M"), (10, "k")] {
        if bytes > 0 && bytes.trailing_zeros() >= shift {
            return format!("{}{unit}", bytes >> shift);
        }
    }
    bytes.to_string()
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
