use super::{BATCH, CAPACITY, FULL, NOT_EMPTY, Tree, WRONG_KIND};
use crate::types::{Failure, FailureKind, Sink, Source};

/// A file in memory.
struct Bytes(Vec<u8>);

impl Source for Bytes {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        let start = (offset as usize).min(self.0.len());
        let end = (start + length as usize).min(self.0.len());
        Ok(self.0[start..end].to_vec())
    }

    fn should_stop(&mut self) -> bool {
        false
    }
}

impl Sink for Vec<u8> {
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure> {
        assert_eq!(offset, self.len() as u64, "front to back");
        self.extend_from_slice(bytes);
        Ok(())
    }
}

fn put(tree: &mut Tree, path: &str, text: &str) {
    tree.write(path, true, &mut Bytes(text.as_bytes().to_vec()))
        .expect("written");
}

fn read(tree: &Tree, path: &str, offset: u64, length: Option<u64>) -> Vec<u8> {
    let mut out = Vec::new();
    tree.read(path, offset, length, &mut out).expect("read");
    out
}

fn names(tree: &Tree, path: &str) -> Vec<String> {
    let (entries, _) = tree.list(path, None).expect("listed");
    entries.into_iter().map(|entry| entry.name).collect()
}

#[test]
fn what_is_written_is_listed_and_read() {
    let mut tree = Tree::default();
    tree.mkdir("/docs").expect("made");
    put(&mut tree, "/docs/a.txt", "hello world");
    assert_eq!(names(&tree, "/"), ["docs", "welcome.txt"]);
    assert_eq!(names(&tree, "/docs"), ["a.txt"]);
    assert_eq!(tree.stat("/docs/a.txt").expect("there").size, Some(11));
    assert!(tree.stat("/").expect("the root").folder);
    assert_eq!(read(&tree, "/docs/a.txt", 0, None), b"hello world");
    assert_eq!(read(&tree, "/docs/a.txt", 6, Some(3)), b"wor");
    assert_eq!(read(&tree, "/docs/a.txt", 99, Some(3)), b"");
}

#[test]
fn a_missing_path_is_not_found_and_a_taken_one_exists() {
    let mut tree = Tree::default();
    let missing = tree.stat("/gone").expect_err("missing");
    assert_eq!(missing.kind, FailureKind::NotFound);
    assert_eq!(
        tree.list("/gone", None).expect_err("missing").kind,
        FailureKind::NotFound
    );
    assert_eq!(
        tree.mkdir("/gone/below").expect_err("no folder").kind,
        FailureKind::NotFound
    );
    let mut new = Bytes(b"new".to_vec());
    let taken = tree
        .write("/welcome.txt", true, &mut new)
        .expect_err("taken");
    assert_eq!(taken.kind, FailureKind::Exists);
    tree.write("/welcome.txt", false, &mut new)
        .expect("replaced");
    assert_eq!(read(&tree, "/welcome.txt", 0, None), b"new");
}

#[test]
fn a_file_that_does_not_fit_is_refused() {
    let mut tree = Tree::default();
    let mut large = Bytes(vec![0; CAPACITY as usize + 1]);
    let full = tree.write("/large", true, &mut large).expect_err("full");
    assert_eq!(full.code.as_deref(), Some(FULL));
    assert!(tree.stat("/large").is_err());
}

#[test]
fn a_large_folder_comes_in_batches() {
    let mut tree = Tree::default();
    tree.mkdir("/many").expect("made");
    for index in 0..BATCH + 1 {
        put(&mut tree, &format!("/many/{index:05}"), "");
    }
    let (first, next) = tree.list("/many", None).expect("the first");
    assert_eq!(first.len(), BATCH);
    let (rest, end) = tree.list("/many", next.as_deref()).expect("the rest");
    assert_eq!(rest.len(), 1);
    assert_eq!(end, None);
}

#[test]
fn only_files_and_empty_folders_are_removed() {
    let mut tree = Tree::default();
    tree.mkdir("/docs").expect("made");
    put(&mut tree, "/docs/a", "x");
    let kept = tree.remove_dir("/docs").expect_err("not empty");
    assert_eq!(kept.code.as_deref(), Some(NOT_EMPTY));
    let folder = tree.remove_file("/docs").expect_err("a folder");
    assert_eq!(folder.code.as_deref(), Some(WRONG_KIND));
    tree.remove_file("/docs/a").expect("removed");
    tree.remove_dir("/docs").expect("removed");
    assert_eq!(names(&tree, "/"), ["welcome.txt"]);
}
