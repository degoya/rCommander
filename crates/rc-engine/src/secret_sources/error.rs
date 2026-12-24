//! Why a secret could not be taken from its source, or a reference was refused; each with a
//! stable code. The source's name is in the message so the person knows which one to look at.

use rc_vfs::PluginWords;

/// A secret source's failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SecretSourceError {
    /// The source runs and is locked: the person unlocks it in the manager's own window.
    #[error("the secret source {name} is locked; unlock it in the password manager and try again")]
    Locked { name: String },
    /// The manager behind the source does not answer.
    #[error("the secret source {name} does not answer; start the password manager's service")]
    Unreachable { name: String },
    /// The plugin has no valid licence.
    #[error("the secret source {name} has no valid licence")]
    Unlicensed { name: String },
    /// The plugin failed by itself: crashed, ran out of time, answered nothing or something
    /// invalid, or is suspended; `code` is the host's (`plugin_failed`, `plugin_timeout`, ...).
    #[error("the secret source {name} failed ({code})")]
    Failed {
        name: String,
        code: String,
        /// The plugin's text for a code of its own. Not in this message, which log lines carry.
        words: Option<Box<PluginWords>>,
    },
    /// The source is ready and has no such entry: removed or renamed in the manager.
    #[error("the secret source {name} has no such entry; pick it again in the connection")]
    EntryMissing { name: String },
    /// No installed, enabled secret source has this name (removed, switched off, plugins off,
    /// or `wincred` off or not on Windows).
    #[error("the secret source {name} is not installed or is switched off")]
    Missing { name: String },
    /// A reference that cannot be stored: an empty or overlong entry id or label, a control
    /// character; or a checkout reason that cannot be handed over.
    #[error("the secret source reference is refused: {reason}")]
    Invalid { reason: &'static str },
    /// A PAM system lends the secret only with a reason, and none is held for the connection
    /// (RC-100-38).
    #[error("the secret source {name} lends only with a reason; give one and connect again")]
    ReasonNeeded { name: String },
    /// The account a session logged in with has ended, or the source lends another one now
    /// (RC-130-11): the session stays who it is.
    #[error(
        "what the secret source {name} lent this session has ended; disconnect and connect again"
    )]
    LeaseEnded { name: String },
    /// A source that answers on an address only the person knows, and none is entered and
    /// approved for the plugin as it is signed now (RC-130-11).
    #[error(
        "the secret source {name} has no approved address; set it up in the connection manager"
    )]
    NotSetUp { name: String },
    /// An address no secret source may have.
    #[error("the address is refused: {reason}")]
    AddressInvalid { reason: &'static str },
    /// The source was installed again under another signing key since the form was filled.
    #[error("the secret source {name} is signed by another key than the one shown")]
    OtherKey { name: String },
    /// A value for the access to such a source that no header can carry.
    #[error("the value holds a line break or another control character")]
    AccessValueInvalid,
    /// MCP searched a source at an address the person entered.
    #[error(
        "the secret source {name} answers at an address a person entered; only a person searches \
         it, in the rCommander window"
    )]
    SearchGuiOnly { name: String },
}

impl SecretSourceError {
    /// Every code of this enum.
    pub const ALL_CODES: &[&str] = &[
        "secret_source_locked",
        "secret_source_unreachable",
        "secret_source_unlicensed",
        "secret_source_failed",
        "secret_source_entry_missing",
        "secret_source_missing",
        "secret_source_invalid",
        "secret_source_reason_needed",
        "secret_source_lease_ended",
        "secret_source_not_set_up",
        "secret_source_address_invalid",
        "secret_source_other_key",
        "secret_source_value_invalid",
        "secret_source_search_gui_only",
    ];

    /// What the plugin says of its failure in its own words, shown with its name (RC-130-11).
    #[must_use]
    pub fn plugin_words(&self) -> Option<&PluginWords> {
        match self {
            Self::Failed { words, .. } => words.as_deref(),
            _ => None,
        }
    }

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Locked { .. } => "secret_source_locked",
            Self::Unreachable { .. } => "secret_source_unreachable",
            Self::Unlicensed { .. } => "secret_source_unlicensed",
            Self::Failed { .. } => "secret_source_failed",
            Self::EntryMissing { .. } => "secret_source_entry_missing",
            Self::Missing { .. } => "secret_source_missing",
            Self::Invalid { .. } => "secret_source_invalid",
            Self::ReasonNeeded { .. } => "secret_source_reason_needed",
            Self::LeaseEnded { .. } => "secret_source_lease_ended",
            Self::NotSetUp { .. } => "secret_source_not_set_up",
            Self::AddressInvalid { .. } => "secret_source_address_invalid",
            Self::OtherKey { .. } => "secret_source_other_key",
            Self::AccessValueInvalid => "secret_source_value_invalid",
            Self::SearchGuiOnly { .. } => "secret_source_search_gui_only",
        }
    }
}
