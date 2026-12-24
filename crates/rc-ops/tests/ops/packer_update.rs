//! Changing an archive of a packer plugin's format (RC-120-40): entries added, deleted and
//! replaced by the plugin, and the safety frame of every update - the old archive stays byte for
//! byte until the new one was listed again and holds exactly what it should.

use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

use crate::support::{
    Harness,
    flaky::wait_until,
    packer::{Fake, Flaw, Rec, encode, format, stored},
    payload, stamp_now, write,
};
use rc_ops::{
    Answer, Backend, ConflictChoice, ErrorPolicy, JobChange, JobKind, JobOptions, JobSpec,
    JobState, UpdateSettings,
};
use rc_vfs::{ArchiveFormat, BackendId, MemoryFs, Vfs, VfsPath};

fn update(archive: &Path, add: Vec<VfsPath>, under: &str, remove: &[u64]) -> JobSpec {
    with(archive, add, under, remove, UpdateSettings::default())
}

fn with(
    archive: &Path,
    add: Vec<VfsPath>,
    under: &str,
    remove: &[u64],
    settings: UpdateSettings,
) -> JobSpec {
    JobSpec {
        kind: JobKind::ArchiveUpdate {
            archive: VfsPath::local(archive),
            add,
            under: under.to_owned(),
            remove: remove.to_vec(),
            stamp: stamp_now(archive),
            settings,
        },
        options: JobOptions {
            on_error: ErrorPolicy::Cancel,
            ..JobOptions::default()
        },
    }
}

fn old() -> Vec<Rec> {
    vec![
        Rec::file("a.txt", b"alpha"),
        Rec::file("dir/b.txt", b"bravo"),
        Rec::file("dir/b.txt", b"bravo again"),
    ]
}

/// `a.tst` holding [`old`], and the file `new.txt`, in a folder of its own.
struct Bed {
    dir: tempfile::TempDir,
    archive: std::path::PathBuf,
    new: std::path::PathBuf,
    before: Vec<u8>,
    harness: Harness,
}

fn bed(recs: &[Rec]) -> Bed {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.tst");
    let before = encode(recs);
    fs::write(&archive, &before).expect("write");
    let new = dir.path().join("new.txt");
    fs::write(&new, b"newcomer").expect("write");
    let harness = Harness::start();
    harness.local();
    Bed {
        dir,
        archive,
        new,
        before,
        harness,
    }
}

impl Bed {
    /// The archive and the source as they were, and nothing beside them.
    fn untouched(&self, case: &str) {
        assert!(
            fs::read(&self.archive).expect("read") == self.before,
            "{case}"
        );
        assert_eq!(fs::read(&self.new).expect("read"), b"newcomer", "{case}");
        let count = fs::read_dir(self.dir.path()).expect("list").count();
        assert_eq!(count, 2, "{case}: a temporary file is left");
    }

    fn add(&self) -> Vec<VfsPath> {
        vec![VfsPath::local(&self.new)]
    }
}

#[tokio::test]
async fn a_plugin_adds_and_deletes_by_index() {
    let bed = bed(&old());
    Fake::default().install(&bed.harness);
    let done = bed
        .harness
        .run(update(&bed.archive, bed.add(), "/dir", &[]))
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    let mut wanted = old();
    wanted.push(Rec::file("dir/new.txt", b"newcomer"));
    assert_eq!(stored(&bed.archive), wanted);
    // Of two entries with one name the index says which goes.
    let done = bed
        .harness
        .run(update(&bed.archive, Vec::new(), "", &[1]))
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    wanted.remove(1);
    assert_eq!(stored(&bed.archive), wanted);
    assert_eq!(fs::read_dir(bed.dir.path()).expect("list").count(), 2);
}

/// RC-130-19: two deletions chosen in the same listing: the second finds another archive and
/// removes nothing; chosen anew it works.
#[tokio::test]
async fn a_deletion_chosen_before_another_one_ran_removes_nothing() {
    let bed = bed(&old());
    Fake::default().install(&bed.harness);
    let delete = || {
        let mut spec = update(&bed.archive, Vec::new(), "", &[0]);
        spec.options.on_error = ErrorPolicy::Ask;
        spec
    };
    let (first, second) = (delete(), delete());
    let first = bed.harness.queue.submit(first).expect("accepted").id;
    let second = bed.harness.queue.submit(second).expect("accepted").id;
    let done = bed.harness.finish(first).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    let done = bed.harness.finish(second).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    let mut wanted = old();
    wanted.remove(0);
    assert_eq!(stored(&bed.archive), wanted);
    let done = bed.harness.run(delete()).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    wanted.remove(0);
    assert_eq!(stored(&bed.archive), wanted);
}

