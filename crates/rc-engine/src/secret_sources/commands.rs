//! The `secrets.source*` commands: the installed sources and their state, a search in one, and
//! a connection's references set and removed. Listing and searching are reads - titles, users and
//! addresses, never a value; `secrets.source_map` and `secrets.source_unmap` are `GuiOnly`. A source
//! at an address the person entered (RC-130-11) is asked for the window only: MCP reads its state
//! from what is stored, and its search is refused.

use rc_db::{MAX_SOURCE_ENTRY_ID_CHARS, MAX_SOURCE_LABEL_CHARS};
use rc_plugin_api::secrets::{SecretEntry, SourceState};
use rc_plugin_host::InstalledPlugin;
use serde::{Deserialize, Serialize};

use super::{
    PLUGIN_SOURCE_PREFIX, SecretSourceError, SecretSourceRef, SourceAccess, SourceAccessInfo,
    WINCRED_SOURCE, access::needs_address, said::told_code,
};
use crate::{ConnectionId, Engine, EngineError, Outcome, SecretKind, read_guard::from_mcp};

/// The most entries one search answers.
pub const MAX_SOURCE_RESULTS: u32 = 50;

/// One installed source and whether it answers now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretSourceInfo {
    /// `plugin:<id>`: what a reference names.
    pub source: String,
    pub name: String,
    /// `ready`, `locked`, `unreachable`, `unlicensed`, or `failed` with the host's `code`; for MCP
    /// `not_asked` of a source at an entered address.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A PAM system that lends its secret for a session (`[secrets] checkout = true`,
    /// RC-100-38).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lends: bool,
    /// Whether an address is entered and approved, for a source that needs one (RC-130-11);
    /// never which one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<SourceAccessInfo>,
}

/// One entry a search found: what the person picks it by, never a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceEntry {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl From<SecretEntry> for SourceEntry {
    fn from(entry: SecretEntry) -> Self {
        Self {
            id: entry.id,
            title: entry.title,
            user: entry.user,
            url: entry.url,
        }
    }
}

/// The answer of a `secrets.source*` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum SecretSourcesOutcome {
    /// `secrets.sources`: the installed sources by name, and the connection's references when
    /// one was named.
    Sources {
        sources: Vec<SecretSourceInfo>,
        mappings: Vec<SecretSourceRef>,
    },
    /// `secrets.source_search`: the entries found.
    Entries {
        source: String,
        entries: Vec<SourceEntry>,
    },
    /// The connection's references after `secrets.source_map` or `secrets.source_unmap`.
    Mappings {
        connection_id: ConnectionId,
        mappings: Vec<SecretSourceRef>,
    },
    /// `secrets.checkout_reason`: whether a reason is held for the connection's next checkout
    /// now (RC-100-38).
    Reason {
        connection_id: ConnectionId,
        held: bool,
    },
    /// A source's address and the slots that hold a value, after `secrets.source_access`,
    /// `secrets.source_access_save` or `secrets.source_access_delete` (RC-130-11).
    Access(SourceAccess),
    /// `secrets.source_test`: the source's `state`, as `secrets.sources` names it.
    Tested { source: String, state: String },
}

pub(super) fn answer(outcome: SecretSourcesOutcome) -> Outcome {
    Outcome::SecretSources(Box::new(outcome))
}

/// Whether `text` holds a control character; a reference keeps none.
fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// What a reference must be to be stored, from the window or from an import: a source name of
/// the form `plugin:<id>` or `wincred`, an entry id and a label within bounds, no control
/// character. Whether the source is installed is not asked here.
pub(crate) fn check_reference(reference: &SecretSourceRef) -> Result<(), EngineError> {
    let invalid = |reason| Err(SecretSourceError::Invalid { reason }.into());
    let named = reference.source == WINCRED_SOURCE
        || reference
            .source
            .strip_prefix(PLUGIN_SOURCE_PREFIX)
            .is_some_and(|id| {
                id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            });
    if !named {
        return invalid("the source is not a plugin or the Windows credential manager");
    }
    // A reference of kind `totp_seed` names the entry whose current code a password manager
    // makes (field `totp`, RC-060-08); the credential manager keeps a fixed value, no code.
    if reference.kind == SecretKind::TotpSeed && reference.source == WINCRED_SOURCE {
        return invalid("the Windows credential manager makes no one-time code");
    }
    let id_chars = reference.entry_id.chars().count();
    if id_chars == 0 || id_chars > MAX_SOURCE_ENTRY_ID_CHARS {
        return invalid("the entry id is empty or too long");
    }
    if reference.entry_label.chars().count() > MAX_SOURCE_LABEL_CHARS {
        return invalid("the label is too long");
    }
    if has_control(&reference.entry_id) || has_control(&reference.entry_label) {
        return invalid("a control character");
    }
    Ok(())
}

