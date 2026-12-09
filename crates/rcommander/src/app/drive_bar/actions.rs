//! What the drive menu and a drive's context menu offer besides the drives themselves: mapping a
//! network drive and disconnecting one (RC-010-16), as Total Commander's *Net* menu does with
//! Windows' own functions. Neither has a key of its own (owner, 2026-10-18); the drive menu
//! (Alt+F1, Alt+F2) lists them under its drives, a right click on a drive button or a drive
//! menu row opens a drive's context menu with them, and the command palette has both.
//!
//! Pure data, tested without a window.

use rc_engine::{Chord, Drive, DriveGroup, DriveKind, PanelId};

use crate::{
    app::popup::{self, Key, Menu},
    i18n::t,
};

/// An action on network drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveAction {
    /// The dialog that maps a share to a drive letter.
    MapNetwork,
    /// The dialog that disconnects a network drive.
    UnmapNetwork,
}

impl DriveAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::MapNetwork => t!("drives.action_map"),
            Self::UnmapNetwork => t!("drives.action_unmap"),
        }
    }
}

impl popup::Entry for DriveAction {
    fn label(&self) -> Option<&str> {
        Some(Self::label(*self))
    }
}

/// Whether `drive` is a mapped network drive (a letter of the Drives group).
pub fn is_network(drive: &Drive) -> bool {
    drive.group == DriveGroup::Drives && drive.kind == DriveKind::Network
}

/// The actions under the drive menu's drives: mapping, and disconnecting while a network drive
/// is listed; none where the platform maps no network drives (`supported`).
pub fn menu_actions(drives: &[Drive], supported: bool) -> Vec<DriveAction> {
    if !supported {
        return Vec::new();
    }
    let mut actions = vec![DriveAction::MapNetwork];
    if drives.iter().any(is_network) {
        actions.push(DriveAction::UnmapNetwork);
    }
    actions
}

/// The actions of `drive`'s context menu: a drive letter offers mapping, a network drive
/// disconnecting too; a WSL distribution or a server offers none.
pub fn context_actions(drive: &Drive, supported: bool) -> Vec<DriveAction> {
    if !supported || drive.group != DriveGroup::Drives {
        return Vec::new();
    }
    let mut actions = vec![DriveAction::MapNetwork];
    if is_network(drive) {
        actions.push(DriveAction::UnmapNetwork);
    }
    actions
}

/// An open context menu of a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveContext {
    /// The panel whose bar or menu it was opened from.
    pub panel: PanelId,
    /// The drive's id.
    pub drive: String,
    /// The actions and the one the keyboard is on.
    pub actions: Menu<DriveAction>,
}

/// What a key does to the open context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextKey {
    Stay,
    Close,
    Run(DriveAction),
}

impl DriveContext {
    /// Every drawn menu's keys (`app/popup.rs`): the arrows wrap, Home and End, Enter or Space
    /// run the entry, a letter runs the one entry starting with it (`menu_letter`), Escape and the
    /// menu keys close; every other key is swallowed, as by a Win32 menu.
    pub fn key(&mut self, chord: &Chord) -> ContextKey {
        let key = self
            .actions
            .letter(chord)
            .unwrap_or_else(|| self.actions.key(chord));
        match key {
            Key::Stay | Key::Pass => ContextKey::Stay,
            Key::Close => ContextKey::Close,
            Key::Take(at) => self
                .actions
                .entries
                .get(at)
                .map_or(ContextKey::Close, |action| ContextKey::Run(*action)),
        }
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
