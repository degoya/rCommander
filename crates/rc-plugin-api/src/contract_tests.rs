//! The package line of the contract names the version a manifest's `api_version` is checked
//! against. That the worlds are the design's, byte for byte, is `tests/design.rs`.

use super::{API_VERSION, PACKAGE, WIT};

#[test]
fn the_package_line_names_the_api_version() {
    assert!(WIT.contains(&format!("package {PACKAGE}@{API_VERSION};")));
    // The viewer, since 0.3.0 the secret source, since 0.4.0 the inventory, since 0.6.0 the
    // compare plugin (RC-100-41) and since 0.7.0 the packer (RC-120-40)
    // and since 0.8.0 the content plugin (RC-120-42), since 0.9.0 the file system and the
    // connection (RC-120-41, RC-130-09); the others come with their stages. 0.5.0 and 0.9.0 add
    // functions to the secret source, 0.10.0 some to the tree of files, no world (RC-100-38,
    // RC-130-11, RC-130-13).
    assert_eq!(WIT.matches("\nworld ").count(), 8);
}
