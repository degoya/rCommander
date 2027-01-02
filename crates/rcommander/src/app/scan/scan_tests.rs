//! The virus check's ways in (RC-130-64): nothing of it is offered while it is off, every way
//! starts the same check while it is on, and the words it uses.

use std::path::Path;

use rc_engine::{
    Chord, Command, FoundBy, Keymap, PanelId, ScanLine, ScanReason, ScanResult, ScanVolume,
    ScannerInfo, ScannerTest, ScannerTrial, Signatures,
};
use rc_vfs::{BackendId, VfsPath};
use rcubes::palette::Event;

use super::{
    Fate, ScanMsg, StartDialog, Trial, known, start::outermost, start_view, texts, volume_view,
    wrap,
};
use crate::{
    app::{
        Effect, Message,
        context_menu::{Choice, ContextMessage},
        field_walk::probe::{Screen, kinds, press_every_stop, walk_round},
        harness::Harness,
        palette::{Action, PaletteMsg, entries, menu_bar::MenuBarMsg, reach},
    },
    locale::Lang,
    theme::{self, focus::Kind},
};

const CATALOGUES: [&str; 4] = [
    include_str!("../../../locales/en.json"),
    include_str!("../../../locales/de.json"),
    include_str!("../../../locales/fr.json"),
    include_str!("../../../locales/es.json"),
];

fn chord(text: &str) -> Chord {
    text.parse().expect("a chord")
}

/// One file of this computer under the left panel's cursor.
async fn on_a_file(root: &Path, name: &str) -> Harness {
    std::fs::write(root.join(name), b"abc").expect("write");
    let mut harness = Harness::with_db(root).await;
    let cursor = rc_engine::CursorTarget::Name(name.to_owned());
    let command = Command::SetCursor {
        panel: Some(PanelId::Left),
        target: cursor,
    };
    harness.app.engine().dispatch(command).await.expect("runs");
    harness.settle().await;
    harness
}

/// The check the effects hand to the queue: whether it looks into archives.
fn started(effects: &[Effect]) -> Option<bool> {
    match effects {
        [Effect::Ops(submit)] => match &submit.command {
            Command::ScanFiles {
                panel: Some(PanelId::Left),
                paths,
                archives,
            } if paths.is_empty() => Some(*archives),
            _ => None,
        },
        _ => None,
    }
}

fn offered(keymap: &Keymap) -> usize {
    entries(keymap, &reach::standard(), false)
        .iter()
        .filter(|entry| entry.name == rc_engine::SCAN_ROW)
        .count()
}

/// Off as delivered: no row in the palette, the menus and the right click, and the switch brings
/// and takes them without a restart. A key of its own makes no second row.
#[tokio::test]
async fn the_entries_come_and_go_with_the_switch() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = on_a_file(root.path(), "a.txt").await;
    let clicked = |harness: &Harness| {
        let menu = harness.app.context_menu.as_ref().expect("a menu");
        menu.items.iter().any(|item| item.choice == Choice::Scan)
    };
    let mut keyed = Keymap::standard();
    keyed
        .assign(chord("Ctrl+Alt+V"), rc_engine::SCAN_ROW)
        .expect("a free key");
    for on in [false, true, false] {
        let _ = harness.app.apply(wrap(ScanMsg::Enabled(on)));
        assert_eq!(offered(&Keymap::standard()), usize::from(on));
        assert_eq!(offered(&keyed), usize::from(on), "with a key of its own");
        // Row 0 is the parent folder's where the panel has one.
        let row = usize::from(harness.app.pane(PanelId::Left).has_parent_row());
        let _ = harness.app.apply(Message::ContextMenu(ContextMessage::Row(
            PanelId::Left,
            row,
        )));
        assert_eq!(clicked(&harness), on);
        harness.app.context_menu = None;
    }
}

