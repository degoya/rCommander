//! The results window of the virus check (RC-130-64): what it shows of a report, its keys, and
//! that the recycle bin takes nothing by itself and no file that changed since the check.

use std::{path::Path, time::SystemTime};

use iced::{
    Rectangle,
    advanced::widget::{Id, Operation},
};
use rc_engine::{
    Chord, Command, DeleteMode, FoundBy, JobId, ScanCounts, ScanLine, ScanReason, ScanReport,
    ScanResult, ScannerInfo, ScannerTest, ScannerTrial,
};
use rc_vfs::VfsPath;

use super::{
    Ask, Fate, Look, ResultsWindow, ScanMsg, Trial,
    actions::{file_url, look_at},
    known, view, wrap,
};
use crate::{
    app::{
        Effect, Message,
        field_walk::probe::{Screen, first_of, kinds, press_every_stop, press_on, walk_round},
        harness::Harness,
        tools::ToolsMsg,
    },
    theme::{self, focus::Kind},
};

const JOB: JobId = 7;

fn found() -> ScanResult {
    ScanResult::Found {
        name: Some("Eicar-Test".into()),
        by: FoundBy::Scanner,
    }
}

fn line(path: VfsPath, result: ScanResult) -> ScanLine {
    ScanLine {
        path,
        size: 3,
        modified: Some(SystemTime::UNIX_EPOCH),
        result,
    }
}

/// `found` findings, one file not checked and `clear` without a finding, in the report's order.
pub(super) fn report(root: &Path, findings: usize, clear: usize) -> ScanReport {
    let mut lines: Vec<ScanLine> = (0..findings)
        .map(|at| line(VfsPath::local(root.join(format!("bad{at}.exe"))), found()))
        .collect();
    lines.push(line(
        VfsPath::local(root.join("locked.txt")),
        ScanResult::Unchecked {
            reason: ScanReason::Locked,
        },
    ));
    lines.extend((0..clear).map(|at| {
        let path = VfsPath::local(root.join(format!("file{at}.txt")));
        line(path, ScanResult::Clear)
    }));
    ScanReport {
        scanner: Some(ScannerInfo {
            name: "Some Scanner".into(),
            version: None,
            signatures: None,
            limit: 1,
            silent_limits: true,
        }),
        counts: ScanCounts {
            found: findings as u64,
            clear: clear as u64,
            unchecked: 1,
            reasons: Vec::new(),
        },
        lines,
        ..ScanReport::default()
    }
}

async fn opened(root: &Path, report: ScanReport) -> Harness {
    let mut harness = Harness::with_db(root).await;
    let _ = harness.app.show_scan_report(JOB, report);
    harness
}

fn window(harness: &Harness) -> &ResultsWindow {
    harness.app.tools.scan.results.as_ref().expect("the window")
}

/// The keys move, mark and filter; nothing is marked at first, and a mark the filter hides goes.
#[tokio::test]
async fn the_keys_move_mark_and_filter() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = opened(root.path(), report(root.path(), 2, 3)).await;
    assert_eq!(window(&harness).rows(), 6);
    assert!(window(&harness).marked.is_empty(), "nothing by itself");
    harness.press("Space").await;
    harness.press("End").await;
    harness.press("Space").await;
    let marked: Vec<usize> = window(&harness).marked.iter().copied().collect();
    assert_eq!(marked, [0, 5]);
    harness.send(wrap(ScanMsg::HideClear(true))).await;
    assert_eq!(window(&harness).rows(), 3, "findings and not checked");
    assert_eq!(window(&harness).list.cursor(), 2);
    let marked: Vec<usize> = window(&harness).marked.iter().copied().collect();
    assert_eq!(marked, [0], "a hidden mark goes");
    harness.press("Escape").await;
    assert!(harness.app.tools.scan.results.is_none());
}

