//! The component: `src/lib.rs` translated into the vocabulary of `wit/rcommander.wit`. Built
//! only for `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "wit",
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
                    FieldType::Choice => wit::FieldType::Choice,
                    FieldType::Text => wit::FieldType::Text,
                },
                units: field.units.iter().map(|unit| (*unit).to_owned()).collect(),
                choices: field
                    .choices
                    .iter()
                    .map(|choice| (*choice).to_owned())
                    .collect(),
                descending: field.descending,
            })
            .collect()
    }

    fn get(
        src: wit_types::Source,
        wanted: Vec<(u32, u32)>,
        slow_allowed: bool,
    ) -> Vec<wit::Answer> {
        crate::get(&mut Handle(src), &wanted, slow_allowed)
            .into_iter()
            .map(|answer| match answer {
                Answer::Value(Value::Integer(value)) => {
                    wit::Answer::Value(wit::Value::Integer(value))
                }
                Answer::Value(Value::Choice(index)) => {
                    wit::Answer::Value(wit::Value::Choice(index))
                }
                Answer::Value(Value::Text(text)) => wit::Answer::Value(wit::Value::Text(text)),
                Answer::Empty => wit::Answer::Empty,
                Answer::Delayed => wit::Answer::Delayed,
                Answer::Failed(failure) => wit::Answer::Failed(to_wit(failure)),
            })
            .collect()
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotFound => wit_types::FailureKind::NotFound,
            FailureKind::NotSupported => wit_types::FailureKind::NotSupported,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
        },
        code: failure.code,
        params: Vec::new(),
    }
}

export!(Component);
