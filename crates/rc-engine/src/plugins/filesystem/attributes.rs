//! The four attribute bits of the contract: read out of an entry, and changed one by one where the
//! plugin sets them all at once.

use std::path::Path;

use rc_vfs::{Attributes, Result, Vfs};

use super::{
    errors::{told_error, wire_path},
    pool::Urgency,
    vfs::TreeVfs,
};

/// The attribute bits of the contract.
pub(super) const READ_ONLY: u32 = 0x1;
pub(super) const HIDDEN: u32 = 0x2;
pub(super) const SYSTEM: u32 = 0x4;
pub(super) const ARCHIVE: u32 = 0x20;

/// The bits of `entry` that are set.
pub(super) fn bits_of(attributes: &Attributes) -> u32 {
    let flags = attributes.windows.unwrap_or_default();
    [
        (attributes.readonly, READ_ONLY),
        (flags.hidden, HIDDEN),
        (flags.system, SYSTEM),
        (flags.archive, ARCHIVE),
    ]
    .into_iter()
    .filter(|(set, _)| *set)
    .fold(0, |bits, (_, bit)| bits | bit)
}

/// A change of the contract's attribute bits; `None` keeps a bit.
#[derive(Default)]
pub(super) struct Bits {
    pub(super) readonly: Option<bool>,
    pub(super) hidden: Option<bool>,
    pub(super) system: Option<bool>,
    pub(super) archive: Option<bool>,
}

impl Bits {
    fn over(&self, now: u32) -> u32 {
        [
            (self.readonly, READ_ONLY),
            (self.hidden, HIDDEN),
            (self.system, SYSTEM),
            (self.archive, ARCHIVE),
        ]
        .into_iter()
        .fold(now, |bits, (change, bit)| match change {
            Some(true) => bits | bit,
            Some(false) => bits & !bit,
            None => bits,
        })
    }

    pub(super) fn any(&self) -> bool {
        [self.readonly, self.hidden, self.system, self.archive]
            .iter()
            .any(Option::is_some)
    }
}

impl TreeVfs {
    /// `path` gets its bits as they are, `change` made to them.
    pub(super) async fn write_attributes(&self, path: &Path, change: Bits) -> Result<()> {
        self.needs(
            self.tree.features.set_attributes,
            path,
            "setting attributes",
        )?;
        let now = Vfs::stat(self, path).await?;
        let bits = change.over(bits_of(&now.attributes));
        let wire = wire_path(path)?;
        self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.set_attributes(asker, &wire, bits).await })
        })
        .await
        .map_err(|failure| told_error(&failure, path))
    }
}
