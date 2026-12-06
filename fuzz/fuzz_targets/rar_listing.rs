//! UnRAR's technical listing of a RAR archive (`rc_vfs::parse_rar_listing`, `doc(hidden)` for the
//! target, RC-120-08): whatever the program prints - a damaged archive, a translated UnRAR, a
//! name made to look like a label - every entry that comes out has a name, and a name is never
//! more than one line of the input.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    for entry in rc_vfs::parse_rar_listing(&text) {
        assert!(!entry.name.is_empty(), "an entry without a name");
        assert!(
            !entry.name.contains('\n'),
            "the name {:?} spans lines",
            entry.name
        );
        assert!(
            entry.name.len() <= text.len(),
            "a name longer than the listing"
        );
    }
});
