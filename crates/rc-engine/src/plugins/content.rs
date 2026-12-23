//! Content plugins behind the column sets' plugin fields (RC-120-42): the one place where
//! `columns/content.rs` meets the plugin runtime.
//!
//! A plugin is built - compiled - once, asked for its fields, and kept with them until the
//! plugins change; each folder a panel shows or sorts reads its files through a session of its
//! own. What a session answers is checked by `rc-plugin-host`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

use async_trait::async_trait;
use rc_plugin_api::content::{Answer, Field};
use rc_plugin_host::{
    ContentOptions, ContentPlugin, ContentSession, InstalledPlugin, PluginType, SourceReader, codes,
};
use rc_plugin_types::{Failure, FailureKind};

use super::{PLUGIN_FAILED, failure_code, streams::WindowSource};
use crate::{
    Engine,
    columns::{
        ContentCatalogue, ContentFile, ContentPluginInfo, ContentReader, ContentSource, ReadError,
    },
    compare::structure::plugin_codes,
    plugin_admin::PluginBase,
    recover::{LockOrRecover as _, LogPanic as _},
};

/// A plugin built from its package, with the fields it announced.
#[derive(Clone)]
struct Built {
    plugin: Arc<ContentPlugin>,
    fields: Arc<Vec<Field>>,
}

/// The content plugins built so far, by id.
#[derive(Default)]
pub(crate) struct ContentPlugins {
    built: Mutex<HashMap<String, Built>>,
}

#[async_trait]
impl ContentSource for ContentPlugins {
    async fn catalogue(&self, engine: &Engine) -> Option<ContentCatalogue> {
        engine.plugins_data_dir()?;
        let language = engine.fields_language().await;
        let mut plugins = Vec::new();
        for package in engine.installed_of(PluginType::Content).await {
            let (id, name, version) = (
                package.manifest.id.clone(),
                package.manifest.name.clone(),
                package.manifest.version.clone(),
            );
            let matching = package.manifest.matching.clone();
            let prefix = package
                .manifest
                .content
                .as_ref()
                .map_or_else(String::new, |content| content.prefix.clone());
            let texts = plugin_codes(&package.version_dir.join("locales"), &language).await;
            match build(engine, package).await {
                Ok(built) => {
                    plugins.push(
                        ContentPluginInfo::new(
                            (&id, &name, &version),
                            matching,
                            &built.fields,
                            &texts,
                        )
                        .with_prefix(&prefix),
                    );
                    self.built
                        .lock_or_recover("plugins.content")
                        .insert(id, built);
                }
                Err(code) => {
                    tracing::warn!(plugin = %id, code, "a content plugin does not start; it offers no fields");
                }
            }
        }
        Some(ContentCatalogue { plugins })
    }

    async fn open(&self, _engine: &Engine, id: &str) -> Result<Box<dyn ContentReader>, ReadError> {
        let built = self
            .built
            .lock_or_recover("plugins.content")
            .get(id)
            .cloned();
        // Built with the catalogue; gone when the plugins changed since.
        let Some(built) = built else {
            return Err(ReadError::Stopped);
        };
        let session = Box::pin(built.plugin.session())
            .await
            .map_err(|failure| read_error(&failure))?;
        Ok(Box::new(Session {
            session,
            fields: built.fields,
        }))
    }

    fn forget(&self) {
        self.built.lock_or_recover("plugins.content").clear();
    }
}

/// `package` compiled and asked for its fields; the code of its failure when either fails.
async fn build(engine: &Engine, package: InstalledPlugin) -> Result<Built, &'static str> {
    let PluginBase {
        log,
        health,
        settings,
    } = engine.plugin_base_options(&package.manifest).await;
    let options = ContentOptions {
        log,
        health,
        settings,
    };
    let plugin = tokio::task::spawn_blocking(move || {
        ContentPlugin::new(&package.manifest, &package.component, options)
    })
    .await
    .log_panic("engine.content_plugin_build")
    .map_err(|_| PLUGIN_FAILED)?
    .map_err(|failure| failure_code(failure.code()))?;
    let fields = Box::pin(plugin.fields())
        .await
        .map_err(|failure| failure_code(failure.code()))?;
    Ok(Built {
        plugin: Arc::new(plugin),
        fields: Arc::new(fields),
    })
}

/// One plugin's session for the files of one folder.
struct Session {
    session: ContentSession,
    fields: Arc<Vec<Field>>,
}

#[async_trait]
impl ContentReader for Session {
    async fn get(
        &mut self,
        file: &ContentFile,
        wanted: &[(u32, u32)],
        slow: bool,
        stop: &Arc<AtomicBool>,
    ) -> Result<Vec<Answer>, ReadError> {
        let source: Arc<dyn SourceReader> =
            Arc::new(WindowSource::new(Arc::clone(&file.window), &file.name));
        let asked = self
            .session
            .get(source, &self.fields, wanted, slow, Arc::clone(stop));
        Box::pin(asked)
            .await
            .map_err(|failure| read_error(&failure))
    }
}

/// A session's failure as the columns see it: told to stop, or the code to log.
fn read_error(failure: &Failure) -> ReadError {
    if failure.kind == FailureKind::Cancelled || failure.code() == Some(codes::PLUGIN_CANCELLED) {
        return ReadError::Stopped;
    }
    ReadError::Failed(failure_code(failure.code()))
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
