//! The access keys of the schema rows (RC-080-16), in every catalogue: on each page and tab the
//! rows draw, no letter twice and none of the window's own buttons'; a row whose control takes
//! no key, a row of the Themes tab and an option of a group carry no mark, since they draw their
//! label as it is written. The ring tests (`focus_ring_settings_tests.rs`) walk the English pages
//! on this system; these hold the rows of every system and language.

use rc_engine::{
    SETTINGS,
    compare::preset::Platform,
    settings::{COMPARE_ARGS_KEY, COMPARE_PRESET_KEY, COMPARE_TOOL_KEY, SettingKind, SettingSpec},
};

use super::{applies, offered, shell_choices, start_choices, takes_key};
use crate::{
    app::{
        palette::workspaces::WorkspaceRow,
        settings::{
            Page,
            tabs::{self, Tab},
            view::schema_page,
        },
    },
    i18n::fill_in,
    locale::Lang,
    theme::mnemonic::Label,
};

const LANGS: [Lang; 4] = [Lang::En, Lang::De, Lang::Fr, Lang::Es];

/// The window's buttons beside every page: OK and Cancel take none, Apply its letter.
const WINDOW: &[&str] = &["settings.apply"];

/// The buttons of their own a page or tab draws beside its rows, with their letters.
fn own_buttons(page: Page, tab: Option<Tab>) -> &'static [&'static str] {
    match (page, tab) {
        (Page::Appearance, Some(Tab::Fonts)) => &["settings.fonts.mono_only"],
        (Page::Mcp, Some(Tab::McpServer)) => {
            &["settings.mcp.copy_token", "settings.mcp.rotate_token"]
        }
        (Page::Programs, Some(Tab::VirusCheck)) => &["scan.test"],
        (Page::Import, _) => &[
            "tc_import.open",
            "settings.import.export",
            "settings.import.import",
        ],
        _ => &[],
    }
}

/// The access key of the catalogue text `key` in `lang`.
fn letter(lang: Lang, key: &'static str) -> Option<char> {
    Label::parse(&fill_in(lang, key, &[])).letter
}

/// Each page, under each tab that draws schema rows row by row (`None`: a page without tabs).
fn screens() -> Vec<(Page, Option<Tab>)> {
    let mut screens = Vec::new();
    for page in Page::ALL {
        if schema_page(page).is_none() {
            continue;
        }
        let tabs = tabs::of(page);
        if tabs.is_empty() {
            screens.push((page, None));
        }
        for tab in tabs {
            // The table of keys and the themes draw no row by row.
            if !matches!(tab, Tab::Shortcuts | Tab::Themes) {
                screens.push((page, Some(tab)));
            }
        }
    }
    screens
}

/// The rows `page` draws under `tab` on any system (`tabs::here` left out: Windows shows more).
fn rows(page: Page, tab: Option<Tab>) -> Vec<&'static SettingSpec> {
    tabs::rows(page, tab)
}

#[test]
fn no_access_key_repeats_on_a_settings_page_in_any_language() {
    for lang in LANGS {
        for (page, tab) in screens() {
            let rows = rows(page, tab);
            let associations = rows
                .iter()
                .any(|spec| matches!(spec.kind, SettingKind::FileAssociations { .. }));
            let mut taken: Vec<(char, &str)> = Vec::new();
            let buttons = WINDOW
                .iter()
                .chain(own_buttons(page, tab))
                .chain(associations.then_some(&"settings.associations.edit"));
            for &key in buttons {
                if let Some(letter) = letter(lang, key) {
                    taken.push((letter, key));
                }
            }
            for spec in rows.iter().filter(|spec| takes_key(&spec.kind)) {
                let Some(letter) = letter(lang, spec.label) else {
                    continue;
                };
                if let Some((_, first)) = taken.iter().find(|(seen, _)| *seen == letter) {
                    panic!(
                        "{lang:?}, {page:?} {tab:?}: {letter:?} of {} is {first}'s",
                        spec.label
                    );
                }
                taken.push((letter, spec.label));
            }
        }
    }
}

