//! The component (RC-100-28): `src/lib.rs` translated into the viewer world of
//! `crates/rc-plugin-api/wit/rcommander.wit`, contract 0.2.0 (it reads its settings `size` and
//! `background`). Built only for `wasm32`; every type of [`crate::types`] maps to its WIT twin one
//! to one, so nothing here decides anything and it needs no test of its own - the conformance run
//! of `scripts/build-plugins.sh` asks the built component.
//!
//! The layout is the XML viewer's `src/guest.rs`.
//!
//! The handle, the sink, the open document and the conversions to and from the WIT twins are
//! `rc_plugin_kit::viewer_guest!`'s (RC-120-29); this file keeps the binding and the `Guest` impl.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "../../crates/rc-plugin-api/wit",
    world: "viewer-plugin",
});

use exports::rcommander::plugin::viewer::{self as wit, Guest};
use rcommander::plugin::{settings, types as wit_types};

use crate::Viewer;
use crate::settings::Settings;
use crate::types::{Failure, FailureKind};

struct Component;

rc_plugin_kit::viewer_guest! {
    document: Viewer,
    source: [progress],
    convert: [tokens],
}

impl Guest for Component {
    fn probe(src: wit_types::Source) -> bool {
        crate::probe(&mut Handle::new(src))
    }

    // The same document for the Lister and Quick View; the picture keeps the SVG's own colours
    // on the chosen background, the source names token classes the theme colours. The settings
    // are read once, here: a change applies from the next `open`.
    fn open(
        src: wit_types::Source,
        _purpose: wit::Purpose,
        _theme: wit::Theme,
    ) -> Result<wit::Document, wit::Failure> {
        let settings = Settings::from_values(
            settings::setting("size").as_deref(),
            settings::setting("background").as_deref(),
        );
        let (viewer, document) = Viewer::open(Handle::new(src), settings).map_err(to_wit)?;
        DOCUMENT.with(|slot| *slot.borrow_mut() = Some(viewer));
        Ok(document_to_wit(document))
    }

    fn image(out: wit_types::Sink) -> Result<String, wit::Failure> {
        with_document(|viewer| viewer.image(&mut Out(out)))
    }

    fn text(out: wit_types::Sink) -> Result<String, wit::Failure> {
        with_document(|viewer| viewer.text(&mut Out(out)))
    }

    fn tokens(first_line: u32, count: u32) -> Result<Vec<Vec<wit::Token>>, wit::Failure> {
        with_document(|viewer| viewer.tokens(first_line, count)).map(|lines| {
            lines
                .into_iter()
                .map(|line| line.into_iter().map(token_to_wit).collect())
                .collect()
        })
    }

    // The outputs this viewer never names. The host calls none of them for a document that does
    // not offer it; the answers are there because the world exports them.

    fn children(_node: Option<u64>) -> Result<Vec<wit::TreeNode>, wit::Failure> {
        Err(to_wit(Failure::of(FailureKind::NotSupported)))
    }

    fn page(
        _index: u32,
        _width: u32,
        _height: u32,
        _out: wit_types::Sink,
    ) -> Result<(), wit::Failure> {
        Err(to_wit(Failure::of(FailureKind::NotSupported)))
    }

    fn search(
        _needle: String,
        _from_page: u32,
        _backwards: bool,
    ) -> Result<Option<u32>, wit::Failure> {
        Err(to_wit(Failure::of(FailureKind::NotSupported)))
    }

    fn thumbnail(
        _src: wit_types::Source,
        _size: u32,
        _out: wit_types::Sink,
    ) -> Result<String, wit::Failure> {
        Err(to_wit(Failure::of(FailureKind::NotSupported)))
    }
}

export!(Component);
