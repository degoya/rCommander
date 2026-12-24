use rc_vfs::VfsPath;

use super::ScanVolume;

fn volume(archives: bool, sizes: &[u64]) -> ScanVolume {
    let mut volume = ScanVolume::new(VfsPath::local("/dir"), 100, archives);
    for size in sizes {
        volume.add(*size);
    }
    volume
}

#[test]
fn a_file_over_the_limit_is_no_part_of_the_amount() {
    let counted = volume(false, &[40, 100, 101, 0]);
    assert_eq!((counted.files, counted.bytes), (3, 140));
    assert_eq!(counted.unsized_files, 1);
    assert_eq!((counted.larger_files, counted.larger_bytes), (1, 101));
}

#[test]
fn a_stated_size_does_not_overflow_the_amount() {
    let counted = volume(true, &[u64::MAX, u64::MAX]);
    assert_eq!(counted.larger_bytes, u64::MAX);
}

#[test]
fn only_a_check_that_loads_something_asks() {
    assert!(!volume(false, &[]).loads());
    assert!(!volume(false, &[101]).loads());
    assert!(volume(true, &[101]).loads());
    assert!(volume(false, &[0]).loads());
}

#[test]
fn the_question_goes_over_the_wire_and_back() {
    let question = crate::Question::ScanVolume(volume(true, &[40, 101]));
    let text = serde_json::to_string(&question).expect("json");
    assert!(text.contains(r#""type":"scan_volume""#), "{text}");
    assert_eq!(
        serde_json::from_str::<crate::Question>(&text).expect("read"),
        question
    );
    let answer = crate::Answer::ScanVolume { load: true };
    assert!(answer.fits(&question));
    let other = crate::Answer::Error {
        choice: crate::ErrorChoice::Skip,
    };
    assert!(!other.fits(&question));
}
