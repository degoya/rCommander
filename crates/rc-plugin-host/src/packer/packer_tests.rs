//! The packer kind (RC-120-40): a packer lists an archive in batches, extracts the entries asked
//! for into the sinks the caller opens, packs and deletes when its manifest says so, and is
//! refused where its manifest asks for what the kind is not. What a hostile one tries is in
//! `hostile_tests.rs`.

use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

use async_trait::async_trait;
use rc_plugin_api::packer::{DEFAULT_LEVEL, EntryKind, PackEntry, PackOptions, PackerFeature};
use rc_plugin_types::{Failure, FailureKind};

use super::{
    DeleteRequest, EntrySinks, PackRequest, PackSources, PackerOptions, PackerPlugin, PackerSession,
};
use crate::{
    BytesSource, MemorySink, SinkWriter, SourceReader,
    failure::codes,
    manifest::parse_manifest,
    test_fixtures::{packer_manifest, packer_manifest_text},
    testbed::{
        inventory::InventoryBed,
        packer::{
            BedEntry, Export, FOLDER, PackerBed, WRONG_PASSWORD, delete_copying, ok_info,
            open_failure, pack_first,
        },
    },
};

/// The entry limit the tests open archives with.
pub(super) const MAX_ENTRIES: u64 = 10_000;

pub(super) fn plugin(bed: &PackerBed) -> PackerPlugin {
    PackerPlugin::new(&packer_manifest(), &bed.build(), PackerOptions::default())
        .expect("a packer plugin")
}

pub(super) fn archive() -> Arc<dyn SourceReader> {
    Arc::new(BytesSource::new("data.tst", b"an archive".to_vec()))
}

pub(super) fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

pub(super) async fn open(plugin: &PackerPlugin) -> Result<PackerSession, Failure> {
    plugin.open(archive(), None, MAX_ENTRIES, flag()).await
}

/// What became of the entries of one `extract`, seen from the caller's side.
#[derive(Debug, Default)]
pub(super) struct Seen {
    /// The sinks opened, by index.
    pub(super) opened: BTreeMap<u64, MemorySink>,
    pub(super) finished: Vec<u64>,
    pub(super) discarded: Vec<u64>,
}

/// Sinks in memory that record what the host did with them.
#[derive(Clone, Default)]
pub(super) struct Recorder {
    pub(super) seen: Arc<Mutex<Seen>>,
}

impl Recorder {
    pub(super) fn boxed(&self) -> Box<dyn EntrySinks> {
        Box::new(self.clone())
    }

    pub(super) fn finished(&self) -> Vec<u64> {
        self.seen.lock().expect("the record").finished.clone()
    }

    pub(super) fn discarded(&self) -> Vec<u64> {
        self.seen.lock().expect("the record").discarded.clone()
    }

    pub(super) fn contents(&self, index: u64) -> Option<Vec<u8>> {
        let seen = self.seen.lock().expect("the record");
        seen.opened.get(&index).map(MemorySink::contents)
    }
}

#[async_trait]
impl EntrySinks for Recorder {
    async fn open(&mut self, index: u64, _size: u64) -> io::Result<Box<dyn SinkWriter>> {
        let sink = MemorySink::new();
        self.seen
            .lock()
            .expect("the record")
            .opened
            .insert(index, sink.clone());
        Ok(Box::new(sink))
    }

    async fn finish(&mut self, index: u64) -> io::Result<()> {
        self.seen.lock().expect("the record").finished.push(index);
        Ok(())
    }

    async fn discard(&mut self, index: u64) {
        self.seen.lock().expect("the record").discarded.push(index);
    }
}