#[tokio::test]
async fn an_existing_entry_is_replaced() {
    let bed = bed(&old());
    let source = bed.dir.path().join("sub");
    fs::create_dir(&source).expect("mkdir");
    fs::write(source.join("a.txt"), b"the newer alpha").expect("write");
    Fake::default().install(&bed.harness);
    let mut spec = update(
        &bed.archive,
        vec![VfsPath::local(source.join("a.txt"))],
        "",
        &[],
    );
    spec.options.on_conflict = Some(ConflictChoice::Overwrite);
    let done = bed.harness.run(spec).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    let mut wanted = old();
    wanted.remove(0);
    wanted.push(Rec::file("a.txt", b"the newer alpha"));
    assert_eq!(stored(&bed.archive), wanted);
    // a.tst, new.txt, sub: neither temporary file is left.
    assert_eq!(fs::read_dir(bed.dir.path()).expect("list").count(), 3);
}

/// Every flaw a plugin can have, for adding and for deleting, checked with and without reading
/// the contents back: the old archive stays, and so do the files that were to move into it.
#[tokio::test]
async fn a_flawed_plugin_leaves_the_old_archive_whole() {
    for (flaw, code) in [
        (Flaw::Drops, "verify_failed"),
        (Flaw::Shortens, "verify_failed"),
        (Flaw::Adds, "verify_failed"),
        (Flaw::Corrupts, "verify_failed"),
        (Flaw::Fails, "archive_damaged"),
        (Flaw::Panics, "pack_failed"),
        (Flaw::Bloats, "archive_limit"),
    ] {
        for verify in [true, false] {
            if flaw == Flaw::Corrupts && !verify {
                // Contents are read back only with `archive.verify_after_update`.
                continue;
            }
            let bed = bed(&old());
            Fake::with(flaw).install(&bed.harness);
            let moved = UpdateSettings {
                delete_sources: true,
                verify,
                ..UpdateSettings::default()
            };
            let case = format!("{flaw:?}, verify {verify}");
            let adding = with(&bed.archive, bed.add(), "", &[], moved);
            let done = bed.harness.run(adding).await;
            assert_eq!(done.state, JobState::Failed, "{case}: adding");
            assert_eq!(done.failures[0].code, code, "{case}: adding");
            bed.untouched(&case);
            let deleting = with(&bed.archive, Vec::new(), "", &[1], moved);
            let done = bed.harness.run(deleting).await;
            assert_eq!(done.state, JobState::Failed, "{case}: deleting");
            assert_eq!(done.failures[0].code, code, "{case}: deleting");
            bed.untouched(&case);
        }
    }
}

