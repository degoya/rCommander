//! Unpacking and testing the archives of a packer plugin (RC-120-40): one call of the plugin for
//! all files of a sequential archive, the password asked for and kept to the job, the folder of
//! an archive's own.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
};

use crate::support::{
    Harness,
    packer::{Fake, PASSWORD, Rec, encode, format},
};
use rc_ops::{
    Backend, ErrorPolicy, ExtractSettings, JobChange, JobKind, JobOptions, JobSpec, JobState,
    Question,
};
use rc_vfs::{ArchiveFormat, ArchiveFs, ArchivePassword, ArchiveSettings, LocalFs, VfsPath};
use secrecy::SecretString;

fn extract(archive: &Path, target: &Path, settings: ExtractSettings) -> JobSpec {
    JobSpec {
        kind: JobKind::Extract {
            archives: vec![VfsPath::local(archive)],
            target: VfsPath::local(target),
            settings,
        },
        options: JobOptions::default(),
    }
}

fn recs() -> Vec<Rec> {
    vec![
        Rec::file("one.txt", b"1"),
        Rec::file("dir/two.log", b"22"),
        Rec::file("dir/three.txt", b"333"),
        Rec::file("four.txt", b"4444"),
    ]
}

#[tokio::test]
async fn a_sequential_archive_is_unpacked_in_one_call() {
    let root = tempfile::tempdir().expect("tempdir");
    let archive = root.path().join("data.tst");
    fs::write(&archive, encode(&recs())).expect("write");
    let harness = Harness::start();
    harness.local();
    let fake = Fake {
        sequential: true,
        ..Fake::default()
    }
    .install(&harness);
    let settings = ExtractSettings {
        own_folder: true,
        mask: "*.txt".to_owned(),
        ..ExtractSettings::default()
    };
    let done = harness.run(extract(&archive, root.path(), settings)).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    // The archive's own folder has the plugin's ending cut.
    let own = root.path().join("data");
    assert_eq!(fs::read(own.join("one.txt")).expect("one"), b"1");
    assert_eq!(fs::read(own.join("dir/three.txt")).expect("three"), b"333");
    assert_eq!(fs::read(own.join("four.txt")).expect("four"), b"4444");
    assert!(!own.join("dir/two.log").exists());
    assert_eq!(*fake.runs.lock().expect("runs"), [[0, 2, 3]]);
    assert_eq!(fake.singles.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn any_other_archive_is_read_entry_by_entry() {
    let root = tempfile::tempdir().expect("tempdir");
    let archive = root.path().join("data.tst");
    fs::write(&archive, encode(&recs())).expect("write");
    let harness = Harness::start();
    harness.local();
    let fake = Fake::default().install(&harness);
    let target = root.path().join("out");
    let done = harness
        .run(extract(&archive, &target, ExtractSettings::default()))
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert_eq!(fs::read(target.join("dir/two.log")).expect("two"), b"22");
    assert!(fake.runs.lock().expect("runs").is_empty());
    assert_eq!(fake.singles.load(Ordering::SeqCst), 4);
}

fn locked() -> Vec<Rec> {
    let mut recs = recs();
    recs.insert(1, Rec::locked("secret.txt", b"hidden"));
    recs
}

/// The password is asked for, again after a wrong one, and shows in no event, snapshot or
/// failure.
#[tokio::test]
async fn an_encrypted_entry_asks_for_the_password() {
    const CANARY: &str = "canary-7b20c4";
    for sequential in [false, true] {
        let root = tempfile::tempdir().expect("tempdir");
        let archive = root.path().join("data.tst");
        fs::write(&archive, encode(&locked())).expect("write");
        let harness = Harness::start();
        harness.local();
        Fake {
            sequential,
            ..Fake::default()
        }
        .install(&harness);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        harness.on_event(move |queue, event| {
            if let JobChange::Question {
                question: Question::Password { wrong, .. },
                ..
            } = &event.change
            {
                seen.lock().expect("seen").push(*wrong);
                let typed = if *wrong { PASSWORD } else { CANARY };
                let password = ArchivePassword::new(SecretString::from(typed));
                let _ = queue.answer_password(event.job, Some(password));
            }
        });
        let target = root.path().join("out");
        let done = harness
            .run(extract(&archive, &target, ExtractSettings::default()))
            .await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
        assert!(done.failures.is_empty(), "{:?}", done.failures);
        assert_eq!(*asked.lock().expect("asked"), [false, true]);
        assert_eq!(fs::read(target.join("secret.txt")).expect("it"), b"hidden");
        assert_eq!(fs::read(target.join("four.txt")).expect("four"), b"4444");
        let shown = format!("{done:?}{:?}", harness.events());
        assert!(!shown.contains(CANARY) && !shown.contains(PASSWORD));
    }
}

/// A job that may not ask (MCP) lists the entry as `password_required`; the others unpack.
#[tokio::test]
async fn a_job_that_may_not_ask_reports_password_required() {
    let root = tempfile::tempdir().expect("tempdir");
    let archive = root.path().join("data.tst");
    fs::write(&archive, encode(&locked())).expect("write");
    let harness = Harness::start();
    harness.local();
    Fake::default().install(&harness);
    let target = root.path().join("out");
    let mut spec = extract(&archive, &target, ExtractSettings::default());
    spec.options.on_error = ErrorPolicy::Skip;
    let done = harness.run(spec).await;
    assert_eq!(done.failures.len(), 1, "{:?}", done.failures);
    assert_eq!(done.failures[0].code, "password_required");
    assert!(!target.join("secret.txt").exists());
    assert_eq!(fs::read(target.join("one.txt")).expect("one"), b"1");
}

/// The archive test reads every entry; an encrypted one needs the password the archive was
/// opened with.
#[tokio::test]
async fn the_archive_test_reads_every_entry() {
    let root = tempfile::tempdir().expect("tempdir");
    let archive = root.path().join("data.tst");
    fs::write(&archive, encode(&locked())).expect("write");
    let kind = ArchiveFormat::Plugin { format: format() };
    for (password, codes) in [
        (None, vec!["password_required"]),
        (Some("no"), vec!["password_wrong"]),
        (Some(PASSWORD), Vec::new()),
    ] {
        let harness = Harness::start();
        let fake = Arc::new(Fake::default());
        let settings = ArchiveSettings {
            plugins: fake.slot(),
            ..ArchiveSettings::default()
        };
        let mut fs = ArchiveFs::new(Arc::new(LocalFs::new()), &archive, kind, settings);
        if let Some(password) = password {
            fs = fs.with_password(ArchivePassword::new(SecretString::from(password)));
        }
        let at = VfsPath::archive(VfsPath::local(&archive), kind, "/");
        harness
            .queue
            .register(at.backend.clone(), Backend::new(Arc::new(fs)));
        let done = harness
            .run(JobSpec {
                kind: JobKind::TestArchive { archive: at },
                options: JobOptions {
                    on_error: ErrorPolicy::Skip,
                    ..JobOptions::default()
                },
            })
            .await;
        assert_eq!(done.state, JobState::Completed);
        let failed: Vec<&str> = done
            .failures
            .iter()
            .map(|failure| failure.code.as_str())
            .collect();
        assert_eq!(failed, codes, "{password:?}");
        // Without a password the encrypted one is not even asked of the plugin.
        assert!(fake.singles.load(Ordering::SeqCst) >= 4);
    }
}
