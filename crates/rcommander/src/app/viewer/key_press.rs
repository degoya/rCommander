//! A key of the viewer brought to its lister: the open Lister's, the Quick View's while it has the
//! keyboard. Which key does what is `keys.rs`; what the lister makes of it is `lister.rs`.

use rc_engine::Chord;

use super::{
    draw,
    keys::{self, ListerKey},
    quick::QuickShown,
};
use crate::app::{App, Effect};

impl App {
    /// A key for the open Lister `id`; `captured` when the search bar's field took it, where
    /// only Escape counts.
    pub(super) fn lister_key(&mut self, id: u64, chord: &Chord, captured: bool) -> Vec<Effect> {
        let Some(key) = keys::action(chord) else {
            return Vec::new();
        };
        if captured && key != ListerKey::Close {
            return Vec::new();
        }
        let Some(lister) = self.viewers.open.iter_mut().find(|lister| lister.id == id) else {
            return Vec::new();
        };
        match key {
            ListerKey::Close => {
                if lister.escape() {
                    self.viewers.open.retain(|lister| lister.id != id);
                }
                Vec::new()
            }
            ListerKey::NextFile => self.step_file(id, true),
            ListerKey::PreviousFile => self.step_file(id, false),
            _ => self.lister_does(id, key),
        }
    }

    /// A key for the lister `id`, and the bar's field focused when the key opened it.
    pub(super) fn lister_does(&mut self, id: u64, key: ListerKey) -> Vec<Effect> {
        if let Some(effects) = self.text_size_key(id, key) {
            return effects;
        }
        let Some(lister) = self.viewers.lister_mut(id) else {
            return Vec::new();
        };
        let requests = lister.key(key);
        lister.settle_follow();
        let bar_opened =
            lister.find.bar.is_some() && matches!(key, ListerKey::Search | ListerKey::GoTo);
        let mut effects = self.run(id, requests);
        if bar_opened {
            effects.push(Effect::FocusHere(draw::BAR_ID));
        }
        effects
    }

    /// A key while the Quick View panel is the active one, or the preview column has the
    /// keyboard: the viewer's keys scroll and switch it; Escape, N, P and every other key stay
    /// the panels' - Escape in the column gives the keyboard back.
    pub(super) fn quick_key(&mut self, chord: &Chord) -> Option<Vec<Effect>> {
        let quick = self.viewers.quick.as_ref()?;
        let docked = quick.docked;
        let QuickShown::File(lister) = &quick.shown else {
            // A docked Quick View without a file gives the keyboard back to the list.
            self.viewers.dock.keys &= !docked;
            return None;
        };
        if !self.quick_has_keys(quick) || self.prompt.is_some() {
            return None;
        }
        let key = keys::action(chord)?;
        if docked && key == ListerKey::Close {
            let id = lister.id;
            return Some(self.dock_escape(id));
        }
        // With the text size keys off, Ctrl+NumAdd and Ctrl+NumSubtract are the panel's again;
        // Ctrl+A and Ctrl+C are, unless a preview selects.
        let given_back = (key.sizes_text() && !self.viewers.text_zoom.enabled)
            || (matches!(key, ListerKey::SelectAll | ListerKey::Copy)
                && lister.selection().is_none());
        if given_back
            || matches!(
                key,
                ListerKey::Close | ListerKey::NextFile | ListerKey::PreviousFile
            )
        {
            return None;
        }
        let id = lister.id;
        Some(self.lister_does(id, key))
    }
}
