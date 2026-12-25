//! Where a session goes (RC-130-23): the servers on its way, by address and user. The pool
//! compares it with what the connection says now, so a changed connection gets a session of its
//! own; a transfer compares it before it goes on after a lost connection.

use std::fmt;

use crate::{Connection, Proxy};

/// The proxy, the jump hosts and the server of a session, each with its kind, host, port and
/// stored user, the first one first. An account a secret source lent is not the stored user and not in it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Route(String);

impl Route {
    /// The way to `target` through `hops`, each with the user it logs in as unless one is lent.
    pub(crate) fn to(hops: &[Connection], target: &Connection) -> Self {
        let stops: Vec<String> = hops.iter().chain([target]).map(stop).collect();
        Self(stops.join(" > "))
    }

    /// This way, its first connection made through `proxy` (RC-130-76); another proxy is another
    /// way, one at the same address included.
    pub(crate) fn behind(self, proxy: Option<&Proxy>) -> Self {
        let Some(proxy) = proxy else {
            return self;
        };
        Self(format!(
            "proxy {} {} {:?} {} {:?} > {}",
            proxy.id,
            proxy.kind.as_str(),
            proxy.host,
            proxy.port,
            proxy.username.as_deref().unwrap_or_default(),
            self.0,
        ))
    }

    /// The route as the name of a server for the operations queue.
    pub(crate) fn name(&self) -> String {
        self.0.clone()
    }
}

/// A route names users: it is compared, never shown.
impl fmt::Debug for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Route(..)")
    }
}

/// One server; host and user quoted, so no name reads as part of another field.
fn stop(connection: &Connection) -> String {
    format!(
        "{} {:?} {} {:?}",
        connection.kind.as_str(),
        connection.host,
        connection.port,
        connection.username.as_deref().unwrap_or_default(),
    )
}

/// How a session reaches its server.
#[derive(Default)]
pub(crate) struct Way {
    /// The jump hosts' names, the first one first.
    pub(crate) hops: Vec<String>,
    /// `None` for a quick connection.
    pub(crate) route: Option<Route>,
}

#[cfg(test)]
#[path = "route_tests.rs"]
mod tests;
