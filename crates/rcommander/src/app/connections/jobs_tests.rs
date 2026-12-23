use rc_engine::{EngineError, SecretSourceError};
use rc_vfs::PluginWords;

use super::shown;
use crate::i18n::error_text;

/// The manager's search, test and connect answer with this text (RC-130-11): the plugin's words
/// behind its name, or rCommander's own for the code.
#[test]
fn a_secret_source_is_shown_in_its_own_words() {
    let failed = |words| {
        EngineError::SecretSource(SecretSourceError::Failed {
            name: "A vault".to_owned(),
            code: "vault.token_expired".to_owned(),
            words,
        })
    };
    let words = PluginWords {
        plugin: "A vault".to_owned(),
        text: "The token has expired".to_owned(),
    };
    let text = error_text(shown(&failed(Some(Box::new(words)))));
    assert!(
        text.contains("A vault") && text.contains("The token has expired"),
        "{text}"
    );
    assert_eq!(shown(&failed(None)), "secret_source_failed");
}
