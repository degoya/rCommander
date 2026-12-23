//! Writing through a packer plugin (RC-120-40): what a job of `rc-ops` hands over
//! ([`PluginWrite`]) as the plugin host takes it, and which installed packers write what.
//!
//! Nothing is decided here: the job opened the target and the sources, sets the size limit and
//! lists the new archive before it takes a place; the host checks the manifest's `features`, holds the
//! target to the limit and the call to its idle deadline.

use std::{io, path::Path, sync::Arc, time::SystemTime};

use async_trait::async_trait;
use rc_plugin_api::{
    SourceInfo,
    packer::{EntryKind, PackEntry, PackOptions, PackerFeature},
};
use rc_plugin_host::{
    DeleteRequest, PackRequest, PackSources, PackerPlugin, PackerSection, SinkWriter, SourceReader,
    codes,
};
use rc_vfs::{
    PluginChange, PluginFormat, PluginFormatInfo, PluginMember, PluginSource, PluginSources,
    PluginTarget, PluginWrite, VfsError,
};

use super::{READ_ONLY, vfs_error};
use crate::Engine;

impl Engine {
    /// The formats of the installed, enabled packers with what each does beside reading: the
    /// pack dialog offers those that pack, `archives_pack` takes their names.
    pub async fn packer_formats(&self) -> Vec<PluginFormatInfo> {
        let packers = self.packers().await;
        let mut formats: Vec<PluginFormatInfo> = Vec::with_capacity(packers.len());
        for package in packers.iter() {
            let Some(section) = &package.manifest.packer else {
                continue;
            };
            let ending = package.manifest.matching.extensions.first();
            // Of two packers of one format the first is the one asked (`packer_of`).
            if let Some(info) = info(section, ending)
                && !formats.iter().any(|known| known.format == info.format)
            {
                formats.push(info);
            }
        }
        formats
    }
}

fn info(section: &PackerSection, ending: Option<&String>) -> Option<PluginFormatInfo> {
    let has = |feature: PackerFeature| section.features.contains(&feature);
    Some(PluginFormatInfo {
        format: PluginFormat::new(&section.format)?,
        extension: ending.unwrap_or(&section.format).clone(),
        pack: has(PackerFeature::Pack),
        modify: has(PackerFeature::Modify),
        delete: has(PackerFeature::Delete),
        level: has(PackerFeature::Level),
    })
}

/// Runs one write in `plugin`; the bytes that reached the target.
pub(super) async fn run(
    plugin: &PackerPlugin,
    archive: &Path,
    write: PluginWrite,
) -> Result<u64, VfsError> {
    let target: Box<dyn SinkWriter> = Box::new(Target(write.target));
    let written = match write.change {
        PluginChange::Pack {
            base,
            members,
            sources,
            level,
        } => {
            let request = PackRequest {
                target,
                target_limit: write.target_limit,
                base: base.map(source),
                entries: members.into_iter().map(entry).collect(),
                sources: Box::new(Sources(sources)),
                options: PackOptions {
                    level,
                    password: None,
                },
            };
            Box::pin(plugin.pack(request, write.cancel)).await
        }
        PluginChange::Delete { base, indices } => {
            let request = DeleteRequest {
                base: source(base),
                target,
                target_limit: write.target_limit,
                indices,
            };
            Box::pin(plugin.delete(request, write.cancel)).await
        }
    };
    written.map_err(|failure| {
        if failure.code() == Some(codes::PLUGIN_OUTPUT_TOO_LARGE) {
            return VfsError::ArchiveLimit {
                path: archive.to_path_buf(),
                limit: "size of the new archive",
            };
        }
        vfs_error(&failure, archive, false)
    })
}

fn rfc3339(time: SystemTime) -> Option<String> {
    jiff::Timestamp::try_from(time)
        .ok()
        .map(rc_update::time::rfc3339_offset)
}

fn entry(member: PluginMember) -> PackEntry {
    PackEntry {
        path: member.path,
        kind: if member.dir {
            EntryKind::Folder
        } else {
            EntryKind::File
        },
        size: member.size,
        modified: member.modified.and_then(rfc3339),
        attributes: if member.readonly { READ_ONLY } else { 0 },
    }
}

fn source(file: Arc<dyn PluginSource>) -> Arc<dyn SourceReader> {
    Arc::new(Source(file))
}

struct Source(Arc<dyn PluginSource>);

#[async_trait]
impl SourceReader for Source {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            name: self.0.name().to_owned(),
            size: self.0.size(),
            modified: self.0.modified().and_then(rfc3339),
        }
    }

    async fn read_at(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        self.0.read_at(offset, length).await
    }
}

struct Sources(Box<dyn PluginSources>);

#[async_trait]
impl PackSources for Sources {
    async fn open(&mut self, index: u32) -> io::Result<Arc<dyn SourceReader>> {
        let index = usize::try_from(index).map_err(io::Error::other)?;
        Ok(source(self.0.open(index).await?))
    }
}

struct Target(Box<dyn PluginTarget>);

#[async_trait]
impl SinkWriter for Target {
    async fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        self.0.write_at(offset, bytes).await
    }

    async fn sync(&mut self) -> io::Result<()> {
        self.0.sync().await
    }
}
