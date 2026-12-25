//! The way of an import's connections that goes out through a proxy (RC-130-76): the jump hosts
//! the file names one after the other, by the marks of their entries, and the proxy in front.
//!
//! Such a connection comes in whole or not at all, a new one as well as a change of one here:
//! every jump host of its way and the proxy is here already or written by the same run, and its
//! own jump host is written with it. So the rows are worked through from the proxy inwards
//! ([`Chains::order`]). What a preview still lacks only a tick for waits for it with a warning
//! (`way_not_chosen`); an import refuses it. A way without a proxy is no matter of this module:
//! its jump host is set once every row is written (`exchange_links.rs`).

use std::collections::{HashMap, HashSet};

use rc_db::connections::ConnectionOrigin;

use super::exchange_proxies::{Named, Proxies};
use crate::{
    Connection, ConnectionId, ConnectionKind, MAX_JUMPS,
    exchange::{ConnectionsPart, ExportedConnection, ExportedMark},
};

/// An entry's mark: its source and key.
type Mark<'a> = (&'a str, &'a str);

/// What a row of the file does for the connections whose way leads through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Link {
    /// Written by this run, or - in a preview - ticked.
    Comes(Option<ConnectionId>),
    /// A preview's row that a tick would bring.
    Unticked,
}

/// How a connection of the file gets where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// No jump host with a proxy in front: nothing to wait for.
    Free,
    /// Every part of it is here or comes; the jump host to write, which a preview may not have.
    Whole(Option<ConnectionId>),
    /// A part of it is in the file and not ticked.
    Unticked,
    /// It does not come in, for this error code.
    Broken(&'static str),
}

/// The ways of a file's connections against those here.
pub(super) struct Chains<'a> {
    entries: HashMap<Mark<'a>, &'a ExportedConnection>,
    /// The connections here by the mark an import gave them, and by this installation's own.
    here: HashMap<(String, String), ConnectionId>,
    /// The entries whose way, in the file or here, goes out through a proxy.
    through: HashSet<Mark<'a>>,
    rows: HashMap<Mark<'a>, Link>,
}

fn mark(entry: &ExportedConnection) -> Mark<'_> {
    (entry.source.as_str(), entry.key.as_str())
}

fn named(mark: &ExportedMark) -> Mark<'_> {
    (mark.source.as_str(), mark.key.as_str())
}

