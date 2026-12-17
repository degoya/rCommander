use rc_engine::SETTINGS;

use super::{FindMsg, Target, hits};
use crate::app::{
    Message,
    field_walk::ring_settings_tests::settings_open,
    settings::{
        Page, SettingsMessage,
        tabs::{Tab, here, place},
    },
};

fn find(message: FindMsg) -> Message {
    Message::Settings(SettingsMessage::Find(message))
}

#[test]
fn a_setting_is_found_by_its_name_its_key_its_help_and_its_choices() {
    let targets = |text: &str| -> Vec<Target> { hits(text).iter().map(|hit| hit.target).collect() };
    assert_eq!(
        targets("extra row height")[0],
        Target::Row("appearance.row_spacing")
    );
    assert!(targets("HEIGHT row").contains(&Target::Row("appearance.row_spacing")));
    assert_eq!(
        targets("compare.external_preset"),
        [Target::Row("compare.external_preset")]
    );
    assert!(targets("kaleidoscope").contains(&Target::Row("compare.external_preset")));
    assert_eq!(targets("shortcuts")[0], Target::Tab(Tab::Shortcuts));
    assert_eq!(targets("host keys")[0], Target::Page(Page::HostKeys));
    assert!(targets("no such words here").is_empty());
    assert!(targets("   ").is_empty());
    let hit = &hits("extra row height")[0];
    assert!(!hit.name.contains('&'), "{}", hit.name);
    assert_eq!(hit.place, "File lists > Rows");
}

/// Every setting drawn on this system is found by its key, and the hit turns to its page and tab and
/// frames its row; the page list and the tabs end it.
#[tokio::test]
async fn every_hit_opens_its_page_and_tab() {
    let (_root, mut harness) = settings_open().await;
    for spec in SETTINGS.iter().filter(|spec| here(spec.key)) {
        if spec.key == rc_engine::settings::KEYMAP_KEY {
            continue;
        }
        let hit = hits(spec.key);
        assert!(
            hit.iter().any(|hit| hit.target == Target::Row(spec.key)),
            "{} is not found",
            spec.key
        );
        harness.send(find(FindMsg::Text(spec.key.to_owned()))).await;
        harness.send(find(FindMsg::Go(Target::Row(spec.key)))).await;
        let (page, tab) = place(spec.key).expect("a place");
        let dialog = harness.app.settings.as_ref().expect("the settings");
        assert_eq!(dialog.page(), page, "{}", spec.key);
        assert_eq!(harness.app.settings_tabs.chosen(page), tab, "{}", spec.key);
        assert_eq!(dialog.find.found(), Some(spec.key));
        assert!(!dialog.find.searching());
    }
    harness
        .send(Message::Settings(SettingsMessage::Page(Page::Vault)))
        .await;
    let dialog = harness.app.settings.as_ref().expect("the settings");
    assert_eq!(dialog.find.found(), None);
}

/// Enter in the field takes the first hit; Escape ends the search first and closes the window
/// only then.
#[tokio::test]
async fn enter_takes_the_first_hit_and_escape_ends_the_search() {
    let (_root, mut harness) = settings_open().await;
    harness.send(find(FindMsg::Text("row height".into()))).await;
    harness.send(find(FindMsg::First)).await;
    let dialog = harness.app.settings.as_ref().expect("the settings");
    assert_eq!(dialog.page(), Page::FileLists);
    harness.send(find(FindMsg::Text("zzz".into()))).await;
    harness.send(find(FindMsg::First)).await;
    harness.press("Escape").await;
    let dialog = harness.app.settings.as_ref().expect("still open");
    assert!(!dialog.find.searching());
    harness.press("Escape").await;
    assert!(harness.app.settings.is_none());
}