/// The Themes tab's rows (`themes_page.rs`), a row whose control is no one stop and every option
/// of a group draw their label without reading a mark: none has one.
#[test]
fn a_label_that_takes_no_key_carries_no_mark() {
    for lang in LANGS {
        for spec in SETTINGS.iter() {
            let themes = tabs::place(spec.key) == Some((Page::Appearance, Some(Tab::Themes)));
            if themes || !takes_key(&spec.kind) {
                assert_eq!(letter(lang, spec.label), None, "{lang:?}: {}", spec.label);
            }
            if let SettingKind::Choice { choices, .. } = spec.kind {
                for choice in choices {
                    assert_eq!(
                        letter(lang, choice.label),
                        None,
                        "{lang:?}: {}",
                        choice.label
                    );
                }
            }
        }
    }
}

/// The rows carry the letters planned for them: on the Plugins tab, with letters to spare, every
/// row has one in English - its switches and its fields alike.
#[test]
fn the_plugins_rows_answer_to_their_letters() {
    for spec in rows(Page::Plugins, Some(Tab::PluginSettings)) {
        assert!(
            letter(Lang::En, spec.label).is_some(),
            "{} has no access key",
            spec.label
        );
    }
}

#[test]
fn each_system_offers_its_own_compare_tools() {
    let spec = SETTINGS
        .iter()
        .find(|spec| spec.key == COMPARE_PRESET_KEY)
        .expect("the setting");
    let SettingKind::Choice { choices, .. } = spec.kind else {
        panic!("a choice");
    };
    let on = |platform| -> Vec<&str> {
        offered(spec.key, choices, platform)
            .iter()
            .map(|choice| choice.value)
            .collect()
    };
    assert_eq!(
        on(Platform::Windows),
        ["custom", "beyond_compare", "araxis_merge", "winmerge"]
    );
    assert_eq!(
        on(Platform::MacOs),
        [
            "custom",
            "file_merge",
            "kaleidoscope",
            "beyond_compare",
            "araxis_merge"
        ]
    );
    assert_eq!(on(Platform::Linux), ["custom", "beyond_compare"]);
}

#[test]
fn the_compare_program_counts_only_while_no_tool_is_named() {
    for key in [COMPARE_TOOL_KEY, COMPARE_ARGS_KEY] {
        assert!(applies(key, "custom"));
        assert!(applies(key, ""));
        assert!(!applies(key, "winmerge"), "{key}");
    }
    assert!(applies(COMPARE_PRESET_KEY, "winmerge"));
}

/// What a list offers: each value with the text it shows.
fn shown(options: &[crate::theme::layout::Labeled<String>]) -> Vec<(&str, String)> {
    options
        .iter()
        .map(|option| (option.0.as_str(), option.to_string()))
        .collect()
}

/// RC-120-79: the start workspace is chosen by name, none is "None" and not a shell, and a
/// deleted one is shown as what it is.
#[test]
fn the_start_workspace_is_chosen_by_name() {
    let row = |id, name: &str| WorkspaceRow {
        id,
        name: name.to_owned(),
        active: false,
    };
    let rows = [row(4, "Servers"), row(2, "Web")];
    let all = [
        ("", "None".to_owned()),
        ("4", "Servers".to_owned()),
        ("2", "Web".to_owned()),
    ];
    assert_eq!(shown(&start_choices(&rows, "")), all);
    assert_eq!(shown(&start_choices(&rows, "2")), all);
    let gone = start_choices(&rows, "7");
    assert_eq!(
        shown(&gone).last(),
        Some(&("7", "No longer exists (no. 7)".to_owned()))
    );
    let long = start_choices(&[row(1, &"long name ".repeat(12))], "");
    assert!(long[1].to_string().chars().count() < 80, "cut to the list");
}

/// The terminal's shell keeps its list, a stored shell that is not installed included.
#[test]
fn the_shell_list_keeps_a_shell_that_is_gone() {
    let shells = ["bash".to_owned(), "zsh".to_owned()];
    let values = |stored| {
        shell_choices(&shells, stored)
            .into_iter()
            .map(|option| option.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(values(""), ["", "bash", "zsh"]);
    assert_eq!(values("fish"), ["", "bash", "zsh", "fish"]);
}