impl<'a> Chains<'a> {
    /// `listed` are the connections here, `origins` their marks and `own` this installation's
    /// source.
    pub(super) fn new<'c>(
        part: &'a ConnectionsPart,
        listed: impl Iterator<Item = &'c Connection>,
        origins: &[ConnectionOrigin],
        own: &str,
    ) -> Self {
        let mut entries: HashMap<Mark<'a>, &'a ExportedConnection> = HashMap::new();
        for entry in &part.connections {
            // A mark that comes twice is refused the second time.
            entries.entry(mark(entry)).or_insert(entry);
        }
        let stored: HashMap<ConnectionId, &Connection> = listed
            .map(|connection| (connection.id, connection))
            .collect();
        let mut here: HashMap<(String, String), ConnectionId> = stored
            .keys()
            .map(|id| ((own.to_owned(), id.to_string()), *id))
            .collect();
        for origin in origins {
            if let (Some(source), Some(key)) = (&origin.source, &origin.key) {
                here.insert((source.clone(), key.clone()), origin.id);
            }
        }
        let mut chains = Self {
            entries,
            here,
            through: HashSet::new(),
            rows: HashMap::new(),
        };
        chains.through = chains.ways_through(&stored);
        chains
    }

    /// Every mark whose way meets a proxy: those that name one or are here behind one, and from
    /// them the entries that name these as their jump host.
    fn ways_through(&self, stored: &HashMap<ConnectionId, &Connection>) -> HashSet<Mark<'a>> {
        let mut users: HashMap<Mark<'a>, Vec<Mark<'a>>> = HashMap::new();
        let mut open: Vec<Mark<'a>> = Vec::new();
        for (at, entry) in &self.entries {
            if entry.proxy.is_some() {
                open.push(*at);
            }
            let Some(jump) = entry.jump.as_ref().map(named) else {
                continue;
            };
            users.entry(jump).or_default().push(*at);
            if self.id(jump).is_some_and(|id| behind_proxy(id, stored)) {
                open.push(jump);
            }
        }
        let mut through = HashSet::new();
        while let Some(at) = open.pop() {
            if through.insert(at) {
                open.extend(users.get(&at).into_iter().flatten().copied());
            }
        }
        through
    }

    /// The connection here that `mark` names.
    fn id(&self, mark: Mark<'_>) -> Option<ConnectionId> {
        self.here
            .get(&(mark.0.to_owned(), mark.1.to_owned()))
            .copied()
    }

    /// The jump hosts of `entry` as the file has them, its own first: at most one more than a
    /// chain may have, and none twice.
    fn chain(&self, entry: &'a ExportedConnection) -> Vec<Mark<'a>> {
        let mut chain: Vec<Mark<'a>> = Vec::new();
        let mut next = entry.jump.as_ref().map(named);
        while let Some(at) = next
            && chain.len() <= MAX_JUMPS
            && at != mark(entry)
            && !chain.contains(&at)
        {
            chain.push(at);
            next = self
                .entries
                .get(&at)
                .and_then(|host| host.jump.as_ref())
                .map(named);
        }
        chain
    }

    /// Whether `entry` has a jump host whose way goes out through a proxy.
    fn jumps_through(&self, entry: &ExportedConnection) -> bool {
        entry
            .jump
            .as_ref()
            .is_some_and(|jump| self.through.contains(&named(jump)))
    }

    /// The file's connections with their places in it, a jump host behind a proxy before those
    /// that go through it; the others as the file has them.
    pub(super) fn order(&self, part: &'a ConnectionsPart) -> Vec<(usize, &'a ExportedConnection)> {
        let mut order: Vec<_> = part.connections.iter().enumerate().collect();
        order.sort_by_cached_key(|(_, entry)| {
            let entry: &'a ExportedConnection = entry;
            if self.jumps_through(entry) {
                self.chain(entry).len()
            } else {
                0
            }
        });
        order
    }

    /// What the rows worked through so far leave of `entry`'s way.
    pub(super) fn way(&self, entry: &'a ExportedConnection, proxies: &Proxies) -> Way {
        if proxies.named(entry) == Named::Unticked {
            return Way::Unticked;
        }
        if !self.jumps_through(entry) {
            return Way::Free;
        }
        if entry.connection.kind != ConnectionKind::Ssh {
            return Way::Broken("jump_needs_ssh");
        }
        let chain = self.chain(entry);
        if chain.len() > MAX_JUMPS {
            return Way::Broken("jump_chain_too_long");
        }
        let hosts = || chain.iter().filter_map(|at| self.entries.get(at));
        if hosts().any(|host| proxies.named(host) == Named::Missing) {
            return Way::Broken("proxy_not_found");
        }
        let mut unticked = hosts().any(|host| proxies.named(host) == Named::Unticked);
        for at in &chain {
            match (self.id(*at), self.rows.get(at)) {
                (Some(_), _) | (None, Some(Link::Comes(_))) => {}
                (None, Some(Link::Unticked)) => unticked = true,
                (None, None) => return Way::Broken("jump_host_not_imported"),
            }
        }
        if unticked {
            return Way::Unticked;
        }
        let Some(first) = chain.first() else {
            // Its jump host is itself.
            return Way::Broken("jump_cycle");
        };
        Way::Whole(self.id(*first).or_else(|| match self.rows.get(first) {
            Some(Link::Comes(id)) => *id,
            _ => None,
        }))
    }

    /// Notes that `entry`'s row is written, or what a preview has of it, for those that go
    /// through it.
    pub(super) fn settle(&mut self, entry: &'a ExportedConnection, link: Link) {
        self.rows.insert(mark(entry), link);
    }

    /// Whether `entry` is the first of the file with its mark: the one the others mean.
    pub(super) fn is_first(&self, entry: &ExportedConnection) -> bool {
        self.entries
            .get(&mark(entry))
            .is_some_and(|first| std::ptr::eq(*first, entry))
    }
}

/// Whether the connection `id` goes out through a proxy as it is stored.
fn behind_proxy(id: ConnectionId, stored: &HashMap<ConnectionId, &Connection>) -> bool {
    let mut next = Some(id);
    for _ in 0..=MAX_JUMPS {
        let Some(connection) = next.and_then(|id| stored.get(&id)) else {
            return false;
        };
        if connection.proxy_id.is_some() {
            return true;
        }
        next = connection.jump_id;
    }
    false
}

#[cfg(test)]
#[path = "exchange_chain_tests.rs"]
mod tests;