/// The files of a `pack`, each with the same contents.
struct Files(&'static [u8]);

#[async_trait]
impl PackSources for Files {
    async fn open(&mut self, index: u32) -> io::Result<Arc<dyn SourceReader>> {
        Ok(Arc::new(BytesSource::new(
            &format!("file-{index}"),
            self.0.to_vec(),
        )))
    }
}

fn pack_request(target: &MemorySink, base: Option<Arc<dyn SourceReader>>) -> PackRequest {
    PackRequest {
        target: Box::new(target.clone()),
        target_limit: 1024,
        base,
        entries: vec![PackEntry {
            path: "docs/a.txt".to_owned(),
            kind: EntryKind::File,
            size: 5,
            modified: None,
            attributes: 0,
        }],
        sources: Box::new(Files(b"hello")),
        options: PackOptions {
            level: 6,
            password: None,
        },
    }
}

fn with_features(features: &str, bed: &PackerBed) -> PackerPlugin {
    let manifest =
        parse_manifest(packer_manifest_text(features, "").as_bytes()).expect("a valid manifest");
    PackerPlugin::new(&manifest, &bed.build(), PackerOptions::default()).expect("a packer plugin")
}

#[tokio::test]
async fn an_empty_archive_opens_and_lists_nothing() {
    let plugin = plugin(&PackerBed::new());
    assert_eq!(plugin.identity().plugin_type, "packer");
    assert_eq!(plugin.format(), "tst");
    let mut session = open(&plugin).await.expect("opened");
    assert_eq!(session.info().entries, None);
    assert!(session.list().await.expect("listed").is_empty());
    assert_eq!(session.listed(), 0);
    // The end of a listing is remembered: no further call into the plugin.
    assert!(session.list().await.expect("listed").is_empty());
}

#[tokio::test]
async fn what_open_announces_arrives() {
    let bed = PackerBed::new().body(Export::Open, ok_info(Some(3), true, true));
    let session = open(&plugin(&bed)).await.expect("opened");
    let info = session.info();
    assert_eq!(info.entries, Some(3));
    assert!(info.sequential);
    assert!(info.encrypted);
}

#[tokio::test]
async fn a_listing_arrives_in_its_order_and_ends() {
    let folder = BedEntry {
        folder: "",
        name: "docs",
        kind: FOLDER,
        size: None,
        packed: None,
        encrypted: false,
    };
    let bed = PackerBed::new().archive(
        &[
            folder,
            BedEntry::file("docs", "a.txt", 5),
            BedEntry::file("", "b.bin", 5),
        ],
        b"hello",
    );
    let mut session = open(&plugin(&bed)).await.expect("opened");
    let batch = session.list().await.expect("listed");
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[0].entry.kind, EntryKind::Folder);
    assert_eq!(batch[0].entry.size, None);
    assert_eq!(batch[1].folder, "docs");
    assert_eq!(batch[1].entry.name, "a.txt");
    assert_eq!(batch[1].entry.size, Some(5));
    assert_eq!(batch[2].folder, "");
    assert_eq!(session.listed(), 3);
    assert!(session.list().await.expect("the end").is_empty());
    assert_eq!(session.listed(), 3);
}

#[tokio::test]
async fn the_entries_asked_for_are_extracted_and_put_in_place() {
    let bed = PackerBed::new().archive(
        &[
            BedEntry::file("", "a.txt", 5),
            BedEntry::file("", "b.txt", 5),
            BedEntry::file("", "c.txt", 5),
        ],
        b"hello",
    );
    let mut session = open(&plugin(&bed)).await.expect("opened");
    session.list().await.expect("listed");
    let recorder = Recorder::default();
    let failed = session
        .extract(&[2, 0], recorder.boxed())
        .await
        .expect("extracted");
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(recorder.finished(), vec![0, 2]);
    assert!(recorder.discarded().is_empty());
    assert_eq!(recorder.contents(0).as_deref(), Some(&b"hello"[..]));
    assert_eq!(recorder.contents(2).as_deref(), Some(&b"hello"[..]));
    assert_eq!(recorder.contents(1), None);
    // The session lives on: the next run of entries is another call.
    let again = Recorder::default();
    let failed = session
        .extract(&[1], again.boxed())
        .await
        .expect("extracted");
    assert!(failed.is_empty());
    assert_eq!(again.finished(), vec![1]);
}

#[tokio::test]
async fn an_index_never_listed_or_no_file_is_refused_before_the_plugin_runs() {
    let folder = BedEntry {
        folder: "",
        name: "docs",
        kind: FOLDER,
        size: None,
        packed: None,
        encrypted: false,
    };
    let bed = PackerBed::new().archive(&[folder, BedEntry::file("", "a.txt", 5)], b"hello");
    let mut session = open(&plugin(&bed)).await.expect("opened");
    session.list().await.expect("listed");
    for index in [0, 2, u64::MAX] {
        let recorder = Recorder::default();
        let refused = session
            .extract(&[index], recorder.boxed())
            .await
            .expect_err("not a listed file");
        assert_eq!(refused.code(), Some(codes::PLUGIN_ENTRY_NOT_ASKED));
        assert!(recorder.seen.lock().expect("the record").opened.is_empty());
    }
    assert!(!session.is_closed());
}

#[tokio::test]
async fn a_wrong_password_is_the_plugins_answer() {
    let mut bed = PackerBed::new();
    let code = bed.data(b"tst.password");
    let bed = bed.body(Export::Open, open_failure(WRONG_PASSWORD, code));
    let refused = plugin(&bed)
        .open(archive(), Some("guess"), MAX_ENTRIES, flag())
        .await
        .err()
        .expect("refused");
    assert_eq!(refused.kind, FailureKind::WrongPassword);
}

#[tokio::test]
async fn pack_writes_a_new_archive_and_answers_the_hosts_count() {
    let plugin = plugin(&PackerBed::new().body(Export::Pack, pack_first()));
    let target = MemorySink::new();
    let written = plugin
        .pack(pack_request(&target, None), flag())
        .await
        .expect("packed");
    assert_eq!(written, 5);
    assert_eq!(target.contents(), b"hello");
}

