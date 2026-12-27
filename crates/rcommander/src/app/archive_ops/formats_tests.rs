use rc_engine::{PackFormat, PackSettings, PanelId, PluginFormat, PluginFormatInfo, VfsPath};

use super::super::{FormatChoice, PackDialog, PackStep};
use super::built_in;

fn info(name: &str, extension: &str, pack: bool) -> PluginFormatInfo {
    PluginFormatInfo {
        format: PluginFormat::new(name).expect("a format"),
        extension: extension.to_owned(),
        pack,
        modify: false,
        delete: false,
        level: false,
    }
}

fn dialog() -> PackDialog {
    PackDialog {
        panel: PanelId::Left,
        sources: vec!["notes.txt".to_owned()],
        name: "/out/notes.zip".to_owned(),
        settings: PackSettings::default(),
        step: PackStep::Editing,
        base: VfsPath::local("/out"),
        adding: false,
        plugins: Vec::new(),
        folders: Vec::new(),
        error: None,
    }
}

/// Acceptance: the dialog offers the formats of the packers that pack, and the ending is the
/// manifest's.
#[test]
fn the_formats_of_packers_that_pack_are_offered() {
    let mut pack = dialog();
    assert_eq!(pack.formats().len(), PackFormat::ALL.len());
    pack.offer(vec![info("cpio", "cpio", true), info("lha", "lzh", false)]);
    let cpio = PackFormat::Plugin {
        format: PluginFormat::new("cpio").expect("a format"),
    };
    let formats = pack.formats();
    assert_eq!(formats.len(), PackFormat::ALL.len() + 1);
    assert_eq!(formats.last(), Some(&FormatChoice(cpio)));
    assert_eq!(FormatChoice(cpio).to_string(), "cpio");
    assert!(!built_in(cpio) && built_in(PackFormat::Tar));
}

#[test]
fn the_ending_follows_the_format_there_and_back() {
    let mut pack = dialog();
    pack.offer(vec![info("ar_pack", "ar", true)]);
    let format = PackFormat::Plugin {
        format: PluginFormat::new("ar_pack").expect("a format"),
    };
    pack.take_format(format);
    assert_eq!(pack.name, "/out/notes.ar");
    pack.take_format(PackFormat::TarGz);
    assert_eq!(pack.name, "/out/notes.tar.gz");
    // A name of the person's own stays.
    pack.name = "/out/backup".to_owned();
    pack.take_format(format);
    assert_eq!(pack.name, "/out/backup");
    assert_eq!(pack.settings.format, format);
}

/// Acceptance (RC-130-05): the level is shown where it changes something - every built-in format,
/// and a plugin's whose manifest names it - and stays hidden until the engine said so.
#[test]
fn the_level_is_shown_only_where_it_counts() {
    let mut pack = dialog();
    assert!(pack.has_level());
    let plugin = |name| PackFormat::Plugin {
        format: PluginFormat::new(name).expect("a format"),
    };
    pack.take_format(plugin("lzh"));
    assert!(!pack.has_level(), "not known yet");
    let packs_harder = PluginFormatInfo {
        level: true,
        ..info("lzh", "lzh", true)
    };
    pack.offer(vec![info("cpio", "cpio", true), packs_harder]);
    assert!(pack.has_level());
    pack.take_format(plugin("cpio"));
    assert!(!pack.has_level());
    pack.take_format(PackFormat::Zip);
    assert!(pack.has_level());
}
