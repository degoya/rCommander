//! rCommander's bundled image facts (RC-120-42): the width, height, colour depth and megapixels of
//! PNG, JPEG, GIF, BMP and WebP pictures, for the columns of a panel.
//!
//! - **Headers only.** [`header::read`] reads a few bytes of a file, whatever its size, so every
//!   value is there in the first pass and none is `delayed`.
//! - **One read per call.** The four fields come from the same header.
//! - **A file that is no picture has no values.** Its cells are empty; only a header that is
//!   damaged is an error.

#[cfg(target_arch = "wasm32")]
mod guest;
pub mod header;
pub mod types;

use header::Picture;
use types::{Answer, Failure, FailureKind, Field, FieldType, Source, Value};

/// The code of a damaged header, under the plugin's id (`locales/en.json`).
pub const BAD_HEADER: &str = "01a29e53-cab3-7755-af8a-75f727d1c09e.bad_header";

/// What `fields` answers; `get` names a field by its place here.
pub const FIELDS: [Field; 4] = [
    Field {
        name: "width",
        field_type: FieldType::Integer,
    },
    Field {
        name: "height",
        field_type: FieldType::Integer,
    },
    Field {
        name: "depth",
        field_type: FieldType::Integer,
    },
    Field {
        name: "megapixels",
        field_type: FieldType::Float,
    },
];

/// One answer per wanted (field, unit) pair, in their order; no field has a unit.
pub fn get<S: Source>(src: &mut S, wanted: &[(u32, u32)]) -> Vec<Answer> {
    let picture = header::read(src);
    wanted
        .iter()
        .map(|(field, _unit)| match &picture {
            Ok(Some(picture)) => value(*picture, *field),
            Ok(None) => Answer::Empty,
            Err(failure) => Answer::Failed(failure.clone()),
        })
        .collect()
}

fn value(picture: Picture, field: u32) -> Answer {
    match field {
        0 => Answer::Value(Value::Integer(i64::from(picture.width))),
        1 => Answer::Value(Value::Integer(i64::from(picture.height))),
        2 => picture.depth.map_or(Answer::Empty, |depth| {
            Answer::Value(Value::Integer(i64::from(depth)))
        }),
        3 => Answer::Value(Value::Float(megapixels(picture))),
        _ => Answer::Failed(Failure::of(FailureKind::NotFound)),
    }
}

/// Millions of pixels, to two decimals.
fn megapixels(picture: Picture) -> f64 {
    let pixels = f64::from(picture.width) * f64::from(picture.height);
    (pixels / 10_000.0).round() / 100.0
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
