//! The `archive.*` commands of RC-030-03 and RC-030-04: unpacking and packing as jobs of the
//! operations queue, with sources and targets taken from the panels as Total Commander's Alt+F9
//! and Alt+F5 take them. The password of an encrypted archive reaches its job only through
//! `archive.password`, which is `GuiOnly`: MCP can neither give nor read one.
//!
//! Changing an archive (RC-110-05): `archive.add` is F5 with an archive in the target panel,
//! `archive.delete` F8 inside one - each an archive update job of the queue
//! (`JobKind::ArchiveUpdate`), entries removed by the index the archive backend lists them by.
//! The formats of the installed packer plugins (RC-120-40) are packed and changed too, as far as
//! each plugin's manifest names the feature.

use std::path::Path;

use rc_ops::{
    ExtractSettings, JobId, JobKind, JobOptions, JobSpec, OpsError, PackFormat, PackSettings,
    PackTargets, UpdateSettings,
};
use rc_vfs::{
    ArchiveFormat, ArchivePassword, BackendId, PluginFormat, PluginFormatInfo, VfsError, VfsPath,
};

use super::{archive::not_an_archive, ops::sources_of, panel::resolve_path};
use crate::{
    Engine, EngineError, Outcome, PanelId, PanelState, SecretParam, mcp_questions::check_mcp_pin,
    settings::VERIFY_UPDATE_KEY,
};

/// What a command wants of a packer plugin beside reading (`[packer] features`).
#[derive(Clone, Copy)]
enum Wants {
    Pack,
    Modify,
    Delete,
}

/// Refuses an archive of a built-in format that is not changed: a compressed tar or a single
/// compressed file, as Total Commander refuses them.
fn check_modifiable(format: ArchiveFormat, archive: &VfsPath) -> Result<(), EngineError> {
    match format {
        ArchiveFormat::Zip | ArchiveFormat::SevenZ | ArchiveFormat::Tar { compression: None } => {
            Ok(())
        }
        // A RAR is only read, through UnRAR (RC-120-08).
        ArchiveFormat::Rar => Err(VfsError::RarReadOnly {
            path: archive.path.clone(),
        }
        .into()),
        _ => Err(EngineError::Ops(OpsError::ArchiveNotModifiable {
            path: archive.path.clone(),
        })),
    }
}