impl Engine {
    /// `secrets.sources`: each installed, enabled source asked for its state; for MCP one at an
    /// entered address is not asked.
    pub(crate) async fn list_secret_sources(
        &self,
        connection: Option<ConnectionId>,
    ) -> Result<Outcome, EngineError> {
        let mappings = match connection {
            Some(id) => {
                let db = self.db()?;
                db.connection(id).await?;
                db.secret_sources(id).await?
            }
            None => Vec::new(),
        };
        let mut sources = Vec::new();
        if self.wincred_offered().await {
            sources.push(SecretSourceInfo {
                source: WINCRED_SOURCE.to_owned(),
                name: Self::wincred_source().name,
                state: SourceState::Ready.as_str().to_owned(),
                code: None,
                lends: false,
                access: None,
            });
        }
        for package in self.installed_sources().await {
            let source = format!("{PLUGIN_SOURCE_PREFIX}{}", package.manifest.id);
            let name = package.manifest.name.clone();
            let lends = package.manifest.lends_secrets();
            let access = self.source_access_info(&package.manifest).await?;
            let (state, code) = if from_mcp() && needs_address(&package.manifest) {
                self.source_state_unasked(&package.manifest).await?
            } else {
                self.source_state(package).await?
            };
            sources.push(SecretSourceInfo {
                source,
                name,
                state,
                code,
                lends,
                access,
            });
        }
        sources
            .sort_by(|left, right| (&left.name, &left.source).cmp(&(&right.name, &right.source)));
        Ok(answer(SecretSourcesOutcome::Sources { sources, mappings }))
    }

    /// The state the source of `package` answers now, and the code that goes with `failed`.
    async fn source_state(
        &self,
        package: InstalledPlugin,
    ) -> Result<(String, Option<String>), EngineError> {
        let failed = |code| Ok(("failed".to_owned(), Some(code)));
        match self.build_source(package).await {
            Ok(loaded) => match loaded.status().await {
                Ok(state) => Ok((state.as_str().to_owned(), None)),
                Err(failure) => {
                    let words = self.source_words(&loaded, &failure).await;
                    failed(told_code(&failure, words.as_deref()))
                }
            },
            Err(EngineError::SecretSource(SecretSourceError::Failed { code, .. })) => failed(code),
            // Not set up yet, or its access lies in a locked vault: the list says so.
            Err(
                error @ (EngineError::VaultLocked
                | EngineError::SecretSource(SecretSourceError::NotSetUp { .. })),
            ) => failed(error.code().to_owned()),
            Err(error) => Err(error),
        }
    }

    /// `secrets.source_search`: at most [`MAX_SOURCE_RESULTS`] entries of `source` matching
    /// `query`. A source that is not ready answers why, as a connect would; one at an entered
    /// address is searched in the window only.
    pub(crate) async fn search_secret_source(
        &self,
        source: &str,
        query: &str,
    ) -> Result<Outcome, EngineError> {
        if from_mcp()
            && let Ok(package) = self.source_package(source).await
            && needs_address(&package.manifest)
        {
            let name = package.manifest.name;
            return Err(SecretSourceError::SearchGuiOnly { name }.into());
        }
        let loaded = self.load_source(source).await?;
        match loaded.search(query, MAX_SOURCE_RESULTS).await {
            Ok(entries) => Ok(answer(SecretSourcesOutcome::Entries {
                source: source.to_owned(),
                entries: entries.into_iter().map(SourceEntry::from).collect(),
            })),
            Err(failure) => Err(self.source_failed(&loaded, &failure, true).await),
        }
    }

    /// `secrets.source_map`: the secret `kind` of connection `id` is taken from `entry_id` of
    /// `source` from now on. The source has to be installed; it need not be ready.
    pub(crate) async fn map_secret_source(
        &self,
        reference: SecretSourceRef,
    ) -> Result<Outcome, EngineError> {
        check_reference(&reference)?;
        let known = if reference.source == WINCRED_SOURCE {
            self.wincred_offered().await
        } else {
            self.installed_sources().await.iter().any(|package| {
                reference.source.strip_prefix(PLUGIN_SOURCE_PREFIX)
                    == Some(package.manifest.id.as_str())
            })
        };
        if !known {
            return Err(SecretSourceError::Missing {
                name: reference.source,
            }
            .into());
        }
        let id = reference.connection_id;
        {
            // A reference makes the connection hold a secret (`connections.rs`).
            let _writes = self.inner.secret_writes.lock().await;
            self.db()?.set_secret_source(&reference).await?;
        }
        self.forget_remote(id).await;
        self.mappings(id).await
    }

    /// `secrets.source_unmap`: the secret `kind` of connection `id` comes from the vault again.
    pub(crate) async fn unmap_secret_source(
        &self,
        id: ConnectionId,
        kind: SecretKind,
    ) -> Result<Outcome, EngineError> {
        let db = self.db()?;
        db.connection(id).await?;
        if db.remove_secret_source(id, kind).await? {
            self.forget_remote(id).await;
        }
        self.mappings(id).await
    }

    async fn mappings(&self, id: ConnectionId) -> Result<Outcome, EngineError> {
        let mappings = self.db()?.secret_sources(id).await?;
        Ok(answer(SecretSourcesOutcome::Mappings {
            connection_id: id,
            mappings,
        }))
    }
}
