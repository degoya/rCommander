//! A name from outside, judged before it becomes an entry: the listing of a server or of a
//! plugin's tree is hostile input (RC-060-05, RC-070-03, RC-120-41).

/// Whether a listed name is one entry of the listed directory: not empty, not `.` or `..`,
/// without a path separator (either kind: a Windows client splits at `\`) or a control character,
/// and not starting with a drive (`C:x`). A server that lists `../../x`, `a/b` or `C:x` is not
/// believed: such a name would lead a copy, a download or a delete out of the directory - on
/// Windows a folder joined with `C:x` is left for drive C.
#[must_use]
pub fn safe_listed_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
        && crate::drive_letter(name).is_none()
}

#[cfg(test)]
#[path = "listed_name_tests.rs"]
mod tests;
