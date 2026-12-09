//! `viewer_guest!` against a hand-written module of the shape `wit_bindgen::generate!` writes for
//! the viewer world (`type source = u32`, `record source-info`, the viewer's records and enums),
//! the host's calls recorded: what a plugin's `src/guest.rs` gets, checked natively.

use std::cell::RefCell;

/// What the host was asked and what it answers next.
#[derive(Default)]
struct Host {
    infos: Vec<u32>,
    reads: Vec<(u32, u64, u32)>,
    progress: Vec<(u64, Option<u64>)>,
    writes: Vec<(u32, u64, Vec<u8>)>,
    stop: bool,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::default());
}

/// The sink handle the host refuses.
const BROKEN_SINK: u32 = 0;

/// The imports, as `generate!` writes them.
#[allow(
    dead_code,
    reason = "the shape of generate!'s module; the macro reads only part of it"
)]
mod rcommander {
    pub mod plugin {
        pub mod types {
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub enum FailureKind {
                NotFound,
                Exists,
                AccessDenied,
                NotSupported,
                BadData,
                WrongPassword,
                Cancelled,
                Io,
                Other,
            }

            #[derive(Clone, Debug, PartialEq, Eq)]
            pub struct Failure {
                pub kind: FailureKind,
                pub code: Option<String>,
                pub params: Vec<(String, String)>,
            }

            #[derive(Clone, Debug)]
            pub struct SourceInfo {
                pub name: String,
                pub size: u64,
                pub modified: Option<String>,
            }

            pub type Source = u32;
            pub type Sink = u32;
        }

        pub mod source {
            use super::super::super::HOST;
            pub use super::types::{Failure, FailureKind, Source, SourceInfo};

            pub fn info(src: Source) -> SourceInfo {
                HOST.with(|host| host.borrow_mut().infos.push(src));
                SourceInfo {
                    name: format!("file-{src}.txt"),
                    size: 100 + u64::from(src),
                    modified: None,
                }
            }

            pub fn read_at(src: Source, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
                HOST.with(|host| host.borrow_mut().reads.push((src, offset, length)));
                if offset >= 100 + u64::from(src) {
                    return Err(Failure {
                        kind: FailureKind::Io,
                        code: Some("host.past_end".to_owned()),
                        params: vec![("offset".to_owned(), offset.to_string())],
                    });
                }
                Ok(vec![7; length as usize])
            }

            pub fn progress(done: u64, total: Option<u64>) {
                HOST.with(|host| host.borrow_mut().progress.push((done, total)));
            }

            pub fn should_stop() -> bool {
                HOST.with(|host| host.borrow().stop)
            }
        }

        pub mod sink {
            use super::super::super::{BROKEN_SINK, HOST};
            pub use super::types::{Failure, FailureKind, Sink};

            pub fn write_at(snk: Sink, offset: u64, bytes: &[u8]) -> Result<(), Failure> {
                if snk == BROKEN_SINK {
                    return Err(Failure {
                        kind: FailureKind::AccessDenied,
                        code: None,
                        params: Vec::new(),
                    });
                }
                HOST.with(|host| host.borrow_mut().writes.push((snk, offset, bytes.to_vec())));
                Ok(())
            }
        }
    }
}

/// The viewer's export, as `generate!` writes it.
#[allow(
    dead_code,
    reason = "the shape of generate!'s module; the macro reads only part of it"
)]
mod exports {
    pub mod rcommander {
        pub mod plugin {
            pub mod viewer {
                pub type Failure = super::super::super::super::rcommander::plugin::types::Failure;

                #[derive(Clone, Copy, Debug, PartialEq, Eq)]
                pub enum Output {
                    Text,
                    Highlighted,
                    Markdown,
                    Image,
                    Tree,
                    Pages,
                }

                #[derive(Clone, Debug, PartialEq, Eq)]
                pub struct Document {
                    pub outputs: Vec<Output>,
                    pub title: Option<String>,
                    pub pages: Option<u32>,
                }

                #[derive(Clone, Copy, Debug, PartialEq, Eq)]
                pub enum TokenClass {
                    Keyword,
                    Key,
                    String,
                    Number,
                    Literal,
                    Comment,
                    Punctuation,
                    Operator,
                    TypeName,
                    Function,
                    Invalid,
                }

                #[derive(Clone, Copy, Debug, PartialEq, Eq)]
                pub struct Token {
                    pub start: u32,
                    pub len: u32,
                    pub class: TokenClass,
                }

                #[derive(Clone, Debug, PartialEq, Eq)]
                pub struct TreeNode {
                    pub id: u64,
                    pub label: String,
                    pub value: Option<String>,
                    pub has_children: bool,
                }
            }
        }
    }
}

/// The host as a test leaves it, emptied for the next.
fn host_taken() -> Host {
    HOST.with(|host| std::mem::take(&mut *host.borrow_mut()))
}

/// Every failure kind of the logic.
const KINDS: [crate::types::FailureKind; 9] = [
    crate::types::FailureKind::NotFound,
    crate::types::FailureKind::Exists,
    crate::types::FailureKind::AccessDenied,
    crate::types::FailureKind::NotSupported,
    crate::types::FailureKind::BadData,
    crate::types::FailureKind::WrongPassword,
    crate::types::FailureKind::Cancelled,
    crate::types::FailureKind::Io,
    crate::types::FailureKind::Other,
];

/// A plugin that forwards every fact and converts tokens and tree nodes.
mod full {
    use super::{BROKEN_SINK, KINDS, exports, host_taken, rcommander};
    use crate::types::{
        Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
    };

