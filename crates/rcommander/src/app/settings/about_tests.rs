use rc_engine::{Command, Outcome};
use rcubes::palette::Event;

use super::{
    AboutMsg, AboutTab, copyright, data_fact, facts, link_messages, shown, version_line,
    window_title,
};
use crate::{
    app::{
        Effect, Message,
        harness::Harness,
        palette::PaletteMsg,
        settings::{Page, SettingsMessage},
        viewer::links,
    },
    i18n::t,
};

/// `app.about` answers MCP what the page shows.
#[tokio::test]
async fn app_about_answers_what_the_page_shows() {
    let (_root, harness) = Harness::temp_with_db().await;
    let outcome = harness
        .app
        .engine()
        .dispatch(Command::About {})
        .await
        .expect("answers");
    let Outcome::About(answer) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(answer, shown());
    let facts = facts(&answer);
    assert_eq!(facts[0].1, env!("CARGO_PKG_VERSION"));
    assert_eq!(facts[3].1, answer.platform);
    let line = version_line(&answer);
    assert!(line.starts_with("rCommander "), "{line}");
    for (_, value) in &facts {
        assert!(line.contains(value.as_str()), "{line} lacks {value}");
    }
}

/// The title names the program as Total Commander's does, never a path.
#[test]
fn the_window_title_is_name_version_and_author() {
    let about = shown();
    assert_eq!(
        window_title(),
        format!(
            "rCommander {} - made with \u{2665} by Alexander Herling / DEGOYA.digital",
            env!("CARGO_PKG_VERSION")
        )
    );
    assert_eq!(about.version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn the_page_opens_from_the_settings_and_keeps_its_tab_and_filter() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    harness
        .send(Message::Settings(SettingsMessage::Page(Page::About)))
        .await;
    let dialog = harness.app.settings.as_ref().expect("open");
    assert_eq!(dialog.page, Page::About);
    assert_eq!(Page::ALL.last(), Some(&Page::About), "the last page");

    harness
        .send(Message::Settings(SettingsMessage::About(AboutMsg::Tab(
            AboutTab::Licenses,
        ))))
        .await;
    harness
        .send(Message::Settings(SettingsMessage::About(AboutMsg::Filter(
            "mit".into(),
        ))))
        .await;
    let dialog = harness.app.settings.as_ref().expect("open");
    assert_eq!(dialog.about.tab, AboutTab::Licenses);
    assert_eq!(dialog.about.filter, "mit");
    assert!(!dialog.about.texts, "the table first");

    harness
        .send(Message::Settings(SettingsMessage::About(AboutMsg::Texts(
            true,
        ))))
        .await;
    let dialog = harness.app.settings.as_ref().expect("open");
    assert!(dialog.about.texts, "the licence texts in the table's place");
    assert_eq!(dialog.about.filter, "mit", "under the same filter");

    harness
        .send(Message::Settings(SettingsMessage::About(
            AboutMsg::CopyVersion,
        )))
        .await;
    let dialog = harness.app.settings.as_ref().expect("open");
    let (note, error) = dialog.note.as_ref().expect("a note");
    assert!(!error);
    assert_eq!(note, crate::i18n::t!("settings.about.version_copied"));
}

/// The credits carry GPL section 0's notices: copyright, no warranty, the licence to read
/// (RC-110-75).
#[test]
fn the_credits_name_the_copyright_holder() {
    assert_eq!(
        copyright(),
        "Copyright \u{a9} 2026 Alexander Herling / DEGOYA.digital"
    );
    let warranty = t!("settings.about.warranty");
    assert!(warranty.contains("NO WARRANTY"), "{warranty}");
    assert!(warranty.contains("version 3 or later"), "{warranty}");
}

/// "Show licence" turns to the licence texts under an empty filter, which puts rCommander's own
/// first, whatever the tab showed before (RC-110-75).
#[tokio::test]
async fn show_licence_opens_the_own_licence_text() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness
        .send(Message::Settings(SettingsMessage::OpenPage(Page::About)))
        .await;
    harness
        .send(Message::Settings(SettingsMessage::About(AboutMsg::Filter(
            "mit".into(),
        ))))
        .await;
    let before = harness.app.settings.as_ref().expect("open").note.clone();
    harness
        .send(Message::Settings(SettingsMessage::About(
            AboutMsg::ShowLicense,
        )))
        .await;
    let dialog = harness.app.settings.as_ref().expect("open");
    assert_eq!(dialog.about.tab, AboutTab::Licenses);
    assert!(dialog.about.texts, "the texts, not the table");
    assert!(dialog.about.filter.is_empty(), "the filter cleared");
    // The page may carry a note of its own (a database a test harness lacks); none is added.
    assert_eq!(dialog.note, before, "nothing copied");
}

