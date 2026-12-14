//! Which sections of the favorites column in sections are folded and the order they stand in
//! (`panels.favorites_sections`). A section's heading folds it with a click and, held, moves it
//! (`reorder.rs`); both are kept in the settings database under [`KEY`], as the drive bar's
//! layout is, so they come back with the next start. The commands `view.favorites_fold` and
//! `view.favorites_move` make the same [`Change`]s. Pure data, tested without a window.

use std::collections::BTreeSet;

use rc_db::{Db, DbError};
use rc_engine::FavoritesSection;
use serde::{Deserialize, Serialize};

/// The key the folds and the order are stored under.
pub const KEY: &str = "drive_bar.favorites_sections";

/// A section of the column that its heading folds away or moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionId {
    Favorites,
    Devices,
    Connections,
    Shares,
}

impl SectionId {
    /// The sections in their standard order, top to bottom.
    pub const ALL: [Self; 4] = [
        Self::Favorites,
        Self::Devices,
        Self::Connections,
        Self::Shares,
    ];

    /// The name the stored text knows the section by.
    fn key(self) -> &'static str {
        match self {
            Self::Favorites => "favorites",
            Self::Devices => "devices",
            Self::Connections => "connections",
            Self::Shares => "shares",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| id.key() == key)
    }
}

impl From<FavoritesSection> for SectionId {
    fn from(section: FavoritesSection) -> Self {
        match section {
            FavoritesSection::Favorites => Self::Favorites,
            FavoritesSection::Devices => Self::Devices,
            FavoritesSection::Connections => Self::Connections,
            FavoritesSection::Shares => Self::Shares,
        }
    }
}

/// One change of the arrangement: what a click, a drop or a command makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Fold (`Some(true)`), open (`Some(false)`) or turn over (`None`) a section.
    Fold(SectionId, Option<bool>),
    /// A heading dropped on another: the dragged section takes its place.
    Drop(SectionId, SectionId),
    /// A section put just before another.
    Before(SectionId, SectionId),
    /// A section put just after another.
    After(SectionId, SectionId),
    /// A section put last.
    End(SectionId),
}

/// What is stored: the names of the folded sections, and of all sections in their order; the
/// order is empty while it is the standard one; a field a value lacks is empty.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    folded: Vec<String>,
    order: Vec<String>,
}

/// The folded sections and the order of the column in sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrangement {
    folded: BTreeSet<SectionId>,
    order: Vec<SectionId>,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self {
            folded: BTreeSet::new(),
            order: SectionId::ALL.to_vec(),
        }
    }
}

impl Arrangement {
    /// What `stored` says; the sections it does not name keep their standard places, and a name
    /// that is no section is dropped.
    fn parse(stored: &Stored) -> Self {
        let mut order: Vec<SectionId> = Vec::new();
        for id in stored
            .order
            .iter()
            .filter_map(|key| SectionId::from_key(key))
        {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        for id in SectionId::ALL {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        Self {
            folded: stored
                .folded
                .iter()
                .filter_map(|key| SectionId::from_key(key))
                .collect(),
            order,
        }
    }

    fn stored(&self) -> Stored {
        let names = |ids: &[SectionId]| ids.iter().map(|id| id.key().to_owned()).collect();
        Stored {
            folded: names(&self.folded.iter().copied().collect::<Vec<_>>()),
            order: if self.order == SectionId::ALL {
                Vec::new()
            } else {
                names(&self.order)
            },
        }
    }

    /// The sections, top to bottom.
    pub fn order(&self) -> &[SectionId] {
        &self.order
    }

    /// Whether the rows under `id`'s heading show.
    pub fn is_open(&self, id: SectionId) -> bool {
        !self.folded.contains(&id)
    }

    /// `change` as the screen shows it, a drop told by the section it lands next to (before it
    /// going up, after it going down), so that making it again on another order gives the same
    /// relation.
    pub fn located(&self, change: Change) -> Change {
        let Change::Drop(id, target) = change else {
            return change;
        };
        let (Some(from), Some(to)) = (self.position(id), self.position(target)) else {
            return change;
        };
        if from == to {
            return change;
        }
        if from > to {
            return Change::Before(id, target);
        }
        Change::After(id, target)
    }

    /// Makes `change`; false when it changed nothing.
    pub fn apply(&mut self, change: Change) -> bool {
        match change {
            Change::Fold(id, folded) => {
                let folded = folded.unwrap_or_else(|| self.is_open(id));
                if self.is_open(id) != folded {
                    return false;
                }
                if folded {
                    self.folded.insert(id);
                } else {
                    self.folded.remove(&id);
                }
                true
            }
            Change::Drop(id, target) => self.drop_on(id, target),
            Change::Before(id, target) => self.beside(id, target, 0),
            Change::After(id, target) => self.beside(id, target, 1),
            Change::End(id) => self.move_last(id),
        }
    }

    fn position(&self, id: SectionId) -> Option<usize> {
        self.order.iter().position(|other| *other == id)
    }

    /// `id` takes the place `target` stands in.
    fn drop_on(&mut self, id: SectionId, target: SectionId) -> bool {
        let (Some(from), Some(to)) = (self.position(id), self.position(target)) else {
            return false;
        };
        if from == to {
            return false;
        }
        self.order.remove(from);
        self.order.insert(to, id);
        true
    }

    /// `id` stands just before `target` (`gap` 0) or just after it (`gap` 1).
    fn beside(&mut self, id: SectionId, target: SectionId, gap: usize) -> bool {
        let was = self.order.clone();
        self.order.retain(|other| *other != id);
        let Some(to) = self.position(target) else {
            self.order = was;
            return false;
        };
        self.order.insert(to + gap, id);
        self.order != was
    }

    /// `id` stands last.
    fn move_last(&mut self, id: SectionId) -> bool {
        let Some(from) = self.position(id) else {
            return false;
        };
        if from + 1 == self.order.len() {
            return false;
        }
        self.order.remove(from);
        self.order.push(id);
        true
    }
}

/// The stored folds and order; the standard ones where nothing usable is stored (a value that
/// does not decode is overwritten by the next change), and `None` where the database could not
/// be read: that is not an empty arrangement.
pub async fn load(db: &Db) -> Option<Arrangement> {
    match db.get::<Stored>(KEY).await {
        Ok(stored) => Some(
            stored
                .as_ref()
                .map_or_else(Arrangement::default, Arrangement::parse),
        ),
        Err(error @ DbError::Json { .. }) => {
            tracing::warn!(%error, "the stored favorites sections are unusable and will be replaced");
            Some(Arrangement::default())
        }
        Err(error) => {
            tracing::warn!(%error, "the stored favorites sections could not be read");
            None
        }
    }
}

/// Stores `arrangement`.
///
/// # Errors
///
/// The database write fails.
pub async fn save(db: &Db, arrangement: &Arrangement) -> rc_db::Result<()> {
    db.set(KEY, &arrangement.stored()).await
}

#[cfg(test)]
#[path = "arrangement_tests.rs"]
mod tests;
