//! The archives of an installed packer plugin through the engine (RC-120-40): the file search
//! enters them as it enters a zip, and what a hostile packer says or does while its archive is
//! unpacked leaves nothing behind that is not whole.

use std::{fs, path::Path, time::Duration};

use rc_db::Db;
use rc_ops::{ConflictChoice, ErrorPolicy, ExtractSettings, JobOptions, JobSnapshot, JobState};
use rc_plugin_host::{
    key_fingerprint, sha256_hex,
    test_support::{packer_package, signing_key},
    testbed::{
        TRAP,
        packer::{
            BedEntry, Export, FINISH, PackerBed, WRONG_PASSWORD, extract_each, ok_info,
            open_failure, write_entry,
        },
    },
};
use rc_vfs::{ArchiveFormat, BackendId, VfsPath};
use tempfile::TempDir;

use crate::{
    Command, Engine, Outcome, SearchEvent, SearchHit, SearchQuery,
    search::ContentQuery,
    settings::ASSOCIATIONS_KEY,
    test_support::{self, expect_job},
};

pub(super) const ID: &str = "019d0000-0000-7000-8000-0000000000c1";

/// A folder with `files` and an engine on it that runs the packer `bed` (the format `tst` over
/// `.tst`), installed as a person installs it. The package and the plugin folder `data/` lie
/// beside the files; no test searches for a name in them.
pub(super) async fn installed(files: &[(&str, &str)], bed: &PackerBed) -> (TempDir, Engine) {
    let root = test_support::tree(files);
    let engine = test_support::headless(root.path()).await;
    assert!(engine.attach_db(Db::open_in_memory().await.expect("db")));
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let package = root.path().join("tst.rcplug");
    let key = signing_key(7);
    let bytes = packer_package(ID, "author-v1", &key, &bed.build());
    fs::write(&package, &bytes).expect("write");
    engine
        .dispatch(Command::InstallPlugin {
            path: package.display().to_string(),
            fingerprint: Some(key_fingerprint(&key.verifying_key())),
            digest: sha256_hex(&bytes),
        })
        .await
        .expect("installed");
    (root, engine)
}

/// A packer whose every archive holds `a.txt` and `docs/b.md`, both `hello`.
fn two_files() -> PackerBed {
    PackerBed::new().archive(
        &[
            BedEntry::file("", "a.txt", 5),
            BedEntry::file("docs", "b.md", 5),
        ],
        b"hello",
    )
}

fn in_archives(name: &str) -> SearchQuery {
    SearchQuery {
        name: name.to_owned(),
        archives: true,
        ..SearchQuery::default()
    }
}

/// The hits of `query` and the codes of what it skipped.
async fn found(engine: &Engine, query: &SearchQuery) -> (Vec<SearchHit>, Vec<&'static str>) {
    let mut handle = engine.start_search(None, &[], query).await.expect("start");
    let (mut hits, mut skipped) = (Vec::new(), Vec::new());
    while let Some(event) = handle.next().await {
        match event {
            SearchEvent::Hit(hit) => hits.push(hit),
            SearchEvent::Skipped { code, .. } => skipped.push(code),
            SearchEvent::Finished { cancelled, .. } => assert!(!cancelled),
            SearchEvent::Progress { .. } | SearchEvent::Duplicates(_) => {}
        }
    }
    (hits, skipped)
}

