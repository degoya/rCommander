use super::types::{Answer, Failure, FailureKind, FieldType, Source, Value};
use super::{FIELDS, NOT_TEXT, QUICK_BYTES, get};

/// A file in memory that counts its reads.
struct Memory {
    bytes: Vec<u8>,
    reads: usize,
    stop: bool,
}

fn file(bytes: &[u8]) -> Memory {
    Memory {
        bytes: bytes.to_vec(),
        reads: 0,
        stop: false,
    }
}

impl Source for Memory {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        self.reads += 1;
        let start = (offset as usize).min(self.bytes.len());
        let end = (start + length as usize).min(self.bytes.len());
        Ok(self.bytes[start..end].to_vec())
    }

    fn should_stop(&mut self) -> bool {
        self.stop
    }
}

const ALL: [(u32, u32); 3] = [(0, 0), (1, 0), (2, 0)];

#[test]
fn every_value_of_a_small_file_comes_at_once() {
    let mut src = file(b"# Title\r\n\r\ntext");
    assert_eq!(
        get(&mut src, &ALL, false),
        [
            Answer::Value(Value::Integer(3)),
            Answer::Value(Value::Choice(2)),
            Answer::Value(Value::Text("# Title".to_owned())),
        ]
    );
    // Lines and line ending share one read, the first line has its own.
    assert_eq!(src.reads, 2);
}

#[test]
fn a_length_comes_in_the_unit_asked_for() {
    let mut src = file("# T\u{ef}tle\ntwo  words\n".as_bytes());
    assert_eq!(
        get(&mut src, &[(3, 0), (3, 1), (3, 2)], false),
        [
            Answer::Value(Value::Integer(19)),
            Answer::Value(Value::Integer(4)),
            Answer::Failed(Failure::of(FailureKind::NotFound)),
        ]
    );
    assert_eq!(src.reads, 1);
}

#[test]
fn the_line_ending_is_one_of_the_choices() {
    for (text, choice) in [
        ("one", "none"),
        ("one\ntwo\n", "lf"),
        ("one\r\ntwo\r\n", "crlf"),
        ("one\r\ntwo\n", "mixed"),
    ] {
        let answers = get(&mut file(text.as_bytes()), &[(1, 0)], false);
        let Answer::Value(Value::Choice(index)) = answers[0] else {
            panic!("a choice for {text:?}: {answers:?}");
        };
        assert_eq!(FIELDS[1].choices[index as usize], choice, "{text:?}");
    }
}

#[test]
fn a_large_file_is_counted_once_slow_is_allowed() {
    let size = usize::try_from(QUICK_BYTES).expect("small") + 2;
    let mut src = file(&b"a\n".repeat(size / 2));
    let first = get(&mut src, &ALL, false);
    assert_eq!(first[0], Answer::Delayed);
    assert_eq!(first[1], Answer::Delayed);
    assert_eq!(first[2], Answer::Value(Value::Text("a".to_owned())));
    let lines = i64::try_from(size / 2).expect("small");
    assert_eq!(
        get(&mut src, &[(0, 0)], true),
        [Answer::Value(Value::Integer(lines))]
    );
}

#[test]
fn an_empty_file_has_no_first_line() {
    let answers = get(&mut file(b""), &ALL, false);
    assert_eq!(answers[0], Answer::Value(Value::Integer(0)));
    assert_eq!(answers[2], Answer::Empty);
}

#[test]
fn a_file_that_is_no_text_is_refused_with_its_code() {
    for answer in get(&mut file(b"MZ\0\0"), &ALL, false) {
        let Answer::Failed(failure) = answer else {
            panic!("a refusal: {answer:?}");
        };
        assert_eq!(failure.kind, FailureKind::NotSupported);
        assert_eq!(failure.code.as_deref(), Some(NOT_TEXT));
    }
}

#[test]
fn moving_on_cancels() {
    let mut src = file(b"one\ntwo\n");
    src.stop = true;
    assert_eq!(
        get(&mut src, &[(0, 0)], false),
        [Answer::Failed(Failure::of(FailureKind::Cancelled))]
    );
}

/// What rCommander refuses the whole list for.
#[test]
fn the_fields_keep_the_hosts_rules() {
    for field in &FIELDS {
        for key in std::iter::once(&field.name)
            .chain(field.units)
            .chain(field.choices)
        {
            assert!((1..=32).contains(&key.len()), "{key}");
            assert!(
                key.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "{key}"
            );
        }
        assert_eq!(
            field.field_type == FieldType::Choice,
            !field.choices.is_empty()
        );
    }
}