/// The menu, the right click, the palette, a key and a button start the same check.
#[tokio::test]
async fn every_way_in_starts_the_same_check() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = on_a_file(root.path(), "a.txt").await;
    harness
        .app
        .keymap
        .assign(chord("Ctrl+Alt+V"), rc_engine::SCAN_ROW)
        .expect("a free key");
    known::set_on(true);
    let app = &mut harness.app;
    let menu = MenuBarMsg::Chosen(rc_engine::SCAN_ROW.to_owned());
    let from_menu = app.apply(Message::Palette(PaletteMsg::MenuBar(menu)));
    assert_eq!(started(&from_menu), Some(false), "the menu");
    let _ = app.apply(Message::ContextMenu(ContextMessage::Row(PanelId::Left, 1)));
    let picked = app.apply(Message::ContextMenu(ContextMessage::Pick(
        PanelId::Left,
        Choice::Scan,
    )));
    assert_eq!(started(&picked), Some(false), "the right click");
    let key = app.apply(Message::Key(chord("Ctrl+Alt+V")));
    assert_eq!(started(&key), Some(false), "a key");
    let button = app.window_row(rc_engine::SCAN_ROW);
    assert_eq!(started(&button), Some(false), "a button or an own command");
    harness.app.keymap = Keymap::standard();
    harness.press("Ctrl+Shift+P").await;
    let palette = harness.app.palette.as_ref().expect("open");
    let at = (0..palette.shown.len())
        .find(|at| {
            matches!(palette.action(*at), Some(Action::Run(command))
                if matches!(*command, Command::ScanFiles { .. }))
        })
        .expect("a row");
    let run = harness
        .app
        .apply(Message::Palette(PaletteMsg::Find(Event::Pick(at))));
    assert_eq!(started(&run), Some(false), "the palette");
}

/// A key or a button from before starts nothing while the check is off: the line says where the
/// switch is, and the key stays.
#[tokio::test]
async fn a_key_while_off_names_the_switch() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = on_a_file(root.path(), "a.txt").await;
    harness
        .app
        .keymap
        .assign(chord("Ctrl+Alt+V"), rc_engine::SCAN_ROW)
        .expect("a free key");
    assert!(!known::on(), "off as delivered");
    for by_key in [true, false] {
        harness.app.info = None;
        let effects = if by_key {
            harness.app.apply(Message::Key(chord("Ctrl+Alt+V")))
        } else {
            harness.app.window_row(rc_engine::SCAN_ROW)
        };
        assert!(effects.is_empty(), "no job");
        let line = harness.app.info.clone().expect("a line");
        assert!(line.contains("Settings, Programs, Virus check"), "{line}");
    }
    let key = harness.app.keymap.key_of(rc_engine::SCAN_ROW);
    assert_eq!(key, Some(&chord("Ctrl+Alt+V")));
}

/// An archive file asks whether its files are checked one by one: off at first, Escape starts
/// nothing, Enter starts with what is chosen.
#[tokio::test]
async fn an_archive_file_asks_first() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = on_a_file(root.path(), "a.zip").await;
    known::set_on(true);
    assert!(harness.app.start_scan(PanelId::Left).is_empty());
    let open = StartDialog {
        panel: PanelId::Left,
        place: None,
        archives: Some(false),
        folders: harness.app.folders(PanelId::Left, false),
        error: None,
    };
    assert_eq!(harness.app.tools.scan.start, Some(open));
    let escaped = harness.app.apply(Message::Key(chord("Escape")));
    assert!(escaped.is_empty() && harness.app.tools.scan.start.is_none());
    let _ = harness.app.start_scan(PanelId::Left);
    let _ = harness.app.apply(wrap(ScanMsg::Archives(true)));
    let entered = harness.app.apply(Message::Key(chord("Enter")));
    assert_eq!(started(&entered), Some(true));
    // Switched off, an open question goes with the line a key gets.
    let _ = harness.app.start_scan(PanelId::Left);
    let _ = harness.app.apply(wrap(ScanMsg::Enabled(false)));
    assert!(harness.app.tools.scan.start.is_none());
    assert!(harness.app.info.is_some());
}

/// The files are the panel's: once it shows another folder, nothing there is checked.
#[tokio::test]
async fn the_start_dialog_checks_nothing_in_another_folder() {
    let root = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(root.path().join("sub")).expect("mkdir");
    let mut harness = on_a_file(root.path(), "a.zip").await;
    known::set_on(true);
    let _ = harness.app.start_scan(PanelId::Left);
    let navigate = Command::Navigate {
        panel: Some(PanelId::Left),
        path: "sub".into(),
    };
    let engine = harness.app.engine().clone();
    engine.dispatch(navigate).await.expect("navigated");
    harness.settle().await;
    assert!(harness.app.apply(Message::Key(chord("Enter"))).is_empty());
    let open = harness.app.tools.scan.start.as_ref().expect("still open");
    assert_eq!(open.error, Some("folder_changed"));
}

#[tokio::test]
async fn the_start_dialog_walks_its_ring() {
    let dialog = StartDialog {
        panel: PanelId::Left,
        place: Some("sftp://server/folder".into()),
        archives: Some(false),
        folders: Vec::new(),
        error: None,
    };
    let mut screen = Screen::new(start_view::overlay(&dialog, theme::tokens(false))).await;
    let stops = walk_round(&mut screen, "virus check question");
    assert_eq!(
        kinds(&stops),
        [Some(Kind::Toggle), Some(Kind::Button), Some(Kind::Button)],
        "archives, Check, Cancel: {stops:?}"
    );
    press_every_stop(&mut screen, &stops, "virus check question");
}