    crate::viewer_guest! {
        document: Vec<u32>,
        source: [name, progress],
        convert: [tokens, tree],
    }

    #[test]
    fn a_failure_keeps_its_kind_code_and_params_both_ways() {
        for kind in KINDS {
            let failure = Failure {
                kind,
                code: Some("viewer.bad".to_owned()),
                params: vec![("line".to_owned(), "3".to_owned())],
            };
            let wit = to_wit(failure.clone());
            assert_eq!(format!("{:?}", wit.kind), format!("{kind:?}"));
            assert_eq!(wit.code.as_deref(), Some("viewer.bad"));
            assert_eq!(wit.params, failure.params);
            assert_eq!(from_wit(wit), failure);
        }
    }

    #[test]
    fn a_document_its_tokens_and_nodes_map_by_name() {
        let outputs = vec![
            Output::Text,
            Output::Highlighted,
            Output::Markdown,
            Output::Image,
            Output::Tree,
            Output::Pages,
        ];
        let wit = document_to_wit(Document {
            outputs: outputs.clone(),
            title: Some("t".to_owned()),
            pages: Some(4),
        });
        assert_eq!(
            wit.outputs
                .iter()
                .map(|o| format!("{o:?}"))
                .collect::<Vec<_>>(),
            outputs.iter().map(|o| format!("{o:?}")).collect::<Vec<_>>()
        );
        assert_eq!((wit.title.as_deref(), wit.pages), (Some("t"), Some(4)));

        for class in [
            TokenClass::Keyword,
            TokenClass::Key,
            TokenClass::String,
            TokenClass::Number,
            TokenClass::Literal,
            TokenClass::Comment,
            TokenClass::Punctuation,
            TokenClass::Operator,
            TokenClass::TypeName,
            TokenClass::Function,
            TokenClass::Invalid,
        ] {
            let token = token_to_wit(Token {
                start: 2,
                len: 5,
                class,
            });
            assert_eq!((token.start, token.len), (2, 5));
            assert_eq!(format!("{:?}", token.class), format!("{class:?}"));
        }

        let node = node_to_wit(TreeNode {
            id: 9,
            label: "key".to_owned(),
            value: Some("value".to_owned()),
            has_children: true,
        });
        assert_eq!(node.id, 9);
        assert_eq!(node.label, "key");
        assert_eq!(node.value.as_deref(), Some("value"));
        assert!(node.has_children);
    }

    #[test]
    fn the_handle_asks_info_once_and_forwards_every_fact() {
        host_taken();
        let mut handle = Handle::new(5);
        assert_eq!(handle.size(), 105);
        assert_eq!(handle.name(), "file-5.txt");
        assert_eq!(handle.read_at(10, 3), Ok(vec![7, 7, 7]));
        assert!(!handle.should_stop());
        handle.progress(10, Some(105));

        let failed = handle.read_at(105, 1);
        assert_eq!(
            failed.map_err(|failure| (failure.kind, failure.code)),
            Err((FailureKind::Io, Some("host.past_end".to_owned())))
        );

        let host = host_taken();
        assert_eq!(host.infos, vec![5]);
        assert_eq!(host.reads, vec![(5, 10, 3), (5, 105, 1)]);
        assert_eq!(host.progress, vec![(10, Some(105))]);
    }

    #[test]
    fn out_writes_through_the_host_and_brings_its_failure_back() {
        host_taken();
        assert_eq!(Out(3).write_at(8, b"abc"), Ok(()));
        assert_eq!(
            Out(BROKEN_SINK)
                .write_at(0, b"x")
                .map_err(|failure| failure.kind),
            Err(FailureKind::AccessDenied)
        );
        assert_eq!(host_taken().writes, vec![(3, 8, b"abc".to_vec())]);
    }

    #[test]
    fn with_document_is_not_supported_before_open_and_runs_after() {
        DOCUMENT.with(|slot| *slot.borrow_mut() = None);
        let before = with_document(|document| Ok(document.len()));
        assert_eq!(
            before.map_err(|failure| format!("{:?}", failure.kind)),
            Err("NotSupported".to_owned())
        );

        DOCUMENT.with(|slot| *slot.borrow_mut() = Some(vec![1, 2]));
        let after = with_document(|document| {
            document.push(3);
            Ok(document.len())
        });
        assert_eq!(after.map_err(|failure| failure.code), Ok(3));
        let refused = with_document(|_| Err::<(), _>(Failure::bad("viewer.broken")));
        assert_eq!(
            refused.map_err(|failure| failure.code),
            Err(Some("viewer.broken".to_owned()))
        );
    }
}

/// A plugin whose handle forwards no fact and whose `Guest` converts neither tokens nor nodes.
mod bare {
    use super::{exports, host_taken, rcommander};
    use crate::types::{Document, Source};

    crate::viewer_guest! {
        document: (),
        source: [],
        convert: [],
    }

    #[test]
    fn a_fact_left_out_keeps_the_default() {
        host_taken();
        let mut handle = Handle::new(1);
        assert_eq!(handle.size(), 101);
        assert_eq!(handle.name(), "");
        handle.progress(1, None);
        assert!(host_taken().progress.is_empty());
    }

    #[test]
    fn the_rest_is_there_without_the_conversions() {
        DOCUMENT.with(|slot| *slot.borrow_mut() = Some(()));
        assert_eq!(
            with_document(|_| Ok(1)).map_err(|failure| failure.code),
            Ok(1)
        );
        let document = document_to_wit(Document {
            outputs: Vec::new(),
            title: None,
            pages: None,
        });
        assert!(document.outputs.is_empty());
        let _sink: &dyn crate::types::Sink = &Out(2);
    }
}
