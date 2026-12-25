//! What the find-files dialog reads each time it opens: the settings it starts from and whether
//! Everything runs (RC-100-93).

use rc_db::Db;
use rc_engine::{
    search::everything,
    settings::{SEARCH_ARCHIVES_DEFAULT_KEY, SEARCH_EVERYTHING_KEY, stored_bool},
};

/// Everything as the dialog found it when it opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Everything {
    /// Not offered: not Windows, or `search.everything` is off.
    #[default]
    Hidden,
    /// Offered, but not running (or older than 1.4): the box is off.
    Missing,
    Ready,
}

/// What the dialog reads when it opens: the settings and whether Everything runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    /// `search.archives_default`: the box's state at the first opening.
    pub archives: bool,
    pub everything: Everything,
}

/// The settings the dialog starts from and whether Everything runs, read off the window's
/// thread.
pub(super) async fn set_up(db: Option<Db>) -> Setup {
    let (archives, offered) = match &db {
        Some(db) => (
            stored_bool(db, SEARCH_ARCHIVES_DEFAULT_KEY).await,
            stored_bool(db, SEARCH_EVERYTHING_KEY).await,
        ),
        None => (false, true),
    };
    let everything = if !cfg!(windows) || !offered {
        Everything::Hidden
    } else {
        match everything::detect().await {
            Some(version) if everything::answers(version) => Everything::Ready,
            _ => Everything::Missing,
        }
    };
    Setup {
        archives,
        everything,
    }
}
