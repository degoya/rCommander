//! A plugin's tree in memory for the engine's tests, behind the [`Opener`] and [`Store`] the
//! plugin host stands behind otherwise: what it was asked, by whom it could ask, and what it is
//! told to do wrong. Other crates' tests take it with the feature `test-support`.

use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use async_trait::async_trait;
use rc_plugin_api::filesystem::{Entry, EntryKind, Listing, Prompt};
use rc_plugin_host::Asker;
use rc_plugin_types::Failure;
use rc_vfs::{PluginWords, TreeFeatures, VfsPath};

mod store;

use self::store::FakeStore;
use super::{
    PluginTree,
    call::Refusal,
    known::tree_backend,
    store::{Opener, Store},
};
#[cfg(test)]
use super::{
    pool::{Pool, Times},
    vfs::{Tree, TreeVfs},
};
use crate::{Engine, plugins::words::words};

/// Every feature but `whole_writes`.
pub const FULL: TreeFeatures = TreeFeatures {
    write: true,
    append: true,
    rename: true,
    rename_folders: true,
    mkdir: true,
    delete: true,
    set_attributes: true,
    whole_writes: false,
};

/// The plugin id of the tests' tree; its scheme is `mem`.
pub const PLUGIN: &str = "test.memory";

/// `path` in the tests' tree.
pub fn at(path: &str) -> VfsPath {
    VfsPath {
        backend: tree_backend(PLUGIN, None),
        path: PathBuf::from(path),
    }
}

/// `path` in the tree of the plugin's connection `id`: `mem://<id>/<path>`.
pub fn at_connection(id: i64, path: &str) -> VfsPath {
    VfsPath {
        backend: tree_backend(PLUGIN, Some(rc_db::PluginConnectionId(id))),
        path: PathBuf::from(path),
    }
}

/// A person at the window who agrees to everything.
pub struct SaysYes;

#[async_trait]
impl Asker for SaysYes {
    async fn confirm(&self, _question: Prompt) -> bool {
        true
    }

    async fn choice(&self, _question: Prompt, _options: Vec<Prompt>) -> Option<u32> {
        Some(0)
    }

    async fn text(&self, _question: Prompt, default: Option<String>) -> Option<String> {
        default
    }
}

/// A backend over `fake` alone, without an engine.
#[cfg(test)]
pub(super) fn backend(fake: &Arc<FakeTree>, features: TreeFeatures, stores: usize) -> TreeVfs {
    TreeVfs::quiet(Arc::new(Tree {
        plugin: PLUGIN.to_owned(),
        features,
        set_mtime: true,
        free_space: true,
        case_sensitive: true,
        pool: Pool::new(
            Arc::<FakeTree>::clone(fake),
            stores,
            Times {
                grace: std::time::Duration::from_millis(20),
                ..Times::default()
            },
        ),
        attend: Arc::new(|| Arc::new(SaysYes)),
    }))
}

#[derive(Default)]
struct State {
    /// By path; `None` is a folder.
    nodes: BTreeMap<String, Option<Vec<u8>>>,
    attributes: BTreeMap<String, u32>,
    /// Of the files that were replaced.
    modified: BTreeMap<String, String>,
    /// Files another program writes, one after another, as a call that starts so begins: call,
    /// path, bytes.
    meanwhile: VecDeque<(String, String, Vec<u8>)>,
    /// How often each file was written: its version.
    written: BTreeMap<String, u64>,
    /// Batches answered instead of the folder's.
    scripted: VecDeque<Listing>,
    fail: Option<Failure>,
    /// How the calls that start so fail, one after another.
    failing: VecDeque<(String, Failure)>,
    calls: Vec<String>,
}

impl State {
    fn put(&mut self, path: &str, bytes: Vec<u8>) {
        *self.written.entry(path.to_owned()).or_default() += 1;
        self.nodes.insert(path.to_owned(), Some(bytes));
    }
}

pub struct FakeTree {
    state: Mutex<State>,
    pub opened: AtomicUsize,
    /// How many calls found somebody who answers.
    pub answered: AtomicUsize,
    /// Every call asks whether to go on.
    pub asks: AtomicBool,
    /// The next call ends its store.
    pub trap: AtomicBool,
    /// While up, a `read` waits until it is told to stop and a `write` takes its time.
    pub hangs: AtomicBool,
    /// While up, no call is ever answered: a plugin that hangs (RC-130-14).
    pub silent: AtomicBool,
    /// While up, a `write` waits for a server until it is told to stop: `aborts` failures of what it
    /// takes back then are tried again by the next look.
    pub in_flight: AtomicBool,
    pub aborts: AtomicUsize,
    /// The plugin knows the version of a file (RC-130-13): each write makes a new one, and what
    /// another program writes keeps the file's time.
    pub versions: AtomicBool,
    /// With `versions`: asked for one, the plugin says that it does not know.
    pub weak: AtomicBool,
    /// The next `read` ends in the middle and says that was all.
    pub cut_short: AtomicBool,
    me: std::sync::Weak<FakeTree>,
}

