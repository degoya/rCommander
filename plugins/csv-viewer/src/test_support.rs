//! Sources and sinks for the tests: a file in memory or generated on the fly, counting what is
//! read from it.
//!
//! The source, the sink and the generated content are `rc-plugin-kit`'s (RC-120-29),
//! re-exported here; the helpers below are this viewer's own.

pub(crate) use rc_plugin_kit::test_support::*;

/// A source over `bytes` named `name`.
pub(crate) fn named(bytes: &[u8], name: &str) -> TestSource<Vec<u8>> {
    let mut src = TestSource::new(bytes.to_vec());
    src.name = name.to_owned();
    src
}
