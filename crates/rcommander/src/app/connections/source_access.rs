//! The page of the secret sources that need an address (RC-130-11), opened from under the tree
//! while such a source is installed: the sources on the left, the form of one on the right - the
//! address its vault answers at, whether the person allows the plugin to ask it, and the values
//! of the plugin's slots, typed hidden and never shown once stored. Test asks the source for its
//! state at the saved address.
//!
//! The engine keeps address, approval and values together: another address starts without an
//! approval and without values, so typing one here takes the tick away.

use rc_engine::{
    Chord, Command, Outcome, SecretParam, SecretSourcesOutcome, SourceAccess, SourceAccessRequest,
    inventory::InventorySecret, secret_sources::SecretSourceInfo,
};
use rc_vault::{ExposeSecret as _, SecretString};

use super::{
    ConnMsg, ConnectionManager,
    jobs::ConnJob,
    preview::{PageKey, page_key},
    sources::list_sources,
    vault::{AfterVault, Ask},
};
use crate::{
    app::{Effect, Message},
    i18n::error_text,
};

/// The open page.
#[derive(Debug, Default)]
pub struct SourceAccessPage {
    /// The source in the form, as `plugin:<id>`.
    pub source: Option<String>,
    /// What the engine keeps for it; `None` until it was read.
    pub access: Option<SourceAccess>,
    pub address: String,
    pub approved: bool,
    /// What is typed into each slot's field now; a stored value is never read back.
    pub typed: Vec<(String, SecretString)>,
    /// The state the last test found.
    pub tested: Option<String>,
    /// A command runs.
    pub busy: bool,
    /// The running command changes the access: the sources are read again after it.
    changing: bool,
    /// The running command is the save: a vault that is not open asks and saves again.
    saving: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SourceAccessMsg {
    /// The button under the tree.
    Open,
    /// Back to the tree.
    Back,
    /// A source into the form.
    Pick(String),
    Address(String),
    Approve(bool),
    /// A slot's field: its name and what is typed.
    Typed(String, SecretString),
    Save,
    Test,
    /// Address, approval and values go.
    Remove,
    /// The engine answered.
    Answer(Box<Result<Outcome, &'static str>>),
}

fn run(command: Command) -> Effect {
    Effect::Connections(ConnJob::SourceAccess(Box::new(command)))
}

impl SourceAccessPage {
    /// What is typed into `slot`.
    pub fn typed(&self, slot: &str) -> &str {
        self.typed
            .iter()
            .find(|(name, _)| name == slot)
            .map_or("", |(_, value)| value.expose_secret())
    }

    /// The address as stored, empty for none.
    fn stored_address(&self) -> &str {
        self.access
            .as_ref()
            .and_then(|access| access.address.as_deref())
            .unwrap_or_default()
    }

    pub fn can_save(&self) -> bool {
        !self.busy && self.access.is_some() && !self.address.trim().is_empty()
    }

    /// Whether the saved access can be tested: approved, and the form shows nothing else.
    pub fn can_test(&self) -> bool {
        !self.busy
            && self.approved
            && self
                .typed
                .iter()
                .all(|(_, value)| value.expose_secret().is_empty())
            && self.address.trim() == self.stored_address()
            && self.access.as_ref().is_some_and(|access| access.approved)
    }

    pub fn can_remove(&self) -> bool {
        !self.busy && !self.stored_address().is_empty()
    }

    fn show(source: String) -> (Self, Effect) {
        let effect = run(Command::GetSourceAccess {
            source: source.clone(),
        });
        let page = Self {
            source: Some(source),
            busy: true,
            ..Self::default()
        };
        (page, effect)
    }

    fn fill(&mut self, access: SourceAccess) {
        self.address = access.address.clone().unwrap_or_default();
        self.approved = access.approved;
        self.typed.clear();
        self.access = Some(access);
    }

    fn request(&self) -> Option<SourceAccessRequest> {
        Some(SourceAccessRequest {
            source: self.source.clone()?,
            plugin_key: self.access.as_ref()?.plugin_key.clone(),
            address: self.address.trim().to_owned(),
            approved: self.approved,
            secrets: self
                .typed
                .iter()
                .filter(|(_, value)| !value.expose_secret().is_empty())
                .map(|(slot, value)| InventorySecret {
                    slot: slot.clone(),
                    value: SecretParam::new(value.expose_secret().to_owned()),
                })
                .collect(),
        })
    }

    /// The one command that runs now.
    fn start(&mut self, command: Command, changing: bool) -> Vec<Effect> {
        self.busy = true;
        self.changing = changing;
        self.error = None;
        self.tested = None;
        vec![run(command)]
    }

    fn answered(&mut self, result: Result<Outcome, &'static str>) -> Vec<Effect> {
        let outcome = match result {
            Ok(Outcome::SecretSources(outcome)) => *outcome,
            Ok(_) => {
                self.busy = false;
                return Vec::new();
            }
            Err(code) => {
                self.busy = false;
                self.changing = false;
                self.error = Some(error_text(code));
                return Vec::new();
            }
        };
        match outcome {
            // An answer about the source shown before says nothing about this one.
            SecretSourcesOutcome::Access(access)
                if Some(&access.source) == self.source.as_ref() =>
            {
                self.busy = false;
                self.fill(access);
                if std::mem::take(&mut self.changing) {
                    return vec![list_sources()];
                }
            }
            SecretSourcesOutcome::Tested { source, state }
                if Some(&source) == self.source.as_ref() =>
            {
                self.busy = false;
                self.tested = Some(state);
                return vec![list_sources()];
            }
            _ => {}
        }
        Vec::new()
    }
}

impl ConnectionManager {
    /// The installed sources that reach an address a person enters.
    pub fn addressed_sources(&self) -> impl Iterator<Item = &SecretSourceInfo> {
        self.sources
            .sources
            .iter()
            .filter(|info| info.access.is_some())
    }

    pub(super) fn on_source_access(&mut self, message: SourceAccessMsg) -> Vec<Effect> {
        if let SourceAccessMsg::Open = message {
            // A question stands in place of the form: a page over it would hide it.
            if self.asks() {
                return Vec::new();
            }
            let Some(source) = self
                .addressed_sources()
                .next()
                .map(|info| info.source.clone())
            else {
                return Vec::new();
            };
            let (page, effect) = SourceAccessPage::show(source);
            self.source_access = Some(page);
            self.pending = None;
            return vec![effect];
        }
        let Some(page) = self.source_access.as_mut() else {
            return Vec::new();
        };
        match message {
            SourceAccessMsg::Open => {}
            SourceAccessMsg::Back => self.source_access = None,
            SourceAccessMsg::Pick(source) => {
                // A change on its way is waited for: its answer belongs to the form that sent it.
                if !page.busy {
                    let (shown, effect) = SourceAccessPage::show(source);
                    *page = shown;
                    return vec![effect];
                }
            }
            SourceAccessMsg::Address(address) => {
                page.approved = address.trim() == page.stored_address()
                    && page.access.as_ref().is_some_and(|access| access.approved);
                page.address = address;
                page.tested = None;
            }
            SourceAccessMsg::Approve(on) => page.approved = on,
            SourceAccessMsg::Typed(slot, value) => {
                page.typed.retain(|(name, _)| *name != slot);
                page.typed.push((slot, value));
            }
            SourceAccessMsg::Save => {
                if let (true, Some(request)) = (page.can_save(), page.request()) {
                    page.saving = true;
                    return page.start(Command::SaveSourceAccess(request), true);
                }
            }
            SourceAccessMsg::Test => {
                if let (true, Some(source)) = (page.can_test(), page.source.clone()) {
                    return page.start(Command::TestSecretSource { source }, false);
                }
            }
            SourceAccessMsg::Remove => {
                if let (true, Some(source)) = (page.can_remove(), page.source.clone()) {
                    return page.start(Command::DeleteSourceAccess { source }, true);
                }
            }
            SourceAccessMsg::Answer(result) => {
                let saving = std::mem::take(&mut page.saving);
                let refused = match &*result {
                    Err(code) if saving => Ask::for_code(code),
                    _ => None,
                };
                let effects = page.answered(*result);
                if let Some(ask) = refused {
                    // Nothing was stored: the page keeps what is typed and is saved again once
                    // the vault is open.
                    page.error = None;
                    self.vault = Some(ask.state());
                    return self.ask_vault(ask, AfterVault::SourceAccess);
                }
                return effects;
            }
        }
        Vec::new()
    }

    /// A key while the page is shown: Escape goes back to the tree, Enter saves.
    pub(super) fn source_access_key(&mut self, chord: &Chord, captured: bool) -> Vec<Effect> {
        match page_key(chord, captured) {
            Some(PageKey::Leave) => {
                self.source_access = None;
                Vec::new()
            }
            Some(PageKey::Import) => self.on_source_access(SourceAccessMsg::Save),
            None => Vec::new(),
        }
    }
}

/// The message of the page's controls.
pub fn msg(message: SourceAccessMsg) -> Message {
    Message::Connections(ConnMsg::SourceAccess(message))
}

#[cfg(test)]
#[path = "source_access_tests.rs"]
mod tests;