/// The archive name Total Commander suggests: one file's name without its ending, one folder's
/// name, or for several entries the name of the directory they are in.
#[must_use]
pub fn default_archive_name(panel: &PanelState, sources: &[VfsPath]) -> String {
    let stem = match sources {
        [one] => {
            let name = one
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let is_dir = panel
                .entries
                .iter()
                .any(|entry| entry.name == name && entry.is_dir_like());
            if is_dir {
                name
            } else {
                Path::new(&name)
                    .file_stem()
                    .map_or(name.clone(), |stem| stem.to_string_lossy().into_owned())
            }
        }
        _ => panel
            .path
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    if stem.is_empty() {
        "archive".to_owned()
    } else {
        stem
    }
}

impl Engine {
    /// The installed packer of `format`, when its manifest names what is wanted of it; `archive`
    /// for the refusal.
    async fn packer_that(
        &self,
        wants: Wants,
        format: PluginFormat,
        archive: &VfsPath,
    ) -> Result<PluginFormatInfo, EngineError> {
        let path = || archive.path.clone();
        let formats = self.packer_formats().await;
        let Some(info) = formats.into_iter().find(|info| info.format == format) else {
            return Err(VfsError::Unsupported {
                path: path(),
                operation: "writing an archive of a plugin's format without its plugin",
            }
            .into());
        };
        let (offered, feature) = match wants {
            Wants::Pack => (info.pack, "pack"),
            Wants::Modify => (info.modify, "modify"),
            Wants::Delete => (info.delete, "delete"),
        };
        if offered {
            Ok(info)
        } else {
            let path = path();
            Err(EngineError::Ops(OpsError::PackerFeatureMissing {
                path,
                feature,
            }))
        }
    }

    /// Refuses an archive that is not changed: [`check_modifiable`], and a plugin's whose
    /// manifest does not name what is wanted.
    async fn check_changeable(
        &self,
        wants: Wants,
        format: ArchiveFormat,
        archive: &VfsPath,
    ) -> Result<(), EngineError> {
        match format {
            ArchiveFormat::Plugin { format } => {
                self.packer_that(wants, format, archive).await.map(drop)
            }
            _ => check_modifiable(format, archive),
        }
    }

    /// `archive.extract`: the archives of `panel` (the active one by default) into `target`, or
    /// into the other panel's directory; at once or queued ([`Engine::tool_list`]).
    pub(crate) async fn archive_extract(
        &self,
        panel: Option<PanelId>,
        archives: &[String],
        target: Option<&str>,
        settings: ExtractSettings,
        options: JobOptions,
    ) -> Result<Outcome, EngineError> {
        let list = self.tool_list().await;
        // The queue unpacks a RAR with the UnRAR program found now (RC-120-08).
        self.unrar_program().await;
        let (archives, target) =
            self.archive_job_paths(panel, archives, target, |_, _, other| other.clone())?;
        let kind = JobKind::Extract {
            archives,
            target,
            settings,
        };
        Ok(Outcome::job(self.submit_job(
            JobSpec { kind, options },
            None,
            list,
        )?))
    }

    /// `archive.pack`: the sources of `panel` into `target`, or into an archive named after them
    /// in the other panel's directory; at once or queued ([`Engine::tool_list`]). With "overwrite"
    /// the job takes the state of the archives it may replace with it (RC-130-28).
    pub(crate) async fn archive_pack(
        &self,
        panel: Option<PanelId>,
        sources: &[String],
        target: Option<&str>,
        settings: PackSettings,
        options: JobOptions,
    ) -> Result<Outcome, EngineError> {
        let list = self.tool_list().await;
        let ending = match settings.format {
            PackFormat::Plugin { format } => {
                let named = VfsPath::local(target.unwrap_or_default());
                self.packer_that(Wants::Pack, format, &named)
                    .await?
                    .extension
            }
            built_in => built_in.extension().to_owned(),
        };
        let (sources, target) =
            self.archive_job_paths(panel, sources, target, |from, sources, other| {
                if settings.each_own_archive {
                    other.clone()
                } else {
                    other.join(format!("{}.{ending}", default_archive_name(from, sources)))
                }
            })?;
        let there = PackTargets::now(&sources, &target, &settings, &ending).await;
        let kind = JobKind::Pack {
            sources,
            target,
            settings,
            there,
        };
        Ok(Outcome::job(self.submit_job(
            JobSpec { kind, options },
            None,
            list,
        )?))
    }

    /// `archive.add` (RC-110-05): the sources of `panel` into the archive `target` names - a
    /// place inside an archive, or an archive file (its root) - by default the other panel's
    /// location, which must lie inside an archive; at once or queued ([`Engine::tool_list`]).
    pub(crate) async fn archive_add(
        &self,
        panel: Option<PanelId>,
        sources: &[String],
        target: Option<&str>,
        mut settings: UpdateSettings,
        options: JobOptions,
    ) -> Result<Outcome, EngineError> {
        let list = self.tool_list().await;
        let (sources, location) =
            self.archive_job_paths(panel, sources, target, |_, _, other| other.clone())?;
        let (archive, under) = self.update_target(&location).await?;
        settings.verify = self.setting_on(VERIFY_UPDATE_KEY).await;
        let kind = JobKind::ArchiveUpdate {
            archive,
            add: sources,
            under,
            remove: Vec::new(),
            stamp: None,
            settings,
        };
        Ok(Outcome::job(self.submit_job(
            JobSpec { kind, options },
            None,
            list,
        )?))
    }

    /// `archive.delete` (RC-110-05): entries of `panel`'s directory inside an archive, gone for
    /// good - each by the index the archive lists it by, a folder with every entry below it, so
    /// a name cleaned for the listing never stands for another entry. The job takes the state of
    /// the archive these indices belong to with it and removes nothing in any other (RC-130-19).
    /// The last copies of a duplicate result only with `delete_last_copies` (RC-130-53).
    pub(crate) async fn archive_delete(
        &self,
        panel: Option<PanelId>,
        entries: &[String],
        options: JobOptions,
        delete_last_copies: bool,
    ) -> Result<Outcome, EngineError> {
        let list = self.tool_list().await;
        let id = self.resolve(panel);
        self.remember_selection(id, entries);
        let (here, targets) = {
            let state = self.state();
            let panel = state.panel(id);
            check_mcp_pin(id, &panel.path)?;
            (panel.path.clone(), sources_of(panel, entries)?)
        };
        let BackendId::Archive { outer, format } = &here.backend else {
            return Err(not_an_archive(&here));
        };
        self.check_changeable(Wants::Delete, *format, outer).await?;
        let fs = self.archive_fs(&here.backend)?;
        if let Some(elsewhere) = targets.iter().find(|to| to.backend != here.backend) {
            return Err(not_an_archive(elsewhere));
        }
        if !delete_last_copies {
            self.keep_last_copies(id, &targets).await?;
        }
        let paths: Vec<&Path> = targets.iter().map(|to| to.path.as_path()).collect();
        let (remove, stamp) = fs.entry_indices(&paths).await?;
        if remove.is_empty() {
            return Err(EngineError::Ops(OpsError::NoSources));
        }
        let settings = UpdateSettings {
            verify: self.setting_on(VERIFY_UPDATE_KEY).await,
            ..UpdateSettings::default()
        };
        let kind = JobKind::ArchiveUpdate {
            archive: (**outer).clone(),
            add: Vec::new(),
            under: String::new(),
            remove,
            stamp: Some(stamp),
            settings,
        };
        Ok(Outcome::job(self.submit_job(
            JobSpec { kind, options },
            None,
            list,
        )?))
    }

    /// The start of an archive job that reads `panel` and writes beside the other panel: `names`
    /// remembered as `panel`'s selection and taken as sources, `target` resolved against the
    /// other panel's location (`default` of the panel, the sources and that location without
    /// one), both panels' folders held to what the MCP write guard judged (RC-080-42).
    fn archive_job_paths(
        &self,
        panel: Option<PanelId>,
        names: &[String],
        target: Option<&str>,
        default: impl FnOnce(&PanelState, &[VfsPath], &VfsPath) -> VfsPath,
    ) -> Result<(Vec<VfsPath>, VfsPath), EngineError> {
        let id = self.resolve(panel);
        self.remember_selection(id, names);
        let state = self.state();
        let from = state.panel(id);
        let other = &state.panel(id.other()).path;
        check_mcp_pin(id, &from.path)?;
        check_mcp_pin(id.other(), other)?;
        let sources = sources_of(from, names)?;
        let target = match target {
            Some(path) => resolve_path(other, path),
            None => default(from, &sources, other),
        };
        Ok((sources, target))
    }

    /// The archive file and the folder inside it that `location` names: a place inside an
    /// archive, an archive file (its root), or a typed path through one (`C:\a.zip\docs`).
    async fn update_target(&self, location: &VfsPath) -> Result<(VfsPath, String), EngineError> {
        let inside = if matches!(location.backend, BackendId::Archive { .. }) {
            location.clone()
        } else if let Ok(Some(root)) = self.archive_root(location).await {
            root
        } else {
            self.through_archive(location)
                .await?
                .ok_or_else(|| not_an_archive(location))?
        };
        let BackendId::Archive { outer, format } = &inside.backend else {
            return Err(not_an_archive(location));
        };
        self.check_changeable(Wants::Modify, *format, outer).await?;
        let under = inside.path.to_string_lossy().replace('\\', "/");
        Ok(((**outer).clone(), under))
    }

    /// `archive.password`: hands the typed password (or none, skip) to the job that asks.
    pub(crate) fn archive_password(
        &self,
        job: JobId,
        password: Option<&SecretParam>,
    ) -> Result<Outcome, EngineError> {
        let password = password.map(|typed| ArchivePassword::new(typed.secret().clone()));
        Ok(Outcome::job(self.inner.ops.answer_password(job, password)?))
    }
}

#[cfg(test)]
#[path = "archive_ops_tests.rs"]
mod tests;