/// Enter shows the row's file in the panel, by a URL that is this computer's on any panel.
#[tokio::test]
async fn enter_goes_to_the_file() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = opened(root.path(), report(root.path(), 1, 0)).await;
    let chord: Chord = "Enter".parse().expect("a chord");
    let effects = harness.app.apply(Message::Key(chord));
    let [Effect::Dispatch(_, commands)] = &effects[..] else {
        panic!("{} effects", effects.len());
    };
    let [
        Command::Navigate { path, .. },
        Command::SetCursor { target, .. },
    ] = &commands[..]
    else {
        panic!("{commands:?}");
    };
    assert!(path.starts_with("file://"), "{path}");
    assert_eq!(
        *target,
        rc_engine::CursorTarget::Name("bad0.exe".to_owned())
    );
}

#[test]
fn a_url_keeps_the_characters_it_reads_itself() {
    assert_eq!(file_url("/a b/100%#?"), "file:///a b/100%25%23%3F");
    assert_eq!(file_url(r"C:\x"), r"file:///C:\x");
}

/// The question comes first; then only the file that is still the one checked goes, into the
/// recycle bin and by the queue, and the others say on their rows why they stay.
#[tokio::test]
async fn the_recycle_bin_takes_only_what_did_not_change() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = opened(root.path(), report(root.path(), 3, 0)).await;
    let before = harness.app.apply(wrap(ScanMsg::Trash));
    assert!(before.is_empty(), "nothing is marked");
    for at in 0..3 {
        harness.send(wrap(ScanMsg::Mark(at))).await;
    }
    let open = harness.app.tools.scan.results.as_mut().expect("open");
    // Whether a temporary folder has a recycle bin is the system's; here it has.
    open.binless = false;
    let asked = harness.app.apply(wrap(ScanMsg::AskTrash));
    assert!(asked.is_empty());
    assert_eq!(window(&harness).ask, Some(Ask::Trash));
    harness.press("Enter").await;
    assert_eq!(window(&harness).ask, Some(Ask::Trash), "its button alone");
    let looking = harness.app.apply(wrap(ScanMsg::Trash));
    assert!(matches!(looking[..], [Effect::Task(_)]));
    assert!(window(&harness).looking);
    let looks = vec![(0, Look::Same), (1, Look::Changed), (2, Look::Gone)];
    let other = harness.app.apply(wrap(ScanMsg::Looked(8, looks.clone())));
    assert!(other.is_empty(), "another check's rows");
    let effects = harness.app.apply(wrap(ScanMsg::Looked(JOB, looks)));
    let [Effect::Ops(submit)] = &effects[..] else {
        panic!("{} effects", effects.len());
    };
    let Command::OpsDelete(request) = &submit.command else {
        panic!("{:?}", submit.command);
    };
    assert_eq!(request.mode, DeleteMode::Trash);
    assert_eq!(request.sources.len(), 1);
    assert!(request.sources[0].ends_with("bad0.exe"));
    let open = window(&harness);
    assert_eq!(open.fates.get(&1), Some(&Fate::Changed));
    assert_eq!(open.fates.get(&2), Some(&Fate::Gone));
    let marked: Vec<usize> = open.marked.iter().copied().collect();
    assert_eq!(marked, [0], "until its job is done");
}

/// The look before the recycle bin tells a file that is the same, one that changed and one gone.
#[tokio::test]
async fn a_changed_file_is_told_from_the_one_checked() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut lines = Vec::new();
    for name in ["same.txt", "changed.txt", "gone.txt"] {
        let path = root.path().join(name);
        std::fs::write(&path, b"abc").expect("write");
        let modified = std::fs::metadata(&path).and_then(|meta| meta.modified());
        let mut checked = line(VfsPath::local(&path), found());
        checked.modified = modified.ok();
        lines.push((lines.len(), checked));
    }
    std::fs::write(root.path().join("changed.txt"), b"abcd").expect("write");
    std::fs::remove_file(root.path().join("gone.txt")).expect("remove");
    let harness = Harness::headless(root.path()).await;
    let looks = look_at(harness.app.engine().clone(), lines).await;
    assert_eq!(
        looks,
        [(0, Look::Same), (1, Look::Changed), (2, Look::Gone)]
    );
}

