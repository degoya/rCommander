//! A node of the manager's tree. The engine's own `TreeItem` knows folders, servers and shared
//! credentials; the window's tree also lists the connections of connection plugins (RC-130-09),
//! which the engine keeps in a list of their own.

use rc_engine::{ConnectionId, CredentialId, FolderId, PluginConnectionId};

/// One node, by its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TreeItem {
    Folder(FolderId),
    Connection(ConnectionId),
    Credential(CredentialId),
    /// A connection only its plugin speaks to.
    Plugin(PluginConnectionId),
}