/// `archive!name` of each hit: the archive's file name, and the entry's.
fn shown(hits: &[SearchHit]) -> Vec<String> {
    hits.iter()
        .map(|hit| match &hit.path.backend {
            BackendId::Archive { outer, .. } => {
                let archive = outer.path.file_name().unwrap_or_default();
                format!("{}!{}", archive.to_string_lossy(), hit.entry.name)
            }
            _ => hit.entry.name.clone(),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_search_enters_a_plugins_archives_by_name_and_by_content() {
    let (_root, engine) =
        installed(&[("x.tst", "archive"), ("plain.md", "none")], &two_files()).await;
    let (hits, skipped) = found(&engine, &in_archives("*.md")).await;
    assert_eq!(shown(&hits), ["plain.md", "x.tst!b.md"]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(matches!(
        &hits[1].path.backend,
        BackendId::Archive { format: ArchiveFormat::Plugin { format }, .. }
            if format.as_str() == "tst"
    ));

    let text = |text: &str| SearchQuery {
        content: Some(ContentQuery {
            text: text.to_owned(),
            ..ContentQuery::default()
        }),
        ..in_archives("*.txt;*.md")
    };
    let (hits, _) = found(&engine, &text("hello")).await;
    assert_eq!(shown(&hits), ["x.tst!a.txt", "x.tst!b.md"]);
    let (hits, _) = found(&engine, &text("goodbye")).await;
    assert!(hits.is_empty(), "{hits:?}");

    // Without "search archives" the archive is a file.
    let closed = SearchQuery {
        archives: false,
        ..in_archives("*.md")
    };
    assert_eq!(shown(&found(&engine, &closed).await.0), ["plain.md"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_archives_of_a_disabled_plugin_are_not_opened() {
    let (_root, engine) = installed(&[("x.tst", "archive")], &two_files()).await;
    assert_eq!(
        shown(&found(&engine, &in_archives("*.md")).await.0),
        ["x.tst!b.md"]
    );
    engine
        .dispatch(Command::DisablePlugin { id: ID.to_owned() })
        .await
        .expect("disabled");
    let (hits, skipped) = found(&engine, &in_archives("*.md;*.tst")).await;
    assert_eq!(shown(&hits), ["x.tst"], "a file like any other");
    assert!(skipped.is_empty(), "{skipped:?}");
}

/// The first bytes decide before a plugin's claim: a zip named like the plugin's archives is
/// read by the built-in reader.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_built_in_format_under_the_plugins_name_stays_built_in() {
    let (root, engine) = installed(&[], &two_files()).await;
    let zip =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.zip");
    fs::copy(zip, root.path().join("x.tst")).expect("copy the fixture");
    let (hits, _) = found(&engine, &in_archives("readme.md;b.md")).await;
    assert_eq!(shown(&hits), ["x.tst!readme.md"]);
    assert!(matches!(
        &hits[0].path.backend,
        BackendId::Archive {
            format: ArchiveFormat::Zip,
            ..
        }
    ));
}

/// Nobody is asked for a password and no limit is stretched: the archive is skipped with its
/// code, as a zip is, and the search goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archive_that_wants_a_password_or_passes_a_limit_is_skipped() {
    let files: &[(&str, &str)] = &[("x.tst", "archive"), ("z/last.md", "none")];
    let mut locked = PackerBed::new();
    let code = locked.data(b"tst.password");
    let locked = locked.body(Export::Open, open_failure(WRONG_PASSWORD, code));
    let huge = PackerBed::new().body(Export::Open, ok_info(Some(10_000_000), false, false));
    for (bed, expected) in [(locked, "password_required"), (huge, "archive_limit")] {
        let (_root, engine) = installed(files, &bed).await;
        let (hits, skipped) = found(&engine, &in_archives("*.md")).await;
        assert_eq!(shown(&hits), ["last.md"], "{expected}");
        assert_eq!(skipped, [expected]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_search_in_a_plugins_archives_stops_when_cancelled() {
    // More hits than the channel holds: the walk cannot finish before the cancel.
    let names: Vec<String> = (0..200).map(|n| format!("x{n:03}.tst")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "a")).collect();
    let (_root, engine) = installed(&files, &two_files()).await;
    let query = in_archives("*.txt;*.md;*.tst");
    let mut handle = engine.start_search(None, &[], &query).await.expect("start");
    // The first hit inside an archive: it is being searched.
    while let Some(event) = handle.next().await {
        if matches!(&event, SearchEvent::Hit(hit)
            if matches!(hit.path.backend, BackendId::Archive { .. }))
        {
            break;
        }
    }
    handle.cancel();
    let mut last = None;
    while let Some(event) = handle.next().await {
        last = Some(event);
    }
    assert!(matches!(
        last,
        Some(SearchEvent::Finished {
            cancelled: true,
            ..
        })
    ));
}

/// Unpacks `archive` into `out/`, overwriting, and answers the finished job.
async fn unpack(root: &Path, engine: &Engine, archive: &str) -> JobSnapshot {
    let outcome = engine
        .dispatch(Command::ArchiveExtract {
            panel: None,
            archives: vec![root.join(archive).display().to_string()],
            target: Some(root.join("out").display().to_string()),
            settings: ExtractSettings::default(),
            options: JobOptions {
                on_conflict: Some(ConflictChoice::Overwrite),
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
        })
        .await
        .expect("queued");
    let job = expect_job(outcome);
    tokio::time::timeout(Duration::from_secs(30), engine.ops().wait(job.id))
        .await
        .expect("in time")
        .expect("known")
}

/// The names in `out/`, sorted: a part file would be among them.
fn out(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(root.join("out"))
        .expect("the target folder")
        .map(|entry| {
            let entry = entry.expect("an entry");
            entry.file_name().to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

/// A packer of one file `a.txt` stating `size` bytes, whose `extract` writes `hello` and traps.
fn crashing(size: u64) -> PackerBed {
    let mut bed = PackerBed::new();
    let hello = bed.data(b"hello");
    bed.archive(&[BedEntry::file("", "a.txt", size)], b"").body(
        Export::Extract,
        extract_each(&format!("{}\n{TRAP}", write_entry(0, hello))),
    )
}

/// A crash in the middle of an entry, and one after its last byte: no file, no part file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_while_unpacking_leaves_no_partial_file() {
    for size in [9, 5] {
        let files = [("x.tst", "archive"), ("out/", "")];
        let (root, engine) = installed(&files, &crashing(size)).await;
        let job = unpack(root.path(), &engine, "x.tst").await;
        assert_eq!(job.failures.len(), 1, "{size}: {job:?}");
        assert!(
            out(root.path()).is_empty(),
            "{size}: {:?}",
            out(root.path())
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_while_unpacking_keeps_the_file_it_was_to_replace() {
    let files = [("x.tst", "archive"), ("out/a.txt", "the old one")];
    let (root, engine) = installed(&files, &crashing(9)).await;
    let job = unpack(root.path(), &engine, "x.tst").await;
    assert_eq!(job.failures.len(), 1, "{job:?}");
    assert_eq!(out(root.path()), ["a.txt"]);
    let kept = fs::read_to_string(root.path().join("out").join("a.txt")).expect("read");
    assert_eq!(kept, "the old one");
}

/// Device names, an NTFS stream and a name Windows would shorten: renamed by the archive
/// backend on Windows, refused by the job elsewhere - never written as they came.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn names_windows_reserves_never_reach_the_disk() {
    let mut bed = PackerBed::new();
    let hello = bed.data(b"hello");
    let entries = ["ok.txt", "con", "aux.txt", "file.txt:stream", "name."]
        .map(|name| BedEntry::file("", name, 5));
    let bed = bed.archive(&entries, b"").body(
        Export::Extract,
        extract_each(&format!("{}\n{FINISH}", write_entry(0, hello))),
    );
    let (root, engine) = installed(&[("x.tst", "archive"), ("out/", "")], &bed).await;
    let job = unpack(root.path(), &engine, "x.tst").await;
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    if cfg!(windows) {
        assert_eq!(
            out(root.path()),
            ["_aux.txt", "_con", "file.txt_stream", "name_", "ok.txt"]
        );
        return;
    }
    assert_eq!(out(root.path()), ["ok.txt"]);
    let codes: Vec<&str> = job
        .failures
        .iter()
        .map(|failed| failed.code.as_str())
        .collect();
    assert_eq!(codes, ["unsafe_entry"; 4]);
}

async fn associate(engine: &Engine, text: &str) {
    engine
        .set_protected_setting(ASSOCIATIONS_KEY, &serde_json::json!(text))
        .await
        .expect("stored");
}

/// Whether each way to a plugin's archive takes `name` for one, all of them the same: Enter, a
/// typed path, unpacking and the search in archives.
async fn opens_everywhere(root: &Path, engine: &Engine, name: &str) -> bool {
    let shows = |outcome: Outcome| match outcome {
        Outcome::Panel(panel) => matches!(panel.path.backend, BackendId::Archive { .. }),
        other => panic!("a panel, got {other:?}"),
    };
    let entered = engine
        .dispatch(Command::OpenFile {
            panel: None,
            path: Some(root.join(name).display().to_string()),
        })
        .await;
    let entered = shows(entered.expect("opened, by the system or in the panel"));
    if entered {
        let back = Command::Navigate {
            panel: None,
            path: "..".to_owned(),
        };
        engine.dispatch(back).await.expect("back");
    }

    let file = VfsPath::local(root.join(name));
    let typed = engine.archive_root(&file).await.expect("read").is_some();
    assert_eq!(typed, entered, "{name}: a typed path as Enter");

    let done = unpack(root, engine, name).await;
    assert_eq!(done.failures.is_empty(), entered, "{name}: {done:?}");
    if !entered {
        assert_eq!(done.failures[0].code, "not_an_archive");
    }

    let (hits, _) = found(engine, &in_archives("b.md")).await;
    let inside = format!("{name}!b.md");
    assert_eq!(shown(&hits).contains(&inside), entered, "{name}: search");
    entered
}

/// Acceptance (RC-130-06): an extension is taken from the packer that claims it and given back,
/// and another one is given to it; the panel, unpacking and the search follow at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_associations_decide_which_archives_a_packer_opens() {
    let files = [
        ("x.tst", "archive"),
        ("y.dat", "archive"),
        ("z.zip", "no"),
        ("out/", ""),
    ];
    let (root, engine) = installed(&files, &two_files()).await;
    let root = root.path();
    assert!(opens_everywhere(root, &engine, "x.tst").await);
    assert!(!opens_everywhere(root, &engine, "y.dat").await);

    associate(&engine, "tst=no-packer").await;
    assert!(!opens_everywhere(root, &engine, "x.tst").await);

    associate(&engine, &format!("dat={ID} zip={ID}")).await;
    assert!(opens_everywhere(root, &engine, "x.tst").await);
    assert!(opens_everywhere(root, &engine, "y.dat").await);
    // An extension of a built-in format is nobody's to give.
    assert!(!opens_everywhere(root, &engine, "z.zip").await);

    // A viewer's id, as stored before, says nothing about the packers.
    associate(&engine, "tst=019d0000-0000-7000-8000-0000000000a1").await;
    assert!(opens_everywhere(root, &engine, "x.tst").await);
    associate(&engine, "").await;
    assert!(opens_everywhere(root, &engine, "x.tst").await);
}
