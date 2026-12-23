use super::{
    BATCH, CAPACITY, ENLARGE, FULL, INTO_ITSELF, MAX_CAPACITY, NOT_EMPTY, Tree, VERSION_CHANGED,
    WRONG_KIND,
};
use crate::types::{Ask, Failure, FailureKind, Sink, Source, WriteMode};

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

/// Nobody there to answer.
struct Nobody;

impl Ask for Nobody {
    fn confirm(&mut self, _code: &str, _params: &[(&str, &str)]) -> bool {
        false
    }
}

/// A person who says yes, and what they were asked.
#[derive(Default)]
struct Agrees(Vec<String>);

impl Ask for Agrees {
    fn confirm(&mut self, code: &str, params: &[(&str, &str)]) -> bool {
        assert_eq!(code, ENLARGE);
        self.0
            .extend(params.iter().map(|(key, value)| format!("{key}={value}")));
        true
    }
}

fn put(tree: &mut Tree, path: &str, text: &str) {
    let mut src = Bytes(text.as_bytes().to_vec());
    tree.write(path, WriteMode::CreateNew, &mut src, &mut Nobody)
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
        .write("/welcome.txt", WriteMode::CreateNew, &mut new, &mut Nobody)
        .expect_err("taken");
    assert_eq!(taken.kind, FailureKind::Exists);
    tree.write("/welcome.txt", WriteMode::Truncate, &mut new, &mut Nobody)
        .expect("replaced");
    assert_eq!(read(&tree, "/welcome.txt", 0, None), b"new");
}

#[test]
fn a_file_that_does_not_fit_is_refused_unless_the_person_lets_the_tree_grow() {
    let mut tree = Tree::default();
    let new = WriteMode::CreateNew;
    let mut large = Bytes(vec![0; CAPACITY as usize + 1]);
    let full = tree
        .write("/large", new, &mut large, &mut Nobody)
        .expect_err("full");
    assert_eq!(full.code.as_deref(), Some(FULL));
    assert!(tree.stat("/large").is_err());

    let mut person = Agrees::default();
    tree.write("/large", new, &mut large, &mut person)
        .expect("it grew");
    assert_eq!(person.0, ["size=5"]);
    assert!(tree.free() < MAX_CAPACITY - CAPACITY);
    // Past the most it holds there is nothing to ask.
    let full = tree
        .write("/second", new, &mut large, &mut person)
        .expect_err("full");
    assert_eq!(full.code.as_deref(), Some(FULL));
    assert_eq!(person.0.len(), 1);
}

#[test]
fn an_append_goes_on_where_the_file_ends() {
    let mut tree = Tree::default();
    put(&mut tree, "/a", "hello ");
    let mut rest = Bytes(b"world".to_vec());
    tree.write("/a", WriteMode::Append, &mut rest, &mut Nobody)
        .expect("continued");
    assert_eq!(read(&tree, "/a", 0, None), b"hello world");
    let missing = tree
        .write("/b", WriteMode::Append, &mut rest, &mut Nobody)
        .expect_err("nothing to go on with");
    assert_eq!(missing.kind, FailureKind::NotFound);
}

#[test]
fn a_folder_is_renamed_with_everything_in_it() {
    let mut tree = Tree::default();
    tree.mkdir("/docs").expect("made");
    tree.mkdir("/docs2").expect("made");
    put(&mut tree, "/docs/a", "x");
    tree.rename("/docs", "/old", false).expect("renamed");
    assert_eq!(names(&tree, "/"), ["docs2", "old", "welcome.txt"]);
    assert_eq!(read(&tree, "/old/a", 0, None), b"x");
    let inside = tree.rename("/old", "/old/b", false).expect_err("itself");
    assert_eq!(inside.code.as_deref(), Some(INTO_ITSELF));
    let taken = tree
        .rename("/old/a", "/welcome.txt", false)
        .expect_err("taken");
    assert_eq!(taken.kind, FailureKind::Exists);
    tree.rename("/old/a", "/welcome.txt", true)
        .expect("replaced");
    assert_eq!(read(&tree, "/welcome.txt", 0, None), b"x");
    assert!(names(&tree, "/old").is_empty());
}

#[test]
fn a_time_is_kept_as_it_was_set() {
    let mut tree = Tree::default();
    assert_eq!(tree.stat("/welcome.txt").expect("there").modified, None);
    let time = "2025-11-19T10:00:00+00:00";
    tree.set_mtime("/welcome.txt", time.to_owned())
        .expect("set");
    let entry = tree.stat("/welcome.txt").expect("there");
    assert_eq!(entry.modified.as_deref(), Some(time));
    assert!(tree.set_mtime("/gone", time.to_owned()).is_err());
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

#[test]
fn every_write_is_another_version() {
    let mut tree = Tree::salted(&[0xa5, 1]);
    assert_eq!(tree.version("/"), Ok(None));
    let first = tree.version("/welcome.txt").expect("there");
    let first = first.expect("a file has one");
    assert_eq!(first, "a501-0");
    put(&mut tree, "/a", "one");
    let mut same = Bytes(b"one".to_vec());
    let before = tree.version("/a").expect("there").expect("a version");
    tree.write("/a", WriteMode::Truncate, &mut same, &mut Nobody)
        .expect("replaced");
    let changed = tree.still("/a", &before).expect_err("another one");
    assert_eq!(changed.code.as_deref(), Some(VERSION_CHANGED));
    // A rename changes no contents.
    let now = tree.version("/a").expect("there").expect("a version");
    tree.rename("/a", "/b", false).expect("renamed");
    tree.still("/b", &now).expect("the same");
    let gone = tree.still("/a", &now).expect_err("gone");
    assert_eq!(gone.kind, FailureKind::NotFound);
}
