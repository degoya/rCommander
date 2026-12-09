//! Small text rules several modules share (RC-120-33): a stored record's name, a field of an
//! imported file, a name as two lists compare it, the own name of a flat view's entry and the
//! UTF-16 buffer a Win32 call takes.

/// Why [`clean_name`] refused a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameRefusal {
    /// A control character in it.
    Control,
    /// Nothing but blanks.
    Empty,
    /// More characters than allowed.
    TooLong,
}

impl NameRefusal {
    /// The reason in words; `empty` is what an empty name is told ("a workspace needs a name").
    pub(crate) fn reason(self, empty: &str) -> String {
        match self {
            Self::Control => "a name has no control characters".to_owned(),
            Self::Empty => empty.to_owned(),
            Self::TooLong => "the name is too long".to_owned(),
        }
    }
}

/// `name` as a stored record keeps it: trimmed, 1 to `max` characters, no control characters.
pub(crate) fn clean_name(name: &str, max: usize) -> Result<String, NameRefusal> {
    if name.chars().any(char::is_control) {
        return Err(NameRefusal::Control);
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(NameRefusal::Empty);
    }
    if name.chars().count() > max {
        return Err(NameRefusal::TooLong);
    }
    Ok(name.to_owned())
}

/// `raw` without the quotes around it.
pub(crate) fn unquote(raw: &str) -> &str {
    let raw = raw.trim();
    raw.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .map_or(raw, str::trim)
}

/// Whether `text` fits a field: no control character, at most `max` characters.
pub(crate) fn fits(text: &str, max: usize) -> bool {
    !text.chars().any(char::is_control) && text.chars().count() <= max
}

/// Whether two names are the same one, without regard to case.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The last part of a name that may carry folders (a flat view's `sub\file.txt`).
pub(crate) fn own_name(name: &str) -> &str {
    name.rsplit(['\\', '/']).next().unwrap_or(name)
}

/// `text` as a NUL-terminated UTF-16 buffer, as a Win32 call takes a string.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only the Windows modules call it")
)]
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
