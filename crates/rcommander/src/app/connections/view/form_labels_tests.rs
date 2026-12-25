//! The names of the connection kinds the form and the import tables show (RC-080-53: the
//! Total Commander and RDM import tables showed `FTPS_IMPLICIT`).

use rc_engine::{ConnectionKind, ProxyKind};

use super::{kind_label, proxy_kind_label};
use crate::i18n::code_text;

/// RC-080-53: every stored kind has its catalogue name, never its stored one.
#[test]
fn every_kind_reads_as_its_catalogue_name() {
    for kind in ConnectionKind::ALL.iter().copied() {
        let shown = kind_label(kind);
        assert_eq!(shown, code_text("connections.kind", kind.as_str()));
        assert_ne!(shown, kind.as_str());
    }
    assert_eq!(
        kind_label(ConnectionKind::FtpsImplicit),
        "FTPS (implicit TLS)"
    );
}

/// So does every kind of proxy (RC-130-76).
#[test]
fn every_kind_of_proxy_reads_as_its_catalogue_name() {
    for kind in ProxyKind::ALL.iter().copied() {
        let shown = proxy_kind_label(kind);
        assert_eq!(shown, code_text("connections.proxy_kind", kind.as_str()));
        assert_ne!(shown, kind.as_str());
    }
}
