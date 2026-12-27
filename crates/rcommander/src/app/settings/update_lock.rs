//! "Install updates by themselves" where the installation never installs itself (RC-100-07): an
//! unknown installation or a package manager's. The engine installs nothing there by itself, so
//! the dialog locks the choice and says why instead of offering one that does nothing.

use iced::{Element, widget::Column};
use rc_engine::{
    UpdateStatus,
    settings::{SettingSpec, UPDATE_AUTO_KEY},
};

use super::SettingsDialog;
use crate::{
    app::{Message, update_ui::InstallShown},
    i18n::{error_text, lookup, t},
    theme::{
        Tokens,
        fit::{hint, label},
        mnemonic::Label,
    },
};

/// Why the automatic install is locked for `status`; `None` for a portable installation.
fn reason(status: &UpdateStatus) -> Option<String> {
    (status.install_kind != "portable").then(|| {
        let code = status
            .install_reason
            .as_deref()
            .unwrap_or("update.not_started");
        t!("update.page.auto_install_locked", reason = error_text(code))
    })
}

impl SettingsDialog {
    /// The install under way or its failure, for the Updates page.
    pub(in crate::app) fn set_install(&mut self, install: InstallShown) {
        self.install = install;
    }

    /// What [`Self::set_install`] set last.
    #[cfg(test)]
    pub(in crate::app) fn install(&self) -> &InstallShown {
        &self.install
    }

    /// Locks or frees the automatic install's choice by the status read last; nothing before
    /// both the settings and the status are there.
    pub(super) fn lock_updates(&mut self) {
        if let (Some(draft), Some(status)) = (self.draft.as_mut(), self.updates.as_deref()) {
            draft.lock(UPDATE_AUTO_KEY, reason(status));
        }
    }
}

/// A locked setting's row: its label and the reason, without a control - a disabled control is
/// no stop of the focus ring, so the label shows without its access key (RC-080-16).
pub(super) fn row<'a>(
    spec: &'static SettingSpec,
    reason: &'a str,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    Column::new()
        .spacing(4)
        .push(label(Label::parse(lookup(spec.label)).text.into_owned()))
        .push(hint(reason, tokens))
        .into()
}

#[cfg(test)]
#[path = "update_lock_tests.rs"]
mod tests;
