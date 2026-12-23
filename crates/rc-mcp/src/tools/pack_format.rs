//! The format of `archives_pack`: a built-in one, or that of an installed packer plugin
//! (RC-120-40). The schema can list only the first kind, so what no list names is judged here,
//! before the gate as the other arguments are (`arguments.rs`): nobody is asked to allow a call
//! that cannot run.

use rc_engine::{Engine, PackFormat, PluginFormat};
use rmcp::model::CallToolResult;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::answer::error_result;

/// The names of the built-in formats.
const BUILT_IN: [(&str, PackFormat); 7] = [
    ("zip", PackFormat::Zip),
    ("7z", PackFormat::SevenZ),
    ("tar", PackFormat::Tar),
    ("tar_gz", PackFormat::TarGz),
    ("tar_xz", PackFormat::TarXz),
    ("tar_bz2", PackFormat::TarBz2),
    ("tar_zst", PackFormat::TarZst),
];

/// The archive format of `archives_pack`, zip when omitted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct FormatArg(PackFormat);

impl TryFrom<String> for FormatArg {
    type Error = &'static str;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let built_in = BUILT_IN.iter().find(|(known, _)| *known == name);
        built_in
            .map(|(_, format)| *format)
            .or_else(|| PluginFormat::new(&name).map(|format| PackFormat::Plugin { format }))
            .map(Self)
            .ok_or("no archive format")
    }
}

impl From<FormatArg> for PackFormat {
    fn from(arg: FormatArg) -> Self {
        arg.0
    }
}

/// The refusal of a call of `tool` whose `format` nothing here packs: neither built in nor that
/// of an installed, enabled packer plugin (`invalid_params`), or that of one that only reads
/// (`packer_feature_missing`), as is a `level` for one that knows none (RC-130-05). `None` for
/// every other call.
pub(crate) async fn refuse_pack_format(
    engine: &Engine,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
) -> Option<CallToolResult> {
    if tool != "archives_pack" {
        return None;
    }
    let arguments = arguments?;
    let format = arguments.get("format")?.as_str()?;
    if BUILT_IN.iter().any(|(known, _)| *known == format) {
        return None;
    }
    let formats = engine.packer_formats().await;
    match formats.iter().find(|info| info.format.as_str() == format) {
        Some(info) if info.pack => {
            let level = arguments.get("level").is_some_and(|level| !level.is_null());
            (level && !info.level).then(|| {
                error_result(
                    "packer_feature_missing",
                    &format!(
                        "the packer plugin of {} knows no compression level: leave level out; \
                         nothing was done",
                        info.format.as_str()
                    ),
                )
            })
        }
        Some(info) => Some(error_result(
            "packer_feature_missing",
            &format!(
                "the packer plugin of {} reads such archives and does not write new ones; \
                 nothing was done",
                info.format.as_str()
            ),
        )),
        None => {
            let plugins: Vec<&str> = formats
                .iter()
                .filter(|info| info.pack)
                .map(|info| info.format.as_str())
                .collect();
            let listed = BUILT_IN.iter().map(|(known, _)| *known);
            let all: Vec<&str> = listed.chain(plugins).collect();
            Some(error_result(
                "invalid_params",
                &format!(
                    "archives_pack: format is not one of {}; nothing was done",
                    all.join(", ")
                ),
            ))
        }
    }
}

#[cfg(test)]
#[path = "pack_format_tests.rs"]
mod tests;
