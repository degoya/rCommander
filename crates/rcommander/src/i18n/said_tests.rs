use rc_engine::EngineError;
use rc_vfs::{PluginWords, VfsError};

use super::{failure_text, shown};
use crate::i18n::error_text;

fn failed(said: Option<&str>) -> EngineError {
    EngineError::Vfs(VfsError::Plugin {
        path: "/a".into(),
        code: "plugin_failed",
        said: said.map(|text| {
            Box::new(PluginWords {
                plugin: "Cloud".to_owned(),
                text: text.to_owned(),
            })
        }),
    })
}

#[test]
fn a_plugins_words_are_shown_behind_its_name() {
    let text = error_text(shown(&failed(Some("The region is eu-1"))));
    assert!(
        text.contains("Cloud") && text.contains("The region is eu-1"),
        "{text}"
    );
    assert_eq!(shown(&failed(None)), "plugin_failed");
}

#[test]
fn a_text_is_kept_once() {
    let one = shown(&failed(Some("again")));
    let two = shown(&failed(Some("again")));
    assert!(std::ptr::eq(one, two));
}

#[test]
fn a_jobs_failure_shows_them_too() {
    assert_eq!(
        failure_text("plugin_failed", None),
        error_text("plugin_failed")
    );
    let words = PluginWords {
        plugin: "Cloud".to_owned(),
        text: "The object is archived".to_owned(),
    };
    let text = failure_text("plugin_failed", Some(&words));
    assert!(text.contains("The object is archived"), "{text}");
}
