//! The compare tool presets through `compare.by_content` (`compare.external_preset`).

use super::*;

fn request(root: &TempDir) -> ByContentRequest {
    ByContentRequest {
        left: Some(file(root, "left")),
        right: Some(file(root, "right")),
    }
}

fn both(root: &TempDir) -> Vec<String> {
    ["left", "right"]
        .iter()
        .map(|side| file(root, side).path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn only_a_person_picks_the_preset() {
    assert!(is_protected(COMPARE_PRESET_KEY));
}

#[tokio::test]
async fn each_preset_starts_its_program_with_the_two_files() {
    for (preset, program) in [
        ("file_merge", "/usr/bin/opendiff"),
        ("kaleidoscope", "/usr/local/bin/ksdiff"),
        ("beyond_compare", "/usr/local/bin/bcomp"),
        (
            "araxis_merge",
            "/Applications/Araxis Merge.app/Contents/Utilities/compare",
        ),
    ] {
        let (root, engine) = trees().await;
        install(program);
        set_preset(&engine, preset).await;
        let mut events = engine.subscribe();
        engine
            .dispatch(Command::CompareByContent(request(&root)))
            .await
            .expect("started");
        assert_eq!(started_with(program), Some(both(&root)), "{preset}");
        assert_eq!(
            events.try_recv().expect("an event"),
            EngineEvent::CompareToolStarted { copies: false },
            "{preset}: no diff window"
        );
    }
}

#[tokio::test]
async fn a_tool_of_another_system_is_not_found_and_stays_stored() {
    let (root, engine) = trees().await;
    let winmerge = Path::new("pf").join("WinMerge").join("WinMergeU.exe");
    install(winmerge.to_str().expect("text"));
    set_preset(&engine, "winmerge").await;
    let compare = || engine.dispatch(Command::CompareByContent(request(&root)));
    let error = compare().await.expect_err("no WinMerge on macOS");
    assert_eq!(error.code(), "compare_tool_not_found");
    PLATFORM.with(|platform| platform.set(Platform::Windows));
    compare().await.expect("started");
    let mut expected = vec!["/e".to_owned(), "/u".to_owned()];
    expected.extend(both(&root));
    assert_eq!(
        started_with(winmerge.to_str().expect("text")),
        Some(expected)
    );
}

#[tokio::test]
async fn a_preset_wins_over_the_program_and_custom_keeps_it() {
    let (root, engine) = trees().await;
    let own = tool("own-compare");
    set_tool(&engine, &own, Some(r#"-x "%1" "%2""#)).await;
    install("/usr/bin/opendiff");
    set_preset(&engine, "custom").await;
    engine
        .dispatch(Command::CompareByContent(request(&root)))
        .await
        .expect("started");
    let mut custom = vec!["-x".to_owned()];
    custom.extend(both(&root));
    assert_eq!(started_with(&own), Some(custom), "custom is as before");
    set_preset(&engine, "file_merge").await;
    engine
        .dispatch(Command::CompareByContent(request(&root)))
        .await
        .expect("started");
    assert_eq!(started_with("/usr/bin/opendiff"), Some(both(&root)));
}

#[tokio::test]
async fn a_preset_whose_tool_is_missing_is_an_error_not_a_fallback() {
    let (root, engine) = trees().await;
    let own = tool("fallback-compare");
    set_tool(&engine, &own, None).await;
    set_preset(&engine, "kaleidoscope").await;
    let mut events = engine.subscribe();
    let error = engine
        .dispatch(Command::CompareByContent(request(&root)))
        .await
        .expect_err("not installed");
    assert_eq!(error.code(), "compare_tool_not_found");
    let text = error.to_string();
    assert!(text.contains("Kaleidoscope"), "{text}");
    assert!(text.contains("compare.external_preset"), "{text}");
    assert_eq!(started_with(&own), None, "no fallback to the program");
    assert!(events.try_recv().is_err(), "no diff window either");
}

#[tokio::test]
async fn a_preset_hands_a_dash_name_and_a_name_with_spaces_as_one_safe_argument() {
    let root = test_support::tree(&[("my left.txt", "a\n"), ("right.txt", "b\n")]);
    let engine = test_support::open(root.path(), root.path()).await;
    assert!(engine.attach_db(rc_db::Db::open_in_memory().await.expect("db")));
    install("/usr/bin/opendiff");
    set_preset(&engine, "file_merge").await;
    let spaced = root.path().join("my left.txt");
    let dash = VfsPath::local(PathBuf::from("-r.txt"));
    let request = ByContentRequest {
        left: Some(VfsPath::local(spaced.clone())),
        right: Some(dash),
    };
    engine
        .dispatch(Command::CompareByContent(request))
        .await
        .expect("started");
    assert_eq!(
        started_with("/usr/bin/opendiff"),
        Some(vec![
            spaced.to_string_lossy().into_owned(),
            "./-r.txt".into()
        ])
    );
}

/// An archive beside a local file: the archive entry and the local file to compare.
async fn archive_and_file(entry: &str) -> (TempDir, Engine, ByContentRequest) {
    let (root, engine) = crate::archives::tests::engine_beside("tree.zip").await;
    assert!(engine.attach_db(rc_db::Db::open_in_memory().await.expect("db")));
    fs::write(root.path().join("mine.txt"), "mine\n").expect("write");
    for command in [
        Command::SetCursor {
            panel: None,
            target: crate::CursorTarget::Name("tree.zip".into()),
        },
        Command::OpenFile {
            panel: None,
            path: None,
        },
    ] {
        engine.dispatch(command).await.expect("opened");
    }
    let inside = engine.panel(PanelId::Left).path.join(entry);
    let request = ByContentRequest {
        left: Some(inside),
        right: Some(VfsPath::local(root.path().join("mine.txt"))),
    };
    (root, engine, request)
}

#[tokio::test]
async fn a_preset_with_a_file_in_an_archive_reports_the_copies() {
    let (_root, engine, request) = archive_and_file("hello.txt").await;
    install("/usr/local/bin/ksdiff");
    set_preset(&engine, "kaleidoscope").await;
    let mut events = engine.subscribe();
    engine
        .dispatch(Command::CompareByContent(request))
        .await
        .expect("started");
    let arguments = started_with("/usr/local/bin/ksdiff").expect("started");
    assert_eq!(fs::read(&arguments[0]).expect("read"), b"hello archive\n");
    assert_eq!(
        events.try_recv().expect("an event"),
        EngineEvent::CompareToolStarted { copies: true }
    );
    if let Some(dir) = Path::new(&arguments[0]).parent() {
        let _ = fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn the_tool_is_looked_for_before_any_file_is_fetched() {
    // An entry the archive lacks: fetching it first would fail with another error.
    let (_root, engine, request) = archive_and_file("no-such-entry.txt").await;
    set_preset(&engine, "beyond_compare").await;
    let error = engine
        .dispatch(Command::CompareByContent(request.clone()))
        .await
        .expect_err("no tool");
    assert_eq!(error.code(), "compare_tool_not_found");
    install("/usr/local/bin/bcomp");
    let error = engine
        .dispatch(Command::CompareByContent(request))
        .await
        .expect_err("no entry");
    assert_ne!(error.code(), "compare_tool_not_found", "the fetch ran now");
}

#[tokio::test]
async fn no_disk_is_probed_before_a_compare_starts() {
    let (root, engine) = trees().await;
    PROBES.with(|probes| probes.set(0));
    set_preset(&engine, "araxis_merge").await;
    assert_eq!(
        PROBES.with(Cell::get),
        0,
        "choosing a preset probes nothing"
    );
    let _ = engine
        .dispatch(Command::CompareByContent(request(&root)))
        .await
        .expect_err("not installed");
    assert!(PROBES.with(Cell::get) > 0, "the compare looked for it");
}