impl FakeTree {
    pub fn new() -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            state: Mutex::default(),
            opened: AtomicUsize::new(0),
            answered: AtomicUsize::new(0),
            asks: AtomicBool::new(false),
            trap: AtomicBool::new(false),
            hangs: AtomicBool::new(false),
            silent: AtomicBool::new(false),
            in_flight: AtomicBool::new(false),
            aborts: AtomicUsize::new(0),
            versions: AtomicBool::new(false),
            weak: AtomicBool::new(false),
            cut_short: AtomicBool::new(false),
            me: me.clone(),
        })
    }

    /// [`FakeTree::new`] planted in `engine` as `mem:///`.
    pub fn planted(engine: &Engine, features: TreeFeatures) -> Arc<Self> {
        Self::planted_at(engine, features, &at("/"), "Memory", true)
    }

    /// [`FakeTree::new`] planted as the plugin's connection `id`, named `name`: `mem://<id>/`, in a
    /// folder of the connection manager. As at an object store, no file is continued there, so an
    /// upload cut short is taken back.
    pub fn connected(engine: &Engine, id: i64, name: &str) -> Arc<Self> {
        let features = TreeFeatures {
            append: false,
            ..FULL
        };
        Self::planted_at(engine, features, &at_connection(id, "/"), name, false)
    }

    fn planted_at(
        engine: &Engine,
        features: TreeFeatures,
        root: &VfsPath,
        name: &str,
        pinned: bool,
    ) -> Arc<Self> {
        let fake = Self::new();
        let shown = PluginTree {
            plugin: PLUGIN.to_owned(),
            name: name.to_owned(),
            scheme: "mem".to_owned(),
            backend: root.backend.clone(),
            pinned,
        };
        let attend = Arc::new(|| Arc::new(SaysYes) as Arc<dyn Asker>);
        engine.plant_for_test(shown, features, Arc::<Self>::clone(&fake), attend);
        fake
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("the fake tree")
    }

    pub fn dir(&self, path: &str) -> &Self {
        self.state().nodes.insert(path.to_owned(), None);
        self
    }

    pub fn file(&self, path: &str, bytes: &[u8]) -> &Self {
        self.state().put(path, bytes.to_vec());
        self
    }

    /// Another program puts `bytes` at `path` as the call that starts with `call` begins. Said more
    /// than once, the files are put in this order, those for the same call at once.
    pub fn meanwhile(&self, call: &str, path: &str, bytes: &[u8]) {
        let put = (call.to_owned(), path.to_owned(), bytes.to_vec());
        self.state().meanwhile.push_back(put);
    }

    /// The file at `path`; `None` when nothing or a folder is there.
    pub fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.state().nodes.get(path).cloned().flatten()
    }

    /// The version of the file at `path`, which each write makes anew.
    fn version(&self, path: &str) -> Option<String> {
        let state = self.state();
        state.nodes.get(path)?.as_ref()?;
        Some(format!(
            "v{}",
            state.written.get(path).copied().unwrap_or(0)
        ))
    }

    pub fn has(&self, path: &str) -> bool {
        self.state().nodes.contains_key(path)
    }

    /// The next listing answers `batch` whatever the folder holds.
    pub fn script(&self, batch: Listing) {
        self.state().scripted.push_back(batch);
    }

    /// The next call fails so.
    pub fn fail(&self, failure: Failure) {
        self.state().fail = Some(failure);
    }

    /// The next call that starts with `call` fails so, once per time this is said.
    pub fn fail_at(&self, call: &str, failure: Failure) {
        let failing = (call.to_owned(), failure);
        self.state().failing.push_back(failing);
    }

    /// Every call so far: its name and path.
    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }

    pub fn attributes(&self, path: &str) -> u32 {
        self.state().attributes.get(path).copied().unwrap_or(0)
    }
}

pub fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry {
        name: name.to_owned(),
        kind,
        size: None,
        modified: None,
        attributes: 0,
    }
}

#[async_trait]
impl Opener for FakeTree {
    async fn open(&self, cancel: Arc<AtomicBool>) -> Result<Box<dyn Store>, Refusal> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeStore {
            tree: self.me.upgrade().expect("the fake tree lives"),
            cancel,
            closed: false,
            leftover: None,
        }))
    }

    async fn said(&self, failure: &Failure) -> Option<PluginWords> {
        let text = match failure.code()? {
            "mem.region" => "The region is {region}",
            "mem.archived" => "The object is archived",
            _ => return None,
        };
        words("Memory", text, &failure.params)
    }

    fn renew(&self) {}
}