/// RC-130-05: a plugin whose manifest does not name `level` is told the default, whatever was
/// asked; one that names it is told what was asked.
#[tokio::test]
async fn the_level_reaches_only_a_plugin_that_names_it() {
    for (features, asked, told) in [
        (r#""pack""#, 9, DEFAULT_LEVEL),
        (r#""pack", "level""#, 9, 9),
    ] {
        // The sixth flattened parameter of `pack` is `options.level`.
        let expects = format!(
            "(if (i32.ne (local.get 5) (i32.const {told})) (then (unreachable)))\n{}",
            pack_first()
        );
        let plugin = with_features(features, &PackerBed::new().body(Export::Pack, expects));
        let target = MemorySink::new();
        let mut request = pack_request(&target, None);
        request.options.level = asked;
        let written = plugin.pack(request, flag()).await;
        assert_eq!(written.expect("the level it expects"), 5, "{features}");
    }
}

#[tokio::test]
async fn delete_writes_the_base_archive_anew() {
    let plugin = plugin(&PackerBed::new().body(Export::Delete, delete_copying()));
    let target = MemorySink::new();
    let written = plugin
        .delete(
            DeleteRequest {
                base: archive(),
                target: Box::new(target.clone()),
                target_limit: 1024,
                indices: vec![1],
            },
            flag(),
        )
        .await
        .expect("deleted");
    assert_eq!(written, 10);
    assert_eq!(target.contents(), b"an archive");
}

#[tokio::test]
async fn a_new_archive_over_its_limit_is_refused() {
    let plugin = plugin(&PackerBed::new().body(Export::Pack, pack_first()));
    let target = MemorySink::new();
    let mut request = pack_request(&target, None);
    request.target_limit = 4;
    let refused = plugin.pack(request, flag()).await.expect_err("too large");
    assert_eq!(refused.code(), Some(codes::PLUGIN_OUTPUT_TOO_LARGE));
    assert!(target.contents().is_empty());
}

#[tokio::test]
async fn a_feature_the_manifest_does_not_name_is_refused_before_the_plugin_runs() {
    let bed = PackerBed::new()
        .body(Export::Pack, pack_first())
        .body(Export::Delete, delete_copying());
    let target = MemorySink::new();

    let reader = with_features("", &bed);
    assert!(!reader.has(PackerFeature::Pack));
    let refused = reader
        .pack(pack_request(&target, None), flag())
        .await
        .expect_err("no pack");
    assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));

    // Adding to an archive is `modify`, not `pack`.
    let packer = with_features(r#""pack""#, &bed);
    let refused = packer
        .pack(pack_request(&target, Some(archive())), flag())
        .await
        .expect_err("no modify");
    assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));
    let refused = packer
        .delete(
            DeleteRequest {
                base: archive(),
                target: Box::new(target.clone()),
                target_limit: 1024,
                indices: vec![0],
            },
            flag(),
        )
        .await
        .expect_err("no delete");
    assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));

    // A password needs `encrypt`, which no manifest may name yet.
    let mut request = pack_request(&target, None);
    request.options.password = Some("secret".to_owned());
    let refused = packer.pack(request, flag()).await.expect_err("no encrypt");
    assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));
    assert!(target.contents().is_empty());
}

#[tokio::test]
async fn a_link_or_a_level_out_of_range_is_not_packed() {
    let plugin = plugin(&PackerBed::new().body(Export::Pack, pack_first()));
    let target = MemorySink::new();
    let mut request = pack_request(&target, None);
    request.entries[0].kind = EntryKind::Link;
    let refused = plugin.pack(request, flag()).await.expect_err("a link");
    assert_eq!(refused.code(), Some(codes::PLUGIN_REQUEST_TOO_LARGE));
    let mut request = pack_request(&target, None);
    request.options.level = 10;
    let refused = plugin.pack(request, flag()).await.expect_err("level 10");
    assert_eq!(refused.code(), Some(codes::PLUGIN_REQUEST_TOO_LARGE));
}

#[test]
fn it_claims_files_by_its_match() {
    let plugin = plugin(&PackerBed::new());
    assert!(plugin.claims("Backup.TST", b"", 10));
    assert!(!plugin.claims("backup.zip", b"", 10));
}

#[test]
fn a_component_of_another_world_is_no_packer() {
    let refused = PackerPlugin::new(
        &packer_manifest(),
        &InventoryBed::new().build(),
        PackerOptions::default(),
    )
    .err()
    .expect("refused");
    assert!(matches!(
        refused.code(),
        Some(codes::PLUGIN_INVALID | codes::PLUGIN_DENIED)
    ));
}

#[test]
fn a_manifest_of_another_kind_is_no_packer() {
    let refused = PackerPlugin::new(
        &crate::test_fixtures::compare_manifest(),
        &PackerBed::new().build(),
        PackerOptions::default(),
    )
    .err()
    .expect("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_INVALID));
}
