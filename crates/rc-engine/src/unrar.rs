//! The UnRAR program RAR archives open with (RC-120-08): `archive.unrar_path` when a person chose
//! one, else the one [`rc_vfs::find_unrar`] finds - WinRAR's `UnRAR.exe`, `unrar` on the `PATH`.
//! Looked for once per run and again when the setting changes; the RAR archives open then and the
//! queue's unpacking follow the program found. rCommander ships none: without one, Enter hands a
//! RAR to the system as before, and the status line says once per run where one is chosen.
//!
//! The program is never an agent's to name: the setting is protected and its value a file that
//! is there; the arguments it runs with are fixed (`rc_vfs`'s `rar` backend). A RAR is read only
//! from a file of this machine.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use rc_vfs::{ArchiveFormat, BackendId, VfsError, VfsPath};
use serde_json::Value;

use crate::recover::{LockOrRecover as _, LogPanic as _};
use crate::{
    Engine, EngineError, EngineEvent, SettingsError,
    settings::{UNRAR_PATH_KEY, stored_setting},
};

/// What was found, and for which value of the setting.
#[derive(Debug, Default)]
pub(crate) struct UnrarDesk {
    found: Mutex<Option<Found>>,
    /// The status line named the setting already in this run.
    hinted: AtomicBool,
}

#[derive(Debug, Clone)]
struct Found {
    /// The setting it was found for; `None` when it was looked for before the setting was read.
    setting: Option<String>,
    program: Option<PathBuf>,
}

impl UnrarDesk {
    /// The program found last; when none was looked for yet (a RAR location opened before any
    /// RAR was entered), the one the search finds now, without the setting.
    pub(crate) fn program_now(&self) -> Option<PathBuf> {
        let mut found = self.found.lock_or_recover("unrar.found");
        if let Some(found) = found.as_ref() {
            return found.program.clone();
        }
        let program = rc_vfs::find_unrar(None);
        *found = Some(Found {
            setting: None,
            program: program.clone(),
        });
        program
    }

    /// The program found for `setting`, when it was.
    fn cached(&self, setting: &str) -> Option<Option<PathBuf>> {
        let found = self.found.lock_or_recover("unrar.found");
        found
            .as_ref()
            .filter(|found| found.setting.as_deref() == Some(setting))
            .map(|found| found.program.clone())
    }

    /// Keeps `program` for `setting`; whether it is another program than before.
    fn keep(&self, setting: String, program: Option<PathBuf>) -> bool {
        let mut found = self.found.lock_or_recover("unrar.found");
        let changed = found
            .as_ref()
            .is_none_or(|before| before.program != program);
        *found = Some(Found {
            setting: Some(setting),
            program,
        });
        changed
    }
}

/// Checks a value of `archive.unrar_path`: empty, or a file that is there.
///
/// # Errors
///
/// `setting_invalid` for a path that names no file.
pub(crate) async fn check_path(value: &Value) -> Result<(), EngineError> {
    let Some(path) = value.as_str().filter(|path| !path.is_empty()) else {
        return Ok(());
    };
    let is_file = tokio::fs::metadata(path)
        .await
        .is_ok_and(|metadata| metadata.is_file());
    if is_file {
        return Ok(());
    }
    Err(EngineError::Settings(SettingsError::SettingInvalid {
        key: UNRAR_PATH_KEY.to_owned(),
        reason: "expected a program file that exists".to_owned(),
    }))
}

impl Engine {
    /// The UnRAR program as `archive.unrar_path` stands now, looked for only when the setting
    /// changed since the last look. A program other than before closes the RAR archives open
    /// under the old one and reaches the queue's unpacking.
    pub(crate) async fn unrar_program(&self) -> Option<PathBuf> {
        let setting = match self.db() {
            Ok(db) => stored_setting(db, UNRAR_PATH_KEY)
                .await
                .as_ref()
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_default(),
            Err(_) => String::new(),
        };
        let desk = &self.inner.archives.unrar;
        if let Some(program) = desk.cached(&setting) {
            return program;
        }
        let chosen = setting.clone();
        // A few files are looked at: off the async workers.
        let program = tokio::task::spawn_blocking(move || {
            let chosen = Some(Path::new(&chosen)).filter(|chosen| !chosen.as_os_str().is_empty());
            rc_vfs::find_unrar(chosen)
        })
        .await
        .log_panic("engine.find_unrar")
        .ok()
        .flatten();
        if desk.keep(setting, program.clone()) {
            self.inner.ops.set_unrar(program.clone());
            self.close_rar_archives();
        }
        program
    }

    /// The UnRAR program found now, for the settings window's "Found:" line.
    pub async fn unrar_found(&self) -> Option<PathBuf> {
        self.unrar_program().await
    }

    /// Whether the RAR archive `file` can be opened: a file of this machine, and a program to
    /// read it with. Without one, the status line says once per run where one is chosen.
    ///
    /// # Errors
    ///
    /// `unsupported` for a RAR elsewhere, `unrar_missing` without a program.
    pub(crate) async fn rar_ready(&self, file: &VfsPath) -> Result<(), EngineError> {
        if file.backend != BackendId::Local {
            return Err(VfsError::Unsupported {
                path: file.path.clone(),
                operation: "reading a RAR archive that is not on this computer",
            }
            .into());
        }
        if self.unrar_program().await.is_some() {
            return Ok(());
        }
        if !self
            .inner
            .archives
            .unrar
            .hinted
            .swap(true, Ordering::Relaxed)
        {
            self.publish(EngineEvent::UnrarMissing);
        }
        Err(VfsError::UnrarMissing {
            path: file.path.clone(),
        }
        .into())
    }

    /// Closes the RAR archives open under a program that is no longer the one: the next look at
    /// them opens them anew.
    fn close_rar_archives(&self) {
        let closed: Vec<BackendId> = {
            let mut open = self.inner.archives.lock();
            let (rar, other): (Vec<_>, Vec<_>) = open.drain(..).partition(|(id, _)| {
                matches!(
                    id,
                    BackendId::Archive {
                        format: ArchiveFormat::Rar,
                        ..
                    }
                )
            });
            open.extend(other);
            rar.into_iter().map(|(id, _)| id).collect()
        };
        for id in closed {
            self.inner.ops.unregister(&id);
        }
    }
}

#[cfg(test)]
#[path = "unrar_tests.rs"]
mod tests;