/// A file inside an archive has no recycle bin: the button stays off and the window says why.
#[tokio::test]
async fn a_file_in_an_archive_has_no_recycle_bin() {
    let root = tempfile::tempdir().expect("temp dir");
    let outer = VfsPath::local(root.path().join("a.zip"));
    let inside = VfsPath::archive(outer, rc_vfs::ArchiveFormat::Zip, "x.exe");
    let mut report = report(root.path(), 0, 0);
    report.lines.insert(0, line(inside, found()));
    let mut harness = opened(root.path(), report).await;
    harness.press("Space").await;
    assert!(window(&harness).binless);
    assert!(!window(&harness).trash_ready());
    harness.send(wrap(ScanMsg::AskTrash)).await;
    assert_eq!(window(&harness).ask, None);
}

/// Switched off with the results open, the window stays with its actions; only the trial goes.
#[tokio::test]
async fn the_results_stay_when_the_check_is_switched_off() {
    let root = tempfile::tempdir().expect("temp dir");
    known::set_on(true);
    let mut harness = opened(root.path(), report(root.path(), 1, 0)).await;
    let _ = harness.app.apply(wrap(ScanMsg::Enabled(false)));
    let goto = harness.app.apply(wrap(ScanMsg::GoTo));
    assert!(matches!(goto[..], [Effect::Dispatch(..)]));
    harness.send(wrap(ScanMsg::AskSave)).await;
    harness.send(wrap(ScanMsg::SavePath("r.txt".into()))).await;
    let save = harness.app.apply(wrap(ScanMsg::Save));
    assert!(matches!(save[..], [Effect::Task(_)]));
    harness
        .send(wrap(ScanMsg::Saved(Err("already_exists"))))
        .await;
    assert!(matches!(&window(&harness).ask, Some(Ask::Save(path)) if path == "r.txt"));
    assert!(matches!(window(&harness).note, Some((_, true))));
    harness.press("Escape").await;
    assert_eq!(window(&harness).ask, None, "the field first");
    assert!(harness.app.tools.scan.results.is_some());
}

/// Switched off with the results open, a file in them still goes into the recycle bin: it is asked
/// about, looked at again and handed to the queue.
#[tokio::test]
async fn the_recycle_bin_works_after_the_check_was_switched_off() {
    let root = tempfile::tempdir().expect("temp dir");
    known::set_on(true);
    let file = root.path().join("bad0.exe");
    std::fs::write(&file, b"abc").expect("write");
    let mut checked = report(root.path(), 1, 0);
    let modified = std::fs::metadata(&file).and_then(|meta| meta.modified());
    checked.lines[0].modified = modified.ok();
    let bad = checked.lines[0].clone();
    let mut harness = opened(root.path(), checked).await;
    harness.send(wrap(ScanMsg::Enabled(false))).await;
    assert!(!known::on());

    harness.send(wrap(ScanMsg::Mark(0))).await;
    let open = harness.app.tools.scan.results.as_mut().expect("open");
    // Whether a temporary folder has a recycle bin is the system's; here it has.
    open.binless = false;
    harness.send(wrap(ScanMsg::AskTrash)).await;
    assert_eq!(window(&harness).ask, Some(Ask::Trash));
    let looking = harness.app.apply(wrap(ScanMsg::Trash));
    assert!(matches!(looking[..], [Effect::Task(_)]));
    let looks = look_at(harness.app.engine().clone(), vec![(0, bad)]).await;
    assert_eq!(looks, [(0, Look::Same)]);
    let effects = harness.app.apply(wrap(ScanMsg::Looked(JOB, looks)));
    let [Effect::Ops(submit)] = &effects[..] else {
        panic!("{} effects", effects.len());
    };
    let Command::OpsDelete(request) = &submit.command else {
        panic!("{:?}", submit.command);
    };
    assert_eq!(request.mode, DeleteMode::Trash);
    assert_eq!(request.sources.len(), 1);
    assert!(request.sources[0].ends_with("bad0.exe"));
}

/// Every text of the window, in reading order.
struct Texts(Vec<String>);

impl Operation for Texts {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _id: Option<&Id>, _bounds: Rectangle, text: &str) {
        self.0.push(text.to_owned());
    }
}

/// What the window reads now.
async fn read(open: &ResultsWindow) -> String {
    let mut screen = Screen::new(view::overlay(open, theme::tokens(false))).await;
    let mut texts = Texts(Vec::new());
    screen.run(&mut texts);
    texts.0.join("\n")
}

