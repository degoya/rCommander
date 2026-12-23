//! rCommander's memory drive (RC-120-41): a file system that lives in the plugin's memory, and the
//! example of the file-system kind. One store is one drive: rCommander keeps it open while the
//! drive is in use, and what it held is gone with it.
//!
//! The logic is plain Rust - [`tree`] the drive, [`path`] what a path may be, [`time`] the
//! contract's times - over `rc-plugin-kit`'s source and sink; `guest.rs` translates it into the
//! contract.

#[cfg(target_arch = "wasm32")]
mod guest;
pub mod path;
pub mod time;
pub mod tree;

/// The failure codes; `locales/en.json` has their texts.
pub mod codes {
    /// The drive or its table of entries is full.
    pub const FULL: &str = "01a2a06d-9a27-7c53-af7a-efdc6f26f650.full";
    /// A name the drive does not take.
    pub const NAME: &str = "01a2a06d-9a27-7c53-af7a-efdc6f26f650.name";
    /// A folder that is not empty.
    pub const NOT_EMPTY: &str = "01a2a06d-9a27-7c53-af7a-efdc6f26f650.not_empty";
    /// A folder moved into itself.
    pub const INTO_ITSELF: &str = "01a2a06d-9a27-7c53-af7a-efdc6f26f650.into_itself";
    /// A folder where a file is needed, or the other way round.
    pub const WRONG_KIND: &str = "01a2a06d-9a27-7c53-af7a-efdc6f26f650.wrong_kind";
}
