//! A rebuilt source's files on the disk: whole, or not at all.

use std::sync::mpsc;

use tempfile::TempDir;

use super::*;
use crate::platform::virtual_files::tests::{Entry, Fake, Gives, encode, file, folder};

fn run(source: &dyn Source) -> (TempDir, Result<Stored, StoreError>) {
    let root = tempfile::tempdir().expect("temp dir");
    let stored = store(source, &root.path().join("1"), &Arc::default(), &|_| {});
    (root, stored)
}

/// The folder of the transfer is gone.
fn left_nothing(root: &TempDir) -> bool {
    fs::read_dir(root.path()).expect("root").next().is_none()
}

/// A source of one file `a.txt` that states `stated` and gives `gives`.
fn one(stated: Option<u64>, gives: Gives) -> Fake {
    Fake {
        list: encode(&[file("a.txt", stated)]),
        gives: [(0, gives)].into(),
        ..Fake::default()
    }
}

#[test]
fn folders_come_along_and_only_the_top_is_handed_on() {
    let written = Entry {
        written: Some(133_000_000_000_000_000),
        ..file("dir\\sub\\b.txt", 2)
    };
    let source = Fake::of(&[
        (folder("dir"), b""),
        (written, b"bb"),
        (folder("dir\\empty"), b""),
        (file("a.txt", 3), b"aaa"),
        (file("Zero.txt", 0), b""),
    ]);
    let root = tempfile::tempdir().expect("temp dir");
    let at = root.path().join("1");
    let (progress, marked) = (
        Arc::new(Progress::default()),
        std::cell::RefCell::new(Vec::new()),
    );
    let stored = store(&source, &at, &progress, &|path| {
        marked.borrow_mut().push(path.to_path_buf());
    })
    .expect("stored");
    assert_eq!(
        stored.paths,
        [at.join("dir"), at.join("a.txt"), at.join("Zero.txt")]
    );
    assert_eq!(stored.refused, 0);
    assert_eq!(fs::read(at.join("a.txt")).expect("a"), b"aaa");
    assert_eq!(fs::read(at.join("Zero.txt")).expect("zero"), b"");
    let deep = at.join("dir").join("sub").join("b.txt");
    assert_eq!(fs::read(&deep).expect("b"), b"bb");
    assert_eq!(
        fs::metadata(&deep).expect("b").modified().ok(),
        rc_vfs::file_time(133_000_000_000_000_000)
    );
    assert!(at.join("dir").join("empty").is_dir());
    assert_eq!(marked.borrow().len(), 3, "each file, no folder");
    assert_eq!(progress.now(), (3, 3, 5));
}

#[test]
fn the_sizes_bound_and_check_what_is_read() {
    let stream = |len: usize, own| Gives::Stream(vec![b'x'; len], own);
    let block = |len: usize| Gives::Block(vec![b'x'; len]);
    // What the list states, what the source gives, what is on the disk: `None` for refused.
    let cases = [
        (Some(3), stream(3, None), Some(3)),
        (Some(3), stream(4, None), None),
        (Some(3), stream(2, None), None),
        (Some(0), stream(1, None), None),
        (None, stream(200_000, None), Some(200_000)),
        // The stream's own size stands where the list is wrong.
        (Some(9), stream(4, Some(4)), Some(4)),
        (Some(2), stream(4, Some(4)), Some(4)),
        (Some(9), stream(5, Some(4)), None),
        // A stream that says 0 says nothing.
        (None, stream(5, Some(0)), Some(5)),
        // Memory is rounded up; the list says where the file ends.
        (Some(3), block(16), Some(3)),
        (None, block(16), Some(16)),
        (Some(17), block(16), None),
        (Some(300_000), block(300_001), Some(300_000)),
    ];
    for (at, (stated, gives, expected)) in cases.into_iter().enumerate() {
        let (root, stored) = run(&one(stated, gives));
        match expected {
            Some(len) => {
                let path = &stored.expect("stored").paths[0];
                assert_eq!(fs::metadata(path).expect("file").len(), len, "case {at}");
            }
            None => {
                assert_eq!(stored, Err(StoreError::Size("a.txt".into())), "case {at}");
                assert!(left_nothing(&root), "case {at}");
            }
        }
    }
}

