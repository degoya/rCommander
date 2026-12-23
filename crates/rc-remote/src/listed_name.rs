//! A name a server listed, judged before it becomes an entry: a server's listing is hostile
//! input (RC-060-05, RC-070-03). The check itself is `rc-vfs`', which a plugin's tree shares
//! (RC-120-41).

/// How many names one directory may list, over SFTP and FTP alike: a server that lists more is
/// broken or hostile, and its listing is refused before it fills the memory.
pub(crate) const MAX_ENTRIES: usize = 500_000;

pub(crate) use rc_vfs::safe_listed_name as safe_name;