#[tokio::test]
async fn a_move_removes_its_source_once_the_archive_is_replaced() {
    let bed = bed(&old());
    Fake::default().install(&bed.harness);
    let moved = UpdateSettings {
        delete_sources: true,
        ..UpdateSettings::default()
    };
    let done = bed
        .harness
        .run(with(&bed.archive, bed.add(), "", &[], moved))
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert!(!bed.new.exists());
    assert_eq!(stored(&bed.archive).len(), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_leaves_the_old_archive_whole() {
    let bed = bed(&old());
    Fake::with(Flaw::Hangs).install(&bed.harness);
    for (add, remove) in [(bed.add(), Vec::new()), (Vec::new(), vec![0])] {
        let id = bed
            .harness
            .queue
            .submit(update(&bed.archive, add, "", &remove))
            .expect("accepted")
            .id;
        let dir = bed.dir.path().to_path_buf();
        wait_until("the new archive is being written", || {
            fs::read_dir(&dir).expect("list").count() == 3
        })
        .await;
        bed.harness.queue.cancel(id).expect("cancelled");
        let done = bed.harness.finish(id).await;
        assert_eq!(done.state, JobState::Cancelled);
        bed.untouched("cancelled");
    }
}

#[tokio::test]
async fn an_archive_changed_meanwhile_is_left_alone() {
    let bed = bed(&old());
    Fake::default().install(&bed.harness);
    let source = bed.dir.path().join("sub");
    fs::create_dir(&source).expect("mkdir");
    fs::write(source.join("a.txt"), b"newer").expect("write");
    let changed = bed.archive.clone();
    bed.harness.on_event(move |queue, event| {
        if let JobChange::Question { .. } = event.change {
            // Someone touches the archive while the question waits.
            let file = fs::File::options()
                .write(true)
                .open(&changed)
                .expect("open");
            file.set_modified(SystemTime::now() + Duration::from_secs(3600))
                .expect("touch");
            let answer = Answer::Conflict {
                choice: ConflictChoice::Overwrite,
                for_all: false,
            };
            queue.answer(event.job, answer).expect("answered");
        }
    });
    let add = vec![VfsPath::local(source.join("a.txt"))];
    let done = bed.harness.run(update(&bed.archive, add, "", &[])).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    fs::remove_dir_all(&source).expect("removed");
    bed.untouched("changed meanwhile");
}

/// A plugin whose manifest does not name what an update needs: a clear refusal, nothing changed.
#[tokio::test]
async fn a_plugin_without_the_feature_changes_nothing() {
    let bed = bed(&old());
    let mut reads_only = Fake::default();
    reads_only.info.modify = false;
    reads_only.info.delete = false;
    reads_only.install(&bed.harness);
    for (add, remove) in [(bed.add(), Vec::new()), (Vec::new(), vec![0])] {
        let done = bed
            .harness
            .run(update(&bed.archive, add, "", &remove))
            .await;
        assert_eq!(done.state, JobState::Failed);
        assert_eq!(done.failures[0].code, "packer_feature_missing");
        bed.untouched("no feature");
    }
    // Replacing an entry needs both.
    let mut adds_only = Fake::default();
    adds_only.info.delete = false;
    adds_only.install(&bed.harness);
    let source = bed.dir.path().join("sub");
    fs::create_dir(&source).expect("mkdir");
    fs::write(source.join("a.txt"), b"newer").expect("write");
    let add = vec![VfsPath::local(source.join("a.txt"))];
    let mut spec = update(&bed.archive, add, "", &[]);
    spec.options.on_conflict = Some(ConflictChoice::Overwrite);
    let done = bed.harness.run(spec).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "packer_feature_missing");
    fs::remove_dir_all(&source).expect("removed");
    bed.untouched("replacing");
}

#[tokio::test]
async fn an_archive_with_encrypted_entries_is_not_changed() {
    let mut recs = old();
    recs.push(Rec::locked("secret.txt", b"hidden"));
    let bed = bed(&recs);
    Fake::default().install(&bed.harness);
    for (add, remove) in [(bed.add(), Vec::new()), (Vec::new(), vec![0])] {
        let done = bed
            .harness
            .run(update(&bed.archive, add, "", &remove))
            .await;
        assert_eq!(done.state, JobState::Failed);
        assert_eq!(done.failures[0].code, "archive_encrypted");
        bed.untouched("encrypted");
    }
}

/// RC-130-28: kept entries whose contents cannot be compared - a link, a file without a stated size -
/// are counted in one note; the update stands. Nothing is said where nothing was to be compared.
#[tokio::test]
async fn kept_entries_that_cannot_be_compared_are_a_note() {
    let mut recs = old();
    recs.push(Rec::file("to.link", b"a.txt"));
    recs.push(Rec::file("some.raw", b"raw"));
    for (recs, verify, notes) in [(recs.clone(), true, 1), (recs, false, 0), (old(), true, 0)] {
        let bed = bed(&recs);
        Fake::default().install(&bed.harness);
        let settings = UpdateSettings {
            verify,
            ..UpdateSettings::default()
        };
        let spec = with(&bed.archive, bed.add(), "", &[], settings);
        let done = bed.harness.run(spec).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
        assert_eq!(stored(&bed.archive).len(), recs.len() + 1);
        assert_eq!(done.failures.len(), notes, "{:?}", done.failures);
        for note in &done.failures {
            assert_eq!(note.code, "archive_unchecked");
            assert!(note.message.contains(" 2 kept entries"), "{note:?}");
            assert_eq!(note.path, VfsPath::local(&bed.archive));
        }
    }
}

/// RC-130-28: files out of an archive of the same format end the job, without the offer of another
/// try.
#[tokio::test]
async fn files_of_the_same_format_are_refused() {
    let bed = bed(&old());
    Fake::default().install(&bed.harness);
    let from = VfsPath::local(bed.dir.path().join("from.tst"));
    let source = VfsPath::archive(from, ArchiveFormat::Plugin { format: format() }, "/c.txt");
    let files = bed.harness.memory_as(source.backend.clone());
    write(&files, "/c.txt", b"charlie").await;
    let mut spec = update(&bed.archive, vec![source], "", &[]);
    spec.options.on_error = ErrorPolicy::Ask;
    let done = bed.harness.run(spec).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "packer_same_format");
    bed.untouched("the same format");
}

#[tokio::test]
async fn an_index_beyond_the_archive_changes_nothing() {
    let bed = bed(&old());
    Fake::default().install(&bed.harness);
    let done = bed
        .harness
        .run(update(&bed.archive, Vec::new(), "", &[3]))
        .await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    bed.untouched("no such entry");
}

#[tokio::test]
async fn too_little_room_writes_nothing() {
    let bytes = encode(&old());
    let harness = Harness::start();
    let disk = MemoryFs::with_capacity(bytes.len() as u64 + 64 * 1024);
    write(&disk, "/data/a.tst", &bytes).await;
    harness
        .queue
        .register(BackendId::Local, Backend::new(Arc::new(disk.clone())));
    let source = harness.memory(1);
    write(&source, "/big.bin", &payload(256 * 1024, 1)).await;
    Fake::default().install(&harness);
    let add = vec![crate::support::mem(1, "/big.bin")];
    let done = harness
        .run(update(Path::new("/data/a.tst"), add, "", &[]))
        .await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "not_enough_space");
    assert_eq!(disk.list(Path::new("/data")).await.expect("list").len(), 1);
    assert!(crate::support::read(&disk, "/data/a.tst").await == bytes);
}