#[test]
fn a_failure_in_the_middle_leaves_nothing() {
    for (gives, error) in [
        (
            Gives::Breaks(b"half".to_vec()),
            StoreError::Source("b.txt".into()),
        ),
        (Gives::Fails, StoreError::Source("b.txt".into())),
    ] {
        let mut source = Fake::of(&[(file("a.txt", 1), b"a"), (file("b.txt", 8), b"")]);
        source.gives.insert(1, gives);
        let (root, stored) = run(&source);
        assert_eq!(stored, Err(error));
        assert!(left_nothing(&root));
    }
}

#[test]
fn what_has_no_bytes_is_left_out_and_counted() {
    let mut source = Fake::of(&[
        (file("mail.msg", None), b""),
        (file("..\\out.txt", 1), b"o"),
        (file("a.txt", 1), b"a"),
    ]);
    source.gives.insert(0, Gives::OtherForm);
    let (root, stored) = run(&source);
    let stored = stored.expect("stored");
    assert_eq!(stored.refused, 2);
    assert_eq!(stored.paths, [root.path().join("1").join("a.txt")]);
    assert_eq!(fs::read_dir(root.path()).expect("root").count(), 1);
}

#[test]
fn a_cancel_stops_and_leaves_nothing() {
    let root = tempfile::tempdir().expect("temp dir");
    let progress = Arc::new(Progress::default());
    progress.cancel();
    let source = Fake::of(&[(file("a.txt", 1), b"a")]);
    let stored = store(&source, &root.path().join("1"), &progress, &|_| {});
    assert_eq!(stored, Err(StoreError::Cancelled));
    assert!(left_nothing(&root));
    // Between two files.
    let progress = Arc::new(Progress::default());
    let source = Fake::of(&[(file("a.txt", 1), b"a"), (file("b.txt", 1), b"b")]);
    let stored = store(&source, &root.path().join("2"), &progress, &|_| {
        progress.cancel();
    });
    assert_eq!(stored, Err(StoreError::Cancelled));
    assert!(left_nothing(&root));
}

#[test]
fn a_list_that_is_none_makes_no_folder() {
    let (root, stored) = run(&Fake::default());
    assert_eq!(stored, Err(StoreError::NoList));
    assert!(left_nothing(&root));
    let (_go, until) = mpsc::channel::<()>();
    let many = Fake {
        list: u32::MAX.to_le_bytes().to_vec(),
        hang: Some(until).into(),
        ..Fake::default()
    };
    assert_eq!(run(&many).1, Err(StoreError::TooMany));
}

#[test]
fn whole_mails_are_stored_beside_files() {
    let mut source = Fake::of(&[
        (file("Re.msg", Some(9)), b""),
        (file("Re.msg", None), b""),
        (file("RE: 1/2.msg", None), b""),
        // An attached mail comes as a file's bytes; its second one is a name taken twice.
        (file("sub\\att.msg", 3), b"att"),
        (file("SUB\\att.msg", 3), b"att"),
        (file("chart", None), b""),
    ]);
    source.gives.insert(0, Gives::Mail(b"one", 1));
    source.gives.insert(1, Gives::Mail(b"two", 2));
    source.gives.insert(2, Gives::Mail(b"3", 1));
    source.gives.insert(5, Gives::NoMail);
    let (root, stored) = run(&source);
    let stored = stored.expect("stored");
    let at = root.path().join("1");
    assert_eq!(
        stored.paths,
        ["Re.msg", "Re (2).msg", "RE_ 1_2.msg", "sub"].map(|name| at.join(name))
    );
    assert_eq!(stored.refused, 2);
    // The size a list states for a mail is no file's size, and is not checked.
    assert_eq!(fs::read(at.join("Re.msg")).expect("one"), b"one");
    assert_eq!(fs::read(at.join("Re (2).msg")).expect("two"), b"twotwo");
    assert_eq!(fs::read_dir(&at).expect("folder").count(), 4);
}

#[test]
fn a_mail_over_the_limit_leaves_nothing() {
    let mut source = Fake::of(&[(file("a.txt", 1), b"a"), (file("big.msg", None), b"")]);
    // Its first write ends right over the limit.
    source
        .gives
        .insert(1, Gives::Mail(b"x", mail::MAX_MAIL + 1));
    let (root, stored) = run(&source);
    assert_eq!(stored, Err(StoreError::TooLarge("big.msg".into())));
    assert!(left_nothing(&root));
}
