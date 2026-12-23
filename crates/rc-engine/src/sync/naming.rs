//! Which entries of the two sides are one name.

use std::collections::HashMap;

use rc_vfs::Entry;

use crate::compare::Side;

/// How names of the two sides are matched.
pub(super) struct Naming {
    pub(super) ignore_case: bool,
    pub(super) right_spelling: bool,
}

impl Naming {
    /// As the sides' file systems compare names.
    pub(super) fn of(left: Side<'_>, right: Side<'_>) -> Self {
        let left_cs = left.vfs.capabilities().case_sensitive;
        let right_cs = right.vfs.capabilities().case_sensitive;
        Self {
            ignore_case: !left_cs || !right_cs,
            // A name that differs only in case is spelled as the case-sensitive side spells it;
            // the other side finds it either way.
            right_spelling: right_cs && !left_cs,
        }
    }

    /// The entries of both sides by name: the name as the row spells it, then each side's
    /// entry. An exact match goes first, then (on a case-insensitive side) one ignoring case.
    pub(super) fn pair(
        &self,
        left: Vec<Entry>,
        right: Vec<Entry>,
    ) -> Vec<(String, Option<Entry>, Option<Entry>)> {
        let mut exact: HashMap<String, usize> = HashMap::new();
        let mut folded: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, entry) in right.iter().enumerate() {
            exact.insert(entry.name.clone(), index);
            if self.ignore_case {
                folded
                    .entry(entry.name.to_lowercase())
                    .or_default()
                    .push(index);
            }
        }
        let mut right: Vec<Option<Entry>> = right.into_iter().map(Some).collect();
        let mut pairs = Vec::new();
        let mut unmatched = Vec::new();
        for entry in left {
            match exact
                .get(&entry.name)
                .and_then(|&index| right[index].take())
            {
                Some(other) => pairs.push((entry.name.clone(), Some(entry), Some(other))),
                None => unmatched.push(entry),
            }
        }
        for entry in unmatched {
            let other = folded
                .get(&entry.name.to_lowercase())
                .and_then(|indices| indices.iter().find_map(|&index| right[index].take()));
            let name = match &other {
                Some(other) if self.right_spelling => other.name.clone(),
                _ => entry.name.clone(),
            };
            pairs.push((name, Some(entry), other));
        }
        pairs.extend(
            right
                .into_iter()
                .flatten()
                .map(|entry| (entry.name.clone(), None, Some(entry))),
        );
        pairs
    }
}
