use std::path::{Path, PathBuf};

use super::{case_path, is_temp_name, pack_job, pack_path, part_path, save_path, system_copy_path};

#[test]
fn a_part_file_sits_beside_its_target() {
    assert_eq!(
        part_path(Path::new("/up/big.bin")),
        PathBuf::from("/up/big.bin.rcpart")
    );
}

/// RC-120-12: a name of 249 to 255 bytes plus `.rcpart` would pass NAME_MAX; it keeps its
/// start, cut between characters, and a hash of the whole name, and stays a part to resume.
#[test]
fn a_part_or_packing_name_never_passes_255_bytes() {
    let long = format!("{}.bin", "\u{e4}".repeat(125));
    let other = format!("{}.dat", "\u{e4}".repeat(125));
    let dir = Path::new("/up");
    let names = [
        part_path(&dir.join(&long)),
        part_path(&dir.join(&other)),
        pack_path(&dir.join(&long), 12_345),
    ]
    .map(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    for name in &names {
        assert!(name.len() <= 255, "{} bytes: {name}", name.len());
        assert!(is_temp_name(name), "{name}");
        assert!(name.contains('~'), "{name}");
    }
    assert!(names[0].ends_with(".rcpart") && names[0].starts_with("\u{e4}"));
    assert!(names[2].starts_with(".\u{e4}") && names[2].ends_with(".12345.rcpart"));
    assert_ne!(names[0], names[1], "two long names, two part files");
    assert_eq!(part_path(&dir.join(&long)), part_path(&dir.join(&long)));
    let fits = "a".repeat(248);
    assert_eq!(
        part_path(&dir.join(&fits)),
        dir.join(format!("{fits}.rcpart")),
        "a name that fits stays as it was"
    );
}

#[test]
fn the_temporary_archive_is_hidden_beside_the_target() {
    assert_eq!(
        pack_path(Path::new("/out/site.zip"), 7),
        PathBuf::from("/out/.site.zip.7.rcpart")
    );
}

#[test]
fn a_system_copy_is_hidden_beside_its_target_and_never_a_part_to_continue() {
    let temp = system_copy_path(Path::new("/up/big.bin"), 7);
    assert_eq!(temp, PathBuf::from("/up/.big.bin.7.rcpart"));
    assert_ne!(temp, part_path(Path::new("/up/big.bin")));
    assert!(is_temp_name(".big.bin.7.rcpart"));
}

#[test]
fn a_case_rename_parks_under_a_hidden_name_in_the_same_directory() {
    let temp = case_path(Path::new("/d"), 0xab, 3);
    assert_eq!(temp.parent(), Some(Path::new("/d")));
    let name = temp
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        name.starts_with(".rc-tmp-") && name.ends_with("-ab-3"),
        "{name}"
    );
}

#[test]
fn every_scheme_is_known_as_a_temporary_name() {
    let case = case_path(Path::new("/d"), 1, 2);
    let case = case
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    for name in [
        "big.bin.rcpart",
        super::probe_name().as_str(),
        ".site.zip.7.rcpart",
        case.as_deref().unwrap_or_default(),
        ".rc-rename-t-1",
        ".rc-rename-4",
    ] {
        assert!(is_temp_name(name), "{name:?}");
    }
    for name in ["big.bin", "notes.rcpart.txt", ".rc-temp", "rc-tmp-1"] {
        assert!(!is_temp_name(name), "{name:?}");
    }
}

/// RC-100-94: the compare window's save goes beside the file, under a name the sweeps know.
#[test]
fn a_save_writes_beside_its_file_under_a_temporary_name() {
    let temp = save_path(Path::new("/docs/notes.txt"), 0x2a);
    assert_eq!(temp.parent(), Some(Path::new("/docs")));
    let name = temp
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(name.ends_with("-2a-save"), "{name}");
    assert!(is_temp_name(&name), "{name}");
}

/// RC-110-05: the temporary archive of any earlier job is known as the archive's own - a long
/// name shortened as well - and nothing else is.
#[test]
fn a_leftover_temporary_archive_is_known_by_its_archive() {
    let archive = Path::new("/out/site.zip");
    for job in [1, 7, 12_345, u64::MAX] {
        let temp = pack_path(archive, job);
        let name = temp.file_name().unwrap_or_default();
        assert_eq!(pack_job(archive, name), Some(job), "{temp:?}");
    }
    let long = PathBuf::from("/out").join(format!("{}.zip", "n".repeat(300)));
    let temp = pack_path(&long, 42);
    assert_eq!(
        pack_job(&long, temp.file_name().unwrap_or_default()),
        Some(42)
    );
    for other in [
        ".site.zip.rcpart",
        ".site.zip.x.rcpart",
        ".site.zip.07.rcpart",
        ".site.zip.7",
        "site.zip.rcpart",
        ".other.zip.7.rcpart",
        ".site.zip.7.rcpart.bak",
    ] {
        assert_eq!(pack_job(archive, other.as_ref()), None, "{other}");
    }
}
