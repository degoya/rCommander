//! The formats the pack dialog offers: the built-in ones, and those of the installed packer
//! plugins that pack (RC-120-40), asked of the engine once the dialog is open - listing the
//! plugins reads their packages, which no key waits for.

use iced::Task;
use rc_engine::{Engine, PackFormat, PluginFormatInfo};

use super::{ArchiveMsg, FormatChoice, PackDialog, wrap};
use crate::app::Effect;

/// Asks for the plugins' formats; the answer comes as [`ArchiveMsg::Plugins`].
pub(super) fn ask(engine: Engine) -> Effect {
    let formats = async move { engine.packer_formats().await };
    Effect::Task(Task::perform(formats, |formats| {
        wrap(ArchiveMsg::Plugins(formats))
    }))
}

/// Whether `format` takes the options of the built-in ones: a solid block, links stored as
/// links. A plugin is told the level, if its manifest names it, and nothing else.
pub(super) fn built_in(format: PackFormat) -> bool {
    !matches!(format, PackFormat::Plugin { .. })
}

impl PackDialog {
    /// The plugins' formats came: those that pack are offered.
    pub(super) fn offer(&mut self, mut formats: Vec<PluginFormatInfo>) {
        formats.retain(|info| info.pack);
        self.plugins = formats;
    }

    /// Every format the pick list shows.
    pub(super) fn formats(&self) -> Vec<FormatChoice> {
        let plugins = self.plugins.iter().map(|info| PackFormat::Plugin {
            format: info.format,
        });
        PackFormat::ALL
            .into_iter()
            .chain(plugins)
            .map(FormatChoice)
            .collect()
    }

    /// What the engine said about the plugin of `format`; `None` for a built-in one, and until
    /// the answer came.
    fn plugin(&self, format: PackFormat) -> Option<&PluginFormatInfo> {
        self.plugins.iter().find(|info| {
            format
                == PackFormat::Plugin {
                    format: info.format,
                }
        })
    }

    /// Whether the level is shown: always for a built-in format, for a plugin's when its manifest
    /// names the feature (RC-130-05).
    pub(super) fn has_level(&self) -> bool {
        let format = self.settings.format;
        built_in(format) || self.plugin(format).is_some_and(|info| info.level)
    }

    /// The ending of an archive of `format`: a plugin's is its manifest's.
    fn ending(&self, format: PackFormat) -> String {
        self.plugin(format).map_or_else(
            || format.extension().to_owned(),
            |info| info.extension.clone(),
        )
    }

    /// Takes `format`; the archive's ending changes with it.
    pub(super) fn take_format(&mut self, format: PackFormat) {
        let old = format!(".{}", self.ending(self.settings.format));
        if !self.settings.each_own_archive
            && let Some(stem) = self.name.strip_suffix(&old)
        {
            self.name = format!("{stem}.{}", self.ending(format));
        }
        self.settings.format = format;
    }
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
