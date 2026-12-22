use rc_plugin_kit::test_support::{Repeated, TestSource};

use super::{BAD_HEADER, FIELDS, get};
use crate::types::{Answer, FailureKind, FieldType, Value};

const ALL: [(u32, u32); 4] = [(0, 0), (1, 0), (2, 0), (3, 0)];

/// The first bytes of a 4000 x 3000 PNG with 24 bits per pixel.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x0f\xa0\0\0\x0b\xb8\x08\x02\0\0\0";

#[test]
fn a_picture_fills_the_four_fields_from_one_read_however_large_it_is() {
    let mut src = TestSource::new(Repeated {
        head: PNG.to_vec(),
        body: vec![0; 1024],
        times: 100 * 1024,
        tail: Vec::new(),
    });
    assert_eq!(
        get(&mut src, &ALL),
        [
            Answer::Value(Value::Integer(4000)),
            Answer::Value(Value::Integer(3000)),
            Answer::Value(Value::Integer(24)),
            Answer::Value(Value::Float(12.0)),
        ]
    );
    assert_eq!(src.reads, 1);
    assert!(src.bytes_read <= 32);
}

#[test]
fn the_answers_follow_the_order_asked() {
    let mut src = TestSource::new(PNG.to_vec());
    assert_eq!(
        get(&mut src, &[(3, 0), (0, 0), (3, 0)]),
        [
            Answer::Value(Value::Float(12.0)),
            Answer::Value(Value::Integer(4000)),
            Answer::Value(Value::Float(12.0)),
        ]
    );
}

#[test]
fn megapixels_have_two_decimals() {
    let mut photo = PNG.to_vec();
    photo[16..24].copy_from_slice(&[0, 0, 0x0f, 0xc0, 0, 0, 0x0b, 0xd0]);
    assert_eq!(
        get(&mut TestSource::new(photo), &[(3, 0)]),
        [Answer::Value(Value::Float(12.19))]
    );
}

#[test]
fn a_file_that_is_no_picture_has_empty_cells() {
    let mut src = TestSource::new(b"plain text under the name of a picture".to_vec());
    assert_eq!(get(&mut src, &ALL), vec![Answer::Empty; 4]);
    assert_eq!(
        get(&mut TestSource::new(Vec::new()), &ALL),
        vec![Answer::Empty; 4]
    );
}

#[test]
fn a_damaged_header_fails_every_field_asked() {
    for answer in get(&mut TestSource::new(PNG[..20].to_vec()), &ALL) {
        let Answer::Failed(failure) = answer else {
            panic!("a failure: {answer:?}");
        };
        assert_eq!(failure.kind, FailureKind::BadData);
        assert_eq!(failure.code.as_deref(), Some(BAD_HEADER));
    }
}

/// Every field has its title, and the codes start with the manifest's id.
#[test]
fn the_fields_and_codes_are_in_the_locale() {
    let manifest = include_str!("../manifest.toml");
    let english = include_str!("../locales/en.json");
    let (id, _) = BAD_HEADER.split_once('.').expect("<id>.<code>");
    assert!(manifest.contains(&format!("id = \"{id}\"")));
    assert!(english.contains(&format!("\"{BAD_HEADER}\"")));
    for field in &FIELDS {
        let title = format!("\"{id}.field.{}\"", field.name);
        assert!(english.contains(&title), "{title}");
    }
    assert_eq!(
        FIELDS.map(|field| field.field_type),
        [
            FieldType::Integer,
            FieldType::Integer,
            FieldType::Integer,
            FieldType::Float
        ]
    );
}
