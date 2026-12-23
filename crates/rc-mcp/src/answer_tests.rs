use rc_engine::{EngineError, SecretSourceError};
use rc_vfs::{PluginWords, VfsError};

use super::refused;

fn words() -> Option<Box<PluginWords>> {
    Some(Box::new(PluginWords {
        plugin: "A vault".to_owned(),
        text: "The token has expired".to_owned(),
    }))
}

/// A plugin's text is told as the plugin's, once, beside the stable code (RC-130-11).
#[test]
fn a_plugins_words_are_marked_as_its_own() {
    let source = EngineError::SecretSource(SecretSourceError::Failed {
        name: "A vault".to_owned(),
        code: "vault.token_expired".to_owned(),
        words: words(),
    });
    let tree = EngineError::Vfs(VfsError::Plugin {
        path: "/a".into(),
        code: "plugin_failed",
        said: words(),
    });
    for (error, code) in [(source, "secret_source_failed"), (tree, "plugin_failed")] {
        let answer = serde_json::to_value(refused(&error)).expect("json");
        assert_eq!(answer["isError"], true);
        let body = answer["content"][0]["text"].as_str().expect("a text");
        let body: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(body["code"], code);
        let message = body["error"].as_str().expect("a message");
        let marked = "the plugin \"A vault\" says: \"The token has expired\"";
        assert_eq!(message.matches(marked).count(), 1, "{message}");
    }
}