/// Until the scanner was tried the window says so beside the button that tries it, and says so on
/// after the check itself; the button's answer takes its place.
#[tokio::test]
async fn the_window_says_the_scanner_was_not_tried_until_it_was() {
    const UNTRIED: &str = "Scanner not tried.";
    let root = tempfile::tempdir().expect("temp dir");
    known::set_on(true);
    known::set_trial(Trial::Untried);
    let mut harness = opened(root.path(), report(root.path(), 0, 1)).await;
    let said = read(window(&harness)).await;
    assert!(said.contains(UNTRIED), "{said}");
    assert!(said.contains("Test scanner"), "{said}");

    let mut pressed = {
        let overlay = view::overlay(window(&harness), theme::tokens(false));
        let mut screen = Screen::new(overlay).await;
        press_on(
            &mut screen,
            "Test scanner",
            iced::keyboard::key::Named::Enter,
        )
    };
    assert!(
        matches!(pressed[..], [Message::Tools(ToolsMsg::Scan(ScanMsg::Test))]),
        "{pressed:?}"
    );
    assert_eq!(known::trial(), Trial::Untried, "drawing it tries nothing");
    let test = harness.app.apply(pressed.remove(0));
    assert!(matches!(test[..], [Effect::Task(_)]));
    let said = read(window(&harness)).await;
    assert!(said.contains("The scanner is being tried"), "{said}");

    let tested = ScannerTest {
        scanner: None,
        trial: Some(ScannerTrial {
            at: 1_700_000_000,
            detects: true,
        }),
        reason: None,
    };
    harness.send(wrap(ScanMsg::Tested(Ok(tested)))).await;
    let said = read(window(&harness)).await;
    assert!(said.contains("it reports the harmless test file"), "{said}");
    assert!(!said.contains(UNTRIED), "{said}");
}

/// The window's stops in reading order, by keyboard alone; the question adds its two buttons.
#[tokio::test]
async fn the_window_walks_its_ring() {
    let root = tempfile::tempdir().expect("temp dir");
    known::set_on(true);
    let mut open = ResultsWindow::new(JOB, report(root.path(), 1, 1));
    let tokens = theme::tokens(false);
    {
        let mut screen = Screen::new(view::overlay(&open, tokens)).await;
        let stops = walk_round(&mut screen, "virus check results");
        assert_eq!(
            kinds(&stops),
            [
                Some(Kind::Button),
                Some(Kind::Toggle),
                Some(Kind::Choice),
                Some(Kind::Button),
                Some(Kind::Button),
                Some(Kind::Button),
            ],
            "Test, hide, the list, Go to file, Save report, Close: {stops:?}"
        );
        press_every_stop(&mut screen, &stops, "virus check results");
        assert_eq!(first_of(&stops, Kind::Choice), 2);
    }
    open.marked.insert(0);
    open.ask = Some(Ask::Trash);
    crate::app::field_walk::settle_probe::waits(
        view::overlay(&open, tokens),
        "Move to recycle bin",
    )
    .await;
    let mut screen = Screen::new(view::overlay(&open, tokens)).await;
    let yes = press_on(
        &mut screen,
        "Move to recycle bin",
        iced::keyboard::key::Named::Enter,
    );
    assert!(
        matches!(
            yes[..],
            [Message::Tools(crate::app::tools::ToolsMsg::Scan(
                ScanMsg::Trash
            ))]
        ),
        "{yes:?}"
    );
}

/// With 100 000 rows the list makes those in sight, and the filter is a shorter list.
#[test]
fn a_long_list_draws_the_rows_in_sight() {
    let mut open = ResultsWindow::new(JOB, report(Path::new("/x"), 10, 100_000));
    assert_eq!(open.rows(), 100_011);
    let rows = open.rows();
    open.list.set_page(20, rows);
    assert_eq!(open.list.visible(rows).len(), 20);
    open.list.step(isize::MAX, rows);
    assert_eq!(open.list.visible(rows), rows - 20..rows);
    open.hide_clear = true;
    assert_eq!(open.rows(), 11);
}
