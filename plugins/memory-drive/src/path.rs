//! Paths in the drive: absolute, `/`-separated, `/` the root. rCommander checks every name before
//! it sends one; a drive checks what it creates all the same, since what it lists comes back.

/// The longest name, in bytes.
pub const MAX_NAME_BYTES: usize = 255;

/// The folder `path` lies in and its last name; `None` for the root and for what is no path.
#[must_use]
pub fn split(path: &str) -> Option<(&str, &str)> {
    let (parent, name) = path.rsplit_once('/')?;
    if name.is_empty() {
        return None;
    }
    Some((if parent.is_empty() { "/" } else { parent }, name))
}

/// What every path below the folder `path` starts with.
#[must_use]
pub fn prefix(path: &str) -> String {
    if path == "/" {
        "/".to_owned()
    } else {
        format!("{path}/")
    }
}

/// Whether the drive creates an entry of this name.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME_BYTES).contains(&name.len())
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| matches!(c, '/' | '\\') || c.is_control())
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
