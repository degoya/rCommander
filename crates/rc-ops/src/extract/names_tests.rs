use super::{folder_name, without_ending};

#[test]
fn the_own_folder_drops_the_archive_endings() {
    assert_eq!(folder_name("photos.zip"), "photos");
    assert_eq!(folder_name("site.tar.gz"), "site");
    assert_eq!(folder_name("Backup.TAR.ZST"), "Backup");
    assert_eq!(folder_name("v1.2.7z"), "v1.2");
    assert_eq!(folder_name("readme.txt.gz"), "readme.txt");
    // Nothing but an ending: the name stays.
    assert_eq!(folder_name(".zip"), ".zip");
}

#[test]
fn a_plugins_ending_is_cut_too() {
    assert_eq!(
        without_ending("Kernel.CPIO", "cpio").as_deref(),
        Some("Kernel")
    );
    assert_eq!(without_ending("a.b.cpio", "cpio").as_deref(), Some("a.b"));
    assert_eq!(without_ending(".cpio", "cpio"), None);
    assert_eq!(without_ending("cpio", "cpio"), None);
    assert_eq!(without_ending("kernel.zip", "cpio"), None);
}
