//! The names of mails, and the file one is written to.

use super::*;

fn mail(path: &str, mail_only: bool) -> Item {
    Item {
        index: 0,
        path: path.into(),
        folder: false,
        size: None,
        modified: None,
        mail_only,
    }
}

#[test]
fn a_subject_becomes_one_plain_name() {
    let long = "\u{fc}".repeat(200);
    let cases = [
        ("Offer 2026.msg", 1, "Offer 2026.msg"),
        ("RE: Offer 1/2?.msg", 1, "RE_ Offer 1_2_.msg"),
        ("Hello.MSG", 1, "Hello.msg"),
        ("..\\..\\evil.msg", 1, ".._.._evil.msg"),
        ("C:\\x.msg", 1, "C__x.msg"),
        ("a\u{202e}gsm.exe.msg", 1, "a_gsm.exe.msg"),
        ("x.txt:stream.msg", 1, "x.txt_stream.msg"),
        ("con.msg", 1, "_con.msg"),
        ("  See you...  .msg", 1, "See you.msg"),
        (".msg", 1, "mail.msg"),
        ("... .msg", 1, "mail.msg"),
        ("", 1, "mail.msg"),
        ("no extension", 1, "no extension.msg"),
        ("Re.msg", 2, "Re (2).msg"),
    ];
    for (name, number, expected) in cases {
        assert_eq!(file_name(name, number), expected, "{name:?}");
    }
    for number in [1, 2, u32::MAX] {
        let name = file_name(&long, number);
        assert!(
            name.len() <= MAX_NAME && name.starts_with("\u{fc}\u{fc}"),
            "{name}"
        );
        assert!(name.ends_with(".msg"));
        assert_eq!(rc_rename::check_plain(&name), None);
    }
}

#[test]
fn mails_with_one_subject_are_each_a_file() {
    let items = [
        mail("Re.msg", false),
        mail("a/b.msg", false),
        mail("RE.msg", true),
        mail("re.msg", true),
        mail("Plan", false),
        // Another entry's place, which the mail "Plan" must not take.
        mail("plan.msg", false),
    ];
    let mut names = Names::beside(&items);
    let given: Vec<String> = items[..5].iter().map(|item| names.give(item)).collect();
    assert_eq!(
        given,
        [
            "Re.msg",
            "a_b.msg",
            "RE (2).msg",
            "re (3).msg",
            "Plan (2).msg"
        ]
    );
}

fn target(most: u64) -> (tempfile::TempDir, Arc<Progress>, Target) {
    let root = tempfile::tempdir().expect("temp dir");
    let progress = Arc::new(Progress::default());
    let target = Target::create(&root.path().join("a.msg"), most, &progress).expect("target");
    (root, progress, target)
}

#[test]
fn bytes_go_to_any_place_and_count_once() {
    let (root, progress, target) = target(100);
    target.write_at(4, b"late").expect("write");
    target.write_at(0, b"soon").expect("write");
    target.write_at(0, b"S").expect("write");
    assert_eq!((target.len(), progress.now().2), (8, 8));
    assert_eq!(target.read_at(2, 100).expect("read"), b"onlate");
    assert_eq!(target.read_at(8, 4).expect("read"), b"");
    target.set_len(5).expect("shorter");
    assert_eq!(target.close(), Ok(()));
    assert_eq!(
        std::fs::read(root.path().join("a.msg")).expect("file"),
        b"Soonl"
    );
    // Closed is closed, for whoever still holds it.
    assert_eq!(target.write_at(0, b"x"), Err(Refused));
}

#[test]
fn no_write_goes_over_the_limit_or_past_a_cancel() {
    for reach in [
        |target: &Target| target.write_at(97, b"over"),
        |target: &Target| target.write_at(u64::MAX, b"over"),
        |target: &Target| target.set_len(101),
    ] {
        let (_root, _, target) = target(100);
        target.write_at(96, b"last").expect("up to the limit");
        assert_eq!(reach(&target), Err(Refused));
        assert_eq!(target.write_at(0, b"x"), Err(Refused), "and none after it");
        assert_eq!(target.close(), Err(StoreError::TooLarge("a.msg".into())));
    }
    let (_root, progress, target) = target(100);
    progress.cancel();
    assert_eq!(target.write_at(0, b"x"), Err(Refused));
    assert_eq!(target.close(), Err(StoreError::Cancelled));
}