#[test]
fn an_archive_lies_where_its_file_lies() {
    let file = VfsPath::local("/tmp/a.zip");
    let inside = VfsPath::archive(file, rc_vfs::ArchiveFormat::Zip, "x.txt");
    assert_eq!(outermost(&inside), &BackendId::Local);
}

/// Only a press starts a trial, and one of a scanner that changed meanwhile is dropped.
#[tokio::test]
async fn the_scanner_is_tried_by_its_button_alone() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = on_a_file(root.path(), "a.txt").await;
    let _ = harness.app.apply(wrap(ScanMsg::Test));
    assert_eq!(known::trial(), Trial::Untried, "not while it is off");
    let _ = harness.app.apply(wrap(ScanMsg::Enabled(true)));
    let _ = harness.app.start_scan(PanelId::Left);
    assert_eq!(known::trial(), Trial::Untried, "nothing tries it unasked");
    let test = harness.app.apply(wrap(ScanMsg::Test));
    assert!(matches!(test[..], [Effect::Task(_)]));
    assert_eq!(known::trial(), Trial::Running);
    assert!(harness.app.apply(wrap(ScanMsg::Test)).is_empty(), "once");
    let answer = ScannerTest {
        scanner: None,
        trial: Some(ScannerTrial {
            at: 1_700_000_000,
            detects: true,
        }),
        reason: None,
    };
    let _ = harness
        .app
        .setting_changed(rc_engine::settings::SCAN_CLAMD_ADDRESS_KEY);
    let _ = harness.app.apply(wrap(ScanMsg::Tested(Ok(answer.clone()))));
    assert_eq!(known::trial(), Trial::Untried, "of another scanner");
    let _ = harness.app.apply(wrap(ScanMsg::Test));
    let _ = harness.app.apply(wrap(ScanMsg::Tested(Ok(answer.clone()))));
    assert_eq!(known::trial(), Trial::Done(answer));
}

/// Every reason, source and state has words of its own.
#[test]
fn every_state_has_its_words() {
    let mut said: Vec<String> = ScanReason::ALL
        .into_iter()
        .map(|reason| texts::detail(&ScanResult::Unchecked { reason }))
        .collect();
    for by in [
        FoundBy::Scanner,
        FoundBy::Policy,
        FoundBy::ReadBlocked,
        FoundBy::Removed,
    ] {
        said.push(texts::detail(&ScanResult::Found { name: None, by }));
    }
    for fate in [
        Fate::Trashed,
        Fate::Changed,
        Fate::Gone,
        Fate::Failed("why".into()),
    ] {
        said.push(texts::fate(&fate));
    }
    let trial = |detects| {
        Trial::Done(ScannerTest {
            scanner: None,
            trial: Some(ScannerTrial { at: 0, detects }),
            reason: None,
        })
    };
    let refused = Trial::Done(ScannerTest {
        scanner: None,
        trial: None,
        reason: Some(ScanReason::NoScanner),
    });
    for stand in [
        Trial::Untried,
        Trial::Running,
        trial(true),
        trial(false),
        refused,
    ] {
        said.push(texts::trial(&stand).0);
    }
    for (at, text) in said.iter().enumerate() {
        assert!(!text.trim().is_empty());
        assert!(!text.contains("scan."), "a key, no words: {text}");
        assert!(!said[at + 1..].contains(text), "{text} twice");
    }
    let named = ScanResult::Found {
        name: Some("Win.Test.X".into()),
        by: FoundBy::Scanner,
    };
    assert_eq!(texts::detail(&named), "Win.Test.X");
}

/// The question before a check loads files says how many and how much, and each thing it does not
/// know; a line at an archive's root says it stands for entries no listing shows.
#[test]
fn the_volume_and_the_unlisted_entries_are_said_in_words() {
    let mut volume = ScanVolume {
        place: VfsPath::local("/pub"),
        files: 2,
        bytes: 5 * 1024 * 1024,
        unsized_files: 0,
        limit: 100 * 1024 * 1024,
        archives: false,
        larger_files: 0,
        larger_bytes: 0,
    };
    let plain = volume_view::sentences(&volume);
    assert_eq!(plain.len(), 1);
    assert!(plain[0].contains("2 files") && plain[0].contains("MiB"));
    volume.unsized_files = 1;
    volume.larger_files = 1;
    volume.archives = true;
    assert_eq!(volume_view::sentences(&volume).len(), 4);

    let outer = VfsPath::local("/tmp/a.zip");
    let mut line = ScanLine {
        path: VfsPath::archive(outer, rc_vfs::ArchiveFormat::Zip, "/"),
        size: 0,
        modified: None,
        result: ScanResult::Unchecked {
            reason: ScanReason::Unreadable,
        },
    };
    assert!(texts::line(&line).contains("no listing shows"));
    line.path.path = "/x.txt".into();
    assert_eq!(texts::line(&line), texts::detail(&line.result));
}

