//! One instance of a plugin's tree as the pool holds it: [`Store`], the calls of the contract, and
//! [`Opener`], who makes one. `rc_plugin_host`'s plugin and session stand behind both; the tests
//! put a tree in memory there.

use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use async_trait::async_trait;
use rc_db::{PluginConnection, PluginConnectionError};
use rc_plugin_api::filesystem::{Entry, Listing, WriteMode};
use rc_plugin_host::{
    Asker, ConnectionPlugin, FilesystemOptions, FilesystemPlugin, FilesystemSession,
    InstalledPlugin, SinkWriter, SourceReader, codes,
};
use rc_plugin_types::{Failure, FailureKind};
use rc_remote::ftp::HttpsTls;
use rc_vfs::PluginWords;

use super::{call::Refusal, errors::tree_error};
use crate::{
    Engine, EngineError, Inner,
    plugin_admin::PluginBase,
    plugin_connections::{Connected, PluginConnectionsError, same_reach},
    plugins::words::words_of,
    recover::{LockOrRecover as _, LogPanic as _},
    secret_sources::refused_ports,
};

type Answer<T> = Result<T, Failure>;

/// The calls of one store, one after another; `asker` answers what the plugin asks during it.
#[async_trait]
pub(super) trait Store: Send {
    /// Whether a call ended the instance: a trap, a limit, a cancel by force.
    fn is_closed(&self) -> bool;
    async fn list(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        cursor: Option<&str>,
    ) -> Answer<Listing>;
    async fn stat(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Entry>;
    async fn read(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        offset: u64,
        length: u64,
        out: Box<dyn SinkWriter>,
    ) -> Answer<u64>;
    async fn write(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        mode: WriteMode,
        src: Arc<dyn SourceReader>,
    ) -> Answer<()>;
    async fn rename(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        replace: bool,
    ) -> Answer<()>;
    async fn mkdir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()>;
    async fn remove_file(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()>;
    async fn remove_dir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()>;
    async fn set_mtime(&mut self, asker: &Arc<dyn Asker>, path: &str, modified: &str)
    -> Answer<()>;
    async fn set_attributes(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        attributes: u32,
    ) -> Answer<()>;
    async fn free_space(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Option<u64>>;
}

// By path everywhere: the session's methods have the trait's names.
#[async_trait]
impl Store for FilesystemSession {
    fn is_closed(&self) -> bool {
        FilesystemSession::is_closed(self)
    }

    async fn list(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        cursor: Option<&str>,
    ) -> Answer<Listing> {
        FilesystemSession::list(self, asker, path, cursor).await
    }

    async fn stat(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Entry> {
        FilesystemSession::stat(self, asker, path).await
    }

    async fn read(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        offset: u64,
        length: u64,
        out: Box<dyn SinkWriter>,
    ) -> Answer<u64> {
        FilesystemSession::read(self, asker, path, offset, Some(length), out).await
    }

    async fn write(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        mode: WriteMode,
        src: Arc<dyn SourceReader>,
    ) -> Answer<()> {
        FilesystemSession::write(self, asker, path, mode, src).await
    }

    async fn rename(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        replace: bool,
    ) -> Answer<()> {
        FilesystemSession::rename(self, asker, old, new, replace).await
    }

    async fn mkdir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()> {
        FilesystemSession::mkdir(self, asker, path).await
    }

    async fn remove_file(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()> {
        FilesystemSession::remove_file(self, asker, path).await
    }

    async fn remove_dir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()> {
        FilesystemSession::remove_dir(self, asker, path).await
    }

    async fn set_mtime(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        modified: &str,
    ) -> Answer<()> {
        FilesystemSession::set_mtime(self, asker, path, modified).await
    }

    async fn set_attributes(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        attributes: u32,
    ) -> Answer<()> {
        FilesystemSession::set_attributes(self, asker, path, attributes).await
    }

    async fn free_space(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Option<u64>> {
        FilesystemSession::free_space(self, asker, path).await
    }
}

/// Who makes the stores of one tree.
#[async_trait]
pub(super) trait Opener: Send + Sync {
    /// Puts together what the stores need, once: a connection's secrets, certificate and address.
    async fn prepare(&self) -> Result<(), EngineError> {
        Ok(())
    }
    /// A new store; `cancel` is the flag that stops its calls from now on.
    async fn open(&self, cancel: Arc<AtomicBool>) -> Result<Box<dyn Store>, Refusal>;
    /// Whether the stores made so far reach what they may no longer: the next one is made anew.
    fn outdated(&self) -> bool {
        false
    }
    /// The engine's own code of a call that ended with `failure`: a certificate it did not trust,
    /// which is the person's question now. The next store is made with what they answered.
    async fn judged(&self, _failure: &Failure) -> Option<&'static str> {
        None
    }
    /// What the plugin says of `failure`, one of its own.
    async fn said(&self, failure: &Failure) -> Option<PluginWords>;
    /// The plugin's settings changed: the next store is made with those stored then.
    fn renew(&self);
}

/// A connection plugin compiled, for all its connections.
#[derive(Default)]
pub(super) struct Compiled {
    /// Held while one compiles it.
    turn: tokio::sync::Mutex<()>,
    plugin: Mutex<Option<Arc<ConnectionPlugin>>>,
    /// Counts the changes of the settings, as [`Package`] does.
    changes: AtomicU64,
}

impl Compiled {
    fn kept(&self) -> Option<Arc<ConnectionPlugin>> {
        self.plugin.lock_or_recover("trees.compiled").clone()
    }

    fn keep(&self, plugin: &Arc<ConnectionPlugin>, before: u64) {
        let mut kept = self.plugin.lock_or_recover("trees.compiled");
        if self.changes.load(Ordering::SeqCst) == before {
            *kept = Some(Arc::clone(plugin));
        }
    }

    fn forget(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        *self.plugin.lock_or_recover("trees.compiled") = None;
    }
}

/// The plugin of a tree as its stores are made from it.
struct Built {
    plugin: FilesystemPlugin,
    /// A connection's; it knows the certificate it refused.
    tls: Option<HttpsTls>,
    /// The ports its address was held against.
    refused: Vec<u16>,
}

/// Why a tree's plugin could not be built.
enum Broken {
    Engine(EngineError),
    Host(Failure),
}

impl From<EngineError> for Broken {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<Failure> for Broken {
    fn from(failure: Failure) -> Self {
        Self::Host(failure)
    }
}

impl From<Broken> for Refusal {
    fn from(broken: Broken) -> Self {
        match broken {
            Broken::Engine(error) => Self::of_engine(error.code()),
            Broken::Host(failure) => failure.into(),
        }
    }
}

/// The installed package behind a tree, with the connection it is the tree of. The plugin is
/// compiled on the first call, off the async threads, and kept until its settings change; a
/// connection's secrets are decrypted for it then, as a server's are for its session.
pub(super) struct Package {
    engine: Weak<Inner>,
    package: Arc<InstalledPlugin>,
    connection: Option<PluginConnection>,
    compiled: Arc<Compiled>,
    built: Mutex<Option<Arc<Built>>>,
    /// One builds: a certificate accepted once serves one.
    building: tokio::sync::Mutex<()>,
    /// Counts the changes of the settings: a plugin built under older ones is not kept.
    changes: AtomicU64,
}

impl Package {
    pub(super) fn new(
        engine: Weak<Inner>,
        package: Arc<InstalledPlugin>,
        connection: Option<PluginConnection>,
        compiled: Arc<Compiled>,
    ) -> Self {
        Self {
            engine,
            package,
            connection,
            compiled,
            built: Mutex::default(),
            building: tokio::sync::Mutex::default(),
            changes: AtomicU64::default(),
        }
    }

    fn kept(&self) -> Option<Arc<Built>> {
        self.built.lock_or_recover("trees.built").clone()
    }

    fn engine(&self) -> Option<Engine> {
        self.engine.upgrade().map(|inner| Engine { inner })
    }

    /// The plugin for a further store. A connection stored otherwise since - another window saved it -
    /// opens none, with neither the old address nor the old values.
    async fn built(&self) -> Result<Arc<Built>, Broken> {
        let built = match self.kept() {
            Some(kept) => self.unchanged().await.map(|()| kept),
            None => self.build().await,
        };
        if let Err(Broken::Engine(EngineError::PluginConnection(
            PluginConnectionsError::Changed
            | PluginConnectionsError::Store(PluginConnectionError::NotFound { .. }),
        ))) = &built
        {
            *self.built.lock_or_recover("trees.built") = None;
            if let Some(engine) = self.engine() {
                engine.trees_outdated();
            }
        }
        built
    }

    async fn unchanged(&self) -> Result<(), Broken> {
        let (Some(planted), Some(engine)) = (&self.connection, self.engine()) else {
            return Ok(());
        };
        let now = engine.db().map_err(Broken::Engine)?;
        let now = now.plugin_connection(planted.id).await;
        let now = now.map_err(EngineError::from)?;
        if same_reach(&now, planted) {
            Ok(())
        } else {
            Err(EngineError::from(PluginConnectionsError::Changed).into())
        }
    }

    async fn build(&self) -> Result<Arc<Built>, Broken> {
        let _turn = self.building.lock().await;
        if let Some(kept) = self.kept() {
            return Ok(kept);
        }
        let before = self.changes.load(Ordering::SeqCst);
        let Some(engine) = self.engine() else {
            return Err(super::errors::gone().into());
        };
        let built = engine
            .filesystem_plugin(&self.package, self.connection.as_ref(), &self.compiled)
            .await?;
        let built = Arc::new(built);
        let mut kept = self.built.lock_or_recover("trees.built");
        if self.changes.load(Ordering::SeqCst) == before {
            *kept = Some(Arc::clone(&built));
        }
        Ok(built)
    }
}

/// `build` off the async threads.
async fn off_thread<T: Send + 'static>(
    build: impl FnOnce() -> Answer<T> + Send + 'static,
) -> Answer<T> {
    tokio::task::spawn_blocking(build)
        .await
        .log_panic("engine.filesystem_plugin_build")
        .map_err(|_| Failure::coded(FailureKind::Other, codes::PLUGIN_HOST_FAILED))?
}

impl Engine {
    /// The plugin behind a tree, built from its `package`: the one place that tells a file-system
    /// plugin's own tree from a `connection`'s (RC-130-09), which has its access inside.
    async fn filesystem_plugin(
        &self,
        package: &Arc<InstalledPlugin>,
        connection: Option<&PluginConnection>,
        compiled: &Compiled,
    ) -> Result<Built, Broken> {
        let Some(connection) = connection else {
            let options = self.filesystem_options(package).await;
            let package = Arc::clone(package);
            let plugin = off_thread(move || {
                FilesystemPlugin::new(&package.manifest, &package.component, options)
            });
            return Ok(Built {
                plugin: plugin.await?,
                tls: None,
                refused: Vec::new(),
            });
        };
        let Connected {
            options,
            tls,
            refused,
        } = self
            .plugin_connection_access(connection, &package.manifest)
            .await?;
        let plugin = {
            let _turn = compiled.turn.lock().await;
            match compiled.kept() {
                Some(plugin) => plugin,
                None => {
                    let before = compiled.changes.load(Ordering::SeqCst);
                    let options = self.filesystem_options(package).await;
                    let package = Arc::clone(package);
                    let made = off_thread(move || {
                        ConnectionPlugin::new(&package.manifest, &package.component, options)
                    });
                    let made = Arc::new(made.await?);
                    compiled.keep(&made, before);
                    made
                }
            }
        };
        Ok(Built {
            plugin: off_thread(move || plugin.connect(options)).await?,
            tls,
            refused,
        })
    }

    async fn filesystem_options(&self, package: &InstalledPlugin) -> FilesystemOptions {
        let PluginBase {
            log,
            health,
            settings,
        } = self.plugin_base_options(&package.manifest).await;
        FilesystemOptions {
            log,
            health,
            settings,
        }
    }
}

#[async_trait]
impl Opener for Package {
    async fn prepare(&self) -> Result<(), EngineError> {
        if self.connection.is_none() {
            return Ok(());
        }
        match self.built().await {
            Ok(_) => Ok(()),
            Err(Broken::Engine(error)) => Err(error),
            Err(Broken::Host(failure)) => {
                Err(tree_error(&failure.into(), std::path::Path::new("/")).into())
            }
        }
    }

    async fn open(&self, cancel: Arc<AtomicBool>) -> Result<Box<dyn Store>, Refusal> {
        let built = self.built().await?;
        let session = Box::pin(built.plugin.open(cancel)).await?;
        Ok(Box::new(session))
    }

    fn outdated(&self) -> bool {
        // The MCP server came up since, on the port a connection's address names.
        let now = refused_ports();
        let mut built = self.built.lock_or_recover("trees.built");
        let old = built.as_ref().is_some_and(|built| {
            self.connection.is_some() && now.iter().any(|port| !built.refused.contains(port))
        });
        if old {
            *built = None;
        }
        old
    }

    async fn judged(&self, failure: &Failure) -> Option<&'static str> {
        if failure.kind == FailureKind::Cancelled {
            return None;
        }
        let built = self.kept()?;
        let rejection = built.tls.as_ref()?.rejection()?;
        {
            let mut kept = self.built.lock_or_recover("trees.built");
            if kept.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, &built)) {
                *kept = None;
            }
        }
        Some(self.engine()?.certificate_refused(rejection).await.code())
    }

    async fn said(&self, failure: &Failure) -> Option<PluginWords> {
        let engine = self.engine()?;
        let locales = self.package.version_dir.join("locales");
        let language = engine.fields_language().await;
        words_of(failure, &self.package.manifest.name, &locales, &language).await
    }

    fn renew(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        *self.built.lock_or_recover("trees.built") = None;
        self.compiled.forget();
    }
}
