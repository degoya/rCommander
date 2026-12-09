//! The WIT side of a viewer plugin (RC-120-29): [`viewer_guest!`](crate::viewer_guest) writes
//! what every bundled viewer's `src/guest.rs` carried as a copy - the handle over a `source`, the
//! sink of one call, the open document and the one-to-one conversions between [`crate::types`] and
//! their WIT twins - so a plugin's `src/guest.rs` keeps only its `wit_bindgen::generate!`, its
//! `Guest` impl and its `export!`.
//!
//! The bindings are the plugin's own: `generate!` writes them into the module that calls it, and
//! the macro's paths (`exports::rcommander::plugin::viewer`, `rcommander::plugin::{types, source,
//! sink}`) are resolved there, so the macro is called in that module, after `generate!`. The
//! crate itself neither depends on `wit-bindgen` nor builds a binding; its test feeds the macro a
//! hand-written module of the same shape (`guest_tests.rs`).

/// The glue between a viewer plugin's logic and the bindings `wit_bindgen::generate!` wrote in
/// the calling module (`world: "viewer-plugin"`):
///
/// ```text
/// rc_plugin_kit::viewer_guest! {
///     document: crate::Viewer<Handle>,
///     source: [name, progress],
///     convert: [tokens],
/// }
/// ```
///
/// - `document`: the type `open` keeps for the calls after it, in the thread-local `DOCUMENT`;
///   `with_document(call)` runs `call` on it, `not-supported` before `open`.
/// - `source`: what `Handle`, the file behind a `source` handle, forwards beside its size,
///   `read-at` and `should-stop`: `name` (`info`'s name, asked with the size once) and `progress`.
///   A fact left out keeps [`Source`](crate::types::Source)'s default, as the copy without it did.
/// - `convert`: the conversions the `Guest` impl names beside `to_wit`, `from_wit` and
///   `document_to_wit`: `tokens` (`token_to_wit`) and `tree` (`node_to_wit`). Only these are
///   written, so a plugin carries no conversion it never calls.
///
/// `Out` is the sink of one `text`, `image` or `page` call. Every item is private to the calling
/// module; nothing here decides anything, each type maps to its twin one to one.
#[macro_export]
macro_rules! viewer_guest {
    (
        document: $document:ty,
        source: [$($fact:ident),* $(,)?],
        convert: [$($convert:ident),* $(,)?] $(,)?
    ) => {
        ::std::thread_local! {
            /// The document `open` read: a store holds one, for the calls after `open`.
            static DOCUMENT: ::std::cell::RefCell<::std::option::Option<$document>> =
                const { ::std::cell::RefCell::new(::std::option::Option::None) };
        }

        /// The file behind a `source` handle, valid for the life of the store; what `info` tells
        /// asked once.
        struct Handle {
            src: rcommander::plugin::types::Source,
            info: rcommander::plugin::types::SourceInfo,
        }

        impl Handle {
            fn new(src: rcommander::plugin::types::Source) -> Self {
                Self {
                    src,
                    info: rcommander::plugin::source::info(src),
                }
            }
        }

        impl $crate::types::Source for Handle {
            fn size(&self) -> u64 {
                self.info.size
            }

            fn read_at(
                &mut self,
                offset: u64,
                length: u32,
            ) -> ::std::result::Result<::std::vec::Vec<u8>, $crate::types::Failure> {
                rcommander::plugin::source::read_at(self.src, offset, length).map_err(from_wit)
            }

            fn should_stop(&mut self) -> bool {
                rcommander::plugin::source::should_stop()
            }

            $($crate::__viewer_guest_fact!($fact);)*
        }

        /// The sink of one `text`, `image` or `page` call.
        struct Out(rcommander::plugin::types::Sink);

        impl $crate::types::Sink for Out {
            fn write_at(
                &mut self,
                offset: u64,
                bytes: &[u8],
            ) -> ::std::result::Result<(), $crate::types::Failure> {
                rcommander::plugin::sink::write_at(self.0, offset, bytes).map_err(from_wit)
            }
        }

        /// Runs `call` on the open document; `not-supported` before `open`.
        fn with_document<T>(
            call: impl ::std::ops::FnOnce(
                &mut $document,
            ) -> ::std::result::Result<T, $crate::types::Failure>,
        ) -> ::std::result::Result<T, exports::rcommander::plugin::viewer::Failure> {
            DOCUMENT.with(|slot| match slot.borrow_mut().as_mut() {
                ::std::option::Option::Some(viewer) => call(viewer).map_err(to_wit),
                ::std::option::Option::None => ::std::result::Result::Err(to_wit(
                    $crate::types::Failure::of($crate::types::FailureKind::NotSupported),
                )),
            })
        }

        fn document_to_wit(
            document: $crate::types::Document,
        ) -> exports::rcommander::plugin::viewer::Document {
            exports::rcommander::plugin::viewer::Document {
                outputs: document.outputs.into_iter().map(output_to_wit).collect(),
                title: document.title,
                pages: document.pages,
            }
        }

        fn output_to_wit(
            output: $crate::types::Output,
        ) -> exports::rcommander::plugin::viewer::Output {
            use exports::rcommander::plugin::viewer::Output as Wit;
            use $crate::types::Output;
            match output {
                Output::Text => Wit::Text,
                Output::Highlighted => Wit::Highlighted,
                Output::Markdown => Wit::Markdown,
                Output::Image => Wit::Image,
                Output::Tree => Wit::Tree,
                Output::Pages => Wit::Pages,
            }
        }

        fn to_wit(failure: $crate::types::Failure) -> exports::rcommander::plugin::viewer::Failure {
            use $crate::types::FailureKind;
            use rcommander::plugin::types::FailureKind as Wit;
            exports::rcommander::plugin::viewer::Failure {
                kind: match failure.kind {
                    FailureKind::NotFound => Wit::NotFound,
                    FailureKind::Exists => Wit::Exists,
                    FailureKind::AccessDenied => Wit::AccessDenied,
                    FailureKind::NotSupported => Wit::NotSupported,
                    FailureKind::BadData => Wit::BadData,
                    FailureKind::WrongPassword => Wit::WrongPassword,
                    FailureKind::Cancelled => Wit::Cancelled,
                    FailureKind::Io => Wit::Io,
                    FailureKind::Other => Wit::Other,
                },
                code: failure.code,
                params: failure.params,
            }
        }

        /// A failure of the host's streams, as the logic sees one: its class and code go on (the
        /// host keeps only a code in the plugin's own namespace when it comes back).
        fn from_wit(failure: rcommander::plugin::types::Failure) -> $crate::types::Failure {
            use $crate::types::FailureKind;
            use rcommander::plugin::types::FailureKind as Wit;
            $crate::types::Failure {
                kind: match failure.kind {
                    Wit::NotFound => FailureKind::NotFound,
                    Wit::Exists => FailureKind::Exists,
                    Wit::AccessDenied => FailureKind::AccessDenied,
                    Wit::NotSupported => FailureKind::NotSupported,
                    Wit::BadData => FailureKind::BadData,
                    Wit::WrongPassword => FailureKind::WrongPassword,
                    Wit::Cancelled => FailureKind::Cancelled,
                    Wit::Io => FailureKind::Io,
                    Wit::Other => FailureKind::Other,
                },
                code: failure.code,
                params: failure.params,
            }
        }

        $($crate::__viewer_guest_convert!($convert);)*
    };
}

