//! The component (RC-120-42): `src/lib.rs` translated into the content world of
//! `crates/rc-plugin-api/wit/rcommander.wit`. Built only for `wasm32`; nothing here decides
//! anything, so it needs no test of its own - the conformance run of `scripts/build-plugins.sh`
//! asks the built component.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "../../crates/rc-plugin-api/wit",
    world: "content-plugin",
});

use exports::rcommander::plugin::content::{self as wit, Guest};
use rcommander::plugin::{source, types as wit_types};

use crate::types::{Answer, Failure, FailureKind, FieldType, Source, Value};

struct Component;

/// The file behind a `source` handle.
struct Handle(wit_types::Source);

impl Source for Handle {
    fn size(&self) -> u64 {
        source::info(self.0).size
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        source::read_at(self.0, offset, length).map_err(|_| Failure::of(FailureKind::Io))
    }

    fn should_stop(&mut self) -> bool {
        source::should_stop()
    }
}

impl Guest for Component {
    fn fields() -> Vec<wit::Field> {
        crate::FIELDS
            .iter()
            .map(|field| wit::Field {
                name: field.name.to_owned(),
                type_: match field.field_type {
                    FieldType::Integer => wit::FieldType::Integer,
                    FieldType::Float => wit::FieldType::Float,
                },
                units: Vec::new(),
                choices: Vec::new(),
                descending: true,
            })
            .collect()
    }

    // A header is read at once, whether slow values are allowed or not.
    fn get(
        src: wit_types::Source,
        wanted: Vec<(u32, u32)>,
        _slow_allowed: bool,
    ) -> Vec<wit::Answer> {
        crate::get(&mut Handle(src), &wanted)
            .into_iter()
            .map(|answer| match answer {
                Answer::Value(Value::Integer(value)) => {
                    wit::Answer::Value(wit::Value::Integer(value))
                }
                Answer::Value(Value::Float(value)) => wit::Answer::Value(wit::Value::Float(value)),
                Answer::Empty => wit::Answer::Empty,
                Answer::Failed(failure) => wit::Answer::Failed(to_wit(failure)),
            })
            .collect()
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotFound => wit_types::FailureKind::NotFound,
            FailureKind::Exists => wit_types::FailureKind::Exists,
            FailureKind::AccessDenied => wit_types::FailureKind::AccessDenied,
            FailureKind::NotSupported => wit_types::FailureKind::NotSupported,
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::WrongPassword => wit_types::FailureKind::WrongPassword,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
            FailureKind::Other => wit_types::FailureKind::Other,
        },
        code: failure.code,
        params: failure.params,
    }
}

export!(Component);