/// The words of each reason, result and state are there in every language, each its own.
#[test]
fn every_language_has_words_for_every_state() {
    for catalogue in CATALOGUES {
        let texts: std::collections::HashMap<String, String> =
            serde_json::from_str(catalogue).expect("reads");
        for prefix in [
            "scan.reason.",
            "scan.result.",
            "scan.found.",
            "scan.fate.",
            "scan.trial.",
        ] {
            let mut words: Vec<&String> = texts
                .iter()
                .filter(|(key, _)| key.starts_with(prefix))
                .map(|(_, text)| text)
                .collect();
            if prefix == "scan.reason." {
                assert_eq!(words.len(), ScanReason::ALL.len());
            }
            let all = words.len();
            words.sort();
            words.dedup();
            assert!(all > 0 && words.len() == all, "{prefix}: a text twice");
            assert!(words.iter().all(|text| !text.trim().is_empty()));
        }
    }
}

/// The scanner stands by the name it gives, with old signatures called old.
#[test]
fn the_scanner_is_named_as_it_names_itself() {
    let now = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let mut info = ScannerInfo {
        name: "Some Scanner".into(),
        version: Some("1.2".into()),
        signatures: Some(Signatures {
            number: "27100".into(),
            built: Some(1_700_000_000 - 3600),
        }),
        limit: 1,
        silent_limits: true,
    };
    let fresh = texts::scanner(Some(&info), now);
    assert_eq!(fresh.len(), 1);
    assert!(fresh[0].contains("Some Scanner 1.2") && fresh[0].contains("27100"));
    info.signatures = Some(Signatures {
        number: "26000".into(),
        built: Some(1_700_000_000 - 30 * 86_400),
    });
    assert_eq!(texts::scanner(Some(&info), now).len(), 2, "old");
    assert_eq!(texts::scanner(None, now).len(), 1);
}

/// No text of the check calls a file clean or safe, in no language; and a scanner is named by
/// what it says of itself, never as ClamAV, which Windows does not ask.
#[test]
fn no_text_promises_more_than_the_scanner_said() {
    const PROMISES: [&[&str]; 4] = [
        &["clean", "safe", "virus-free", "virus free"],
        &["sauber", "sicher", "virenfrei", "keine viren"],
        &["propre", "sain", "s\u{fb}r", "sans virus"],
        &["limpio", "segur", "sin virus"],
    ];
    for (catalogue, promises) in CATALOGUES.into_iter().zip(PROMISES) {
        let texts: std::collections::HashMap<String, String> =
            serde_json::from_str(catalogue).expect("reads");
        for (key, text) in texts.iter().filter(|(key, _)| key.starts_with("scan.")) {
            let text = text.to_lowercase();
            for word in promises {
                assert!(!text.contains(word), "{key}: {word}");
            }
            assert!(!text.contains("clamav"), "{key} names a scanner itself");
        }
    }
}

/// The settings' search finds the switch in every language by the words a person looks for, and
/// the switch names the entry it adds.
#[test]
fn the_switch_is_found_in_every_language() {
    let words: [&[&str]; 4] = [
        &["virus", "virus protection", "clamav", "scanner"],
        &["virus", "viren", "virenschutz", "clamav"],
        &["virus", "antivirus", "clamav"],
        &["virus", "antivirus", "clamav"],
    ];
    let langs = [Lang::En, Lang::De, Lang::Fr, Lang::Es];
    for ((lang, words), catalogue) in langs.into_iter().zip(words).zip(CATALOGUES) {
        let texts: std::collections::HashMap<String, String> =
            serde_json::from_str(catalogue).expect("reads");
        let name = texts["setting.scan.enabled"].replace('&', "");
        let help = &texts["setting.scan.enabled.help"];
        let all = format!("{name} {help}").to_lowercase();
        for word in words {
            assert!(all.contains(word), "{lang:?}: {word}");
        }
        assert!(help.contains(&texts["keys.scan.files"]), "{lang:?}");
        let tab = &texts["settings.tab.virus_check"];
        assert!(texts["scan.off"].contains(tab.as_str()), "{lang:?}");
        assert!(texts["scan.off"].contains(&texts["settings.page.programs"]));
        assert!(texts["error.scan_off"].contains(tab.as_str()), "{lang:?}");
    }
}