/// One fact `Handle` forwards beside the size (`viewer_guest!`'s `source`).
#[doc(hidden)]
#[macro_export]
macro_rules! __viewer_guest_fact {
    (name) => {
        fn name(&self) -> ::std::string::String {
            self.info.name.clone()
        }
    };
    (progress) => {
        fn progress(&mut self, done: u64, total: ::std::option::Option<u64>) {
            rcommander::plugin::source::progress(done, total);
        }
    };
}

/// One conversion the `Guest` impl names (`viewer_guest!`'s `convert`).
#[doc(hidden)]
#[macro_export]
macro_rules! __viewer_guest_convert {
    (tokens) => {
        fn token_to_wit(token: $crate::types::Token) -> exports::rcommander::plugin::viewer::Token {
            use exports::rcommander::plugin::viewer::TokenClass as Wit;
            use $crate::types::TokenClass;
            exports::rcommander::plugin::viewer::Token {
                start: token.start,
                len: token.len,
                class: match token.class {
                    TokenClass::Keyword => Wit::Keyword,
                    TokenClass::Key => Wit::Key,
                    TokenClass::String => Wit::String,
                    TokenClass::Number => Wit::Number,
                    TokenClass::Literal => Wit::Literal,
                    TokenClass::Comment => Wit::Comment,
                    TokenClass::Punctuation => Wit::Punctuation,
                    TokenClass::Operator => Wit::Operator,
                    TokenClass::TypeName => Wit::TypeName,
                    TokenClass::Function => Wit::Function,
                    TokenClass::Invalid => Wit::Invalid,
                },
            }
        }
    };
    (tree) => {
        fn node_to_wit(
            node: $crate::types::TreeNode,
        ) -> exports::rcommander::plugin::viewer::TreeNode {
            exports::rcommander::plugin::viewer::TreeNode {
                id: node.id,
                label: node.label,
                value: node.value,
                has_children: node.has_children,
            }
        }
    };
}

#[cfg(test)]
#[path = "guest_tests.rs"]
mod tests;
