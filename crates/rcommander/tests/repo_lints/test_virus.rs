//! Guards the rule that the anti-virus test pattern (EICAR) lies in no file of the repository
//! (RC-130-60): a scanner would report the checkout, the source archive and the package. The tests
//! that need it put it together at run time (`rc_scan::test_pattern`).

use crate::{files_with, relative, workspace_root};

/// The pattern's beginning, written backwards so that this file does not hold it either.
fn beginning() -> Vec<u8> {
    r"$}7)CC7)^P(45XZP\4[PA@%P!O5X".bytes().rev().collect()
}

#[test]
fn no_file_holds_the_test_pattern() {
    let root = workspace_root();
    let pattern = beginning();
    let mut files = Vec::new();
    // Every file: each name ends in nothing.
    files_with(&root, &[""], &mut files);
    assert!(!files.is_empty(), "expected files");
    let found: Vec<String> = files
        .iter()
        .filter(|path| {
            // Larger ones are measurements and packages, none of them the repository's.
            std::fs::metadata(path).is_ok_and(|meta| meta.len() < 32 * 1024 * 1024)
                && std::fs::read(path).is_ok_and(|bytes| holds(&bytes, &pattern))
        })
        .map(|path| relative(&root, path))
        .collect();
    assert!(
        found.is_empty(),
        "the anti-virus test pattern lies in:\n  {}",
        found.join("\n  ")
    );
}

fn holds(bytes: &[u8], pattern: &[u8]) -> bool {
    bytes.windows(pattern.len()).any(|window| window == pattern)
}

#[test]
fn a_file_with_the_pattern_is_found() {
    let pattern = beginning();
    assert_eq!(pattern.first(), Some(&b'X'));
    let file = [b"text ".as_slice(), &pattern, b" text"].concat();
    assert!(holds(&file, &pattern));
    assert!(!holds(&file[..file.len() - 6], &pattern));
}