#[tokio::test]
async fn the_palette_opens_the_about_page() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness.press("Ctrl+Shift+P").await;
    let palette = harness.app.palette.as_ref().expect("open");
    let at = palette
        .shown
        .iter()
        .position(|index| {
            palette
                .entry(*index)
                .is_some_and(|entry| entry.name == "about")
        })
        .expect("an about row");
    harness
        .send(Message::Palette(PaletteMsg::Find(Event::Pick(at))))
        .await;
    assert!(harness.app.palette.is_none());
    let dialog = harness.app.settings.as_ref().expect("the settings open");
    assert_eq!(dialog.page, Page::About);
}

/// Ctrl+Tab and Ctrl+Shift+Tab turn the page's tabs, as on the other pages (RC-100-20).
#[tokio::test]
async fn ctrl_tab_turns_the_tabs() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness
        .send(Message::Settings(SettingsMessage::OpenPage(Page::About)))
        .await;
    let tab = |harness: &Harness| harness.app.settings.as_ref().expect("open").about.tab;
    harness.press("Ctrl+Tab").await;
    assert_eq!(tab(&harness), AboutTab::Licenses);
    harness.press("Ctrl+Tab").await;
    assert_eq!(tab(&harness), AboutTab::About, "round");
    harness.press("Ctrl+Shift+Tab").await;
    assert_eq!(tab(&harness), AboutTab::Licenses);
}

/// A click on a published address opens it; the button beside it copies it (RC-100-64).
#[test]
fn a_click_opens_an_address_and_its_button_copies_it() {
    let url = "https://example.com/rcommander";
    let [click, button] = link_messages(url);
    assert!(
        matches!(click, AboutMsg::OpenLink(ref sent) if sent == url),
        "{click:?}"
    );
    assert!(
        matches!(button, AboutMsg::CopyLink(ref sent) if sent == url),
        "{button:?}"
    );
}

/// Every address the page shows as published passes the gate a click goes through.
#[test]
fn every_published_address_opens() {
    for link in shown().links {
        if let (Some(url), true) = (link.url, link.published) {
            assert!(links::opens(&url), "{url} would not open");
        }
    }
}

/// An address the gate lets through goes to the system on a blocking task, and the page keeps
/// quiet when the system took it.
#[tokio::test]
async fn an_allowed_address_is_handed_to_the_system() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness
        .send(Message::Settings(SettingsMessage::OpenPage(Page::About)))
        .await;
    harness.app.settings.as_mut().expect("open").note = None;
    let url = "https://example.com/about-open".to_owned();
    let effects = harness.app.about_message(AboutMsg::OpenLink(url.clone()));
    assert!(matches!(effects.as_slice(), [Effect::Task(_)]), "one task");
    assert!(links::open(url.clone()).await, "the task's future opens it");
    let effects = harness.app.about_message(AboutMsg::LinkOpened(url, true));
    assert!(effects.is_empty());
    assert!(harness.app.settings.as_ref().expect("open").note.is_none());
}

/// Refused by the gate or by the system: the address is copied and the note says so.
#[tokio::test]
async fn an_address_that_does_not_open_is_copied_with_a_note() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness
        .send(Message::Settings(SettingsMessage::OpenPage(Page::About)))
        .await;
    for message in [
        AboutMsg::OpenLink("file:///etc/passwd".to_owned()),
        AboutMsg::LinkOpened("https://example.com/refused".to_owned(), false),
    ] {
        harness.app.settings.as_mut().expect("open").note = None;
        let effects = harness.app.about_message(message);
        assert!(matches!(effects.as_slice(), [Effect::Task(_)]), "the copy");
        let dialog = harness.app.settings.as_ref().expect("open");
        let (note, error) = dialog.note.as_ref().expect("a note");
        assert!(error);
        assert_eq!(note, t!("settings.about.link_not_opened"));
    }
}

/// RC-100-95: the page names the data folder, marked when the copy is portable; the version
/// line for a bug report does not.
#[test]
fn the_page_names_the_data_folder() {
    let mut answer = shown();
    answer.data_dir = Some("D:\\rCommander\\data".to_owned());
    answer.portable = false;
    assert_eq!(data_fact(&answer).1, "D:\\rCommander\\data");
    assert!(!version_line(&answer).contains("rCommander\\data"));
    answer.portable = true;
    let portable = data_fact(&answer).1;
    assert!(portable.contains("D:\\rCommander\\data"), "{portable}");
    assert_ne!(portable, "D:\\rCommander\\data", "marked as portable");
}
