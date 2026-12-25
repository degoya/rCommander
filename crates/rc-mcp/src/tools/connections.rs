//! The `connections` tool group: thin wrappers over the `connections.*` and `folders.*`
//! commands.
//!
//! No tool here takes or answers a secret. A call that names one among its arguments (a
//! `password`, `passphrase`, `private_key`, ... at any depth) is refused by the gate with
//! `secret_not_accepted` before the tool runs (`secret_args.rs`), rather than having the field
//! silently ignored: the person enters secrets in rCommander, never through an agent.

use rc_engine::{
    AuthMethod, Command, Connection, ConnectionDraft, ConnectionFolder, ConnectionId,
    ConnectionKind, ConnectionPatch, ConnectionTree, DefaultView, FolderId, Outcome, ProxyId,
    SessionStatus, TreeItem,
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use super::{
    connections_page::{self, ListParams},
    paging,
    remote::{FtpEncodingArg, FtpModeArg},
};
use crate::{
    RcMcpServer,
    answer::{ToolResult, respond},
};

pub(crate) use super::connections_args::{AuthArg, KindArg, ViewArg};
pub(crate) use super::secret_args::refuse_secrets;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct IdParams {
    /// The connection's id, from connections_list.
    pub id: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct CreateParams {
    /// The name shown in the tree; unique in its folder, ignoring case.
    pub name: String,
    /// Host name or IP address.
    pub host: String,
    /// 1 to 65535; when omitted 22 for ssh, 21 for ftp and ftps, 990 for ftps_implicit.
    #[serde(default)]
    pub port: Option<i64>,
    /// ssh (the default), ftp (plain), ftps (explicit AUTH TLS) or ftps_implicit.
    #[serde(default)]
    pub kind: Option<KindArg>,
    /// The login name.
    #[serde(default)]
    pub username: Option<String>,
    /// password (the default), key, agent or interactive; FTP: password (needs username) or
    /// anonymous. Only the method: the secret itself is entered by the person in rCommander.
    #[serde(default)]
    pub auth_method: Option<AuthArg>,
    /// Path of a private key file on this machine; never the key's content.
    #[serde(default)]
    pub key_path: Option<String>,
    /// files (the default) or terminal: what a panel shows when the connection opens.
    #[serde(default)]
    pub default_view: Option<ViewArg>,
    /// The remote directory a session starts in.
    #[serde(default)]
    pub start_directory: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// The folder id to add it to; the root when omitted.
    #[serde(default)]
    pub folder_id: Option<i64>,
    /// FTP: passive (the default) or active data connections.
    #[serde(default)]
    pub ftp_data_mode: Option<FtpModeArg>,
    /// FTP: latin1 (the default) or utf8 for names on a server without UTF8 in FEAT.
    #[serde(default)]
    pub ftp_encoding: Option<FtpEncodingArg>,
    /// The theme its panel and SSH terminal draw with in the light mode: a light theme's id from
    /// theme_list; omitted, the window's.
    #[serde(default)]
    pub theme_light: Option<String>,
    /// The same for the dark mode: a dark theme's id.
    #[serde(default)]
    pub theme_dark: Option<String>,
    /// SSH: the id of the saved SSH connection to connect through (a jump host); omitted, direct.
    #[serde(default)]
    pub jump_id: Option<i64>,
    /// SSH: the id of the proxy to connect through, from connections_list; never with jump_id.
    #[serde(default)]
    pub proxy_id: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct UpdateParams {
    /// The connection's id.
    pub id: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    /// 1 to 65535.
    #[serde(default)]
    pub port: Option<i64>,
    #[serde(default)]
    pub kind: Option<KindArg>,
    /// An empty string clears it.
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub auth_method: Option<AuthArg>,
    /// Path of a private key file, never its content; an empty string clears it.
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub default_view: Option<ViewArg>,
    /// An empty string clears it.
    #[serde(default)]
    pub start_directory: Option<String>,
    /// An empty string clears them.
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub ftp_data_mode: Option<FtpModeArg>,
    #[serde(default)]
    pub ftp_encoding: Option<FtpEncodingArg>,
    /// A light theme's id from theme_list for its panel and SSH terminal; an empty string draws
    /// with the window's again.
    #[serde(default)]
    pub theme_light: Option<String>,
    /// The same for the dark mode: a dark theme's id; an empty string clears it.
    #[serde(default)]
    pub theme_dark: Option<String>,
    /// SSH: the jump host's connection id; 0 connects directly again.
    #[serde(default)]
    pub jump_id: Option<i64>,
    /// SSH: the proxy's id; 0 uses none again.
    #[serde(default)]
    pub proxy_id: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MoveParams {
    /// The connection's id.
    pub id: i64,
    /// The folder id to move it into; the root when omitted.
    #[serde(default)]
    pub folder_id: Option<i64>,
    /// Its position among the folder's connections: 0 is the first, past the last is the last;
    /// after the last when omitted. The folder's connections are numbered 0, 1, 2, ... again.
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct DeleteParams {
    /// The connection's id.
    pub id: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FolderCreateParams {
    /// The folder's name; unique among its parent's folders, ignoring case.
    pub name: String,
    /// The parent folder's id; the root when omitted.
    #[serde(default)]
    pub parent_id: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FolderRenameParams {
    /// The folder's id.
    pub id: i64,
    pub name: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FolderMoveParams {
    /// The folder's id.
    pub id: i64,
    /// The new parent folder's id; the root when omitted.
    #[serde(default)]
    pub parent_id: Option<i64>,
    /// Its position among the parent's folders: 0 is the first, past the last is the last;
    /// after the last when omitted. The parent's folders are numbered 0, 1, 2, ... again.
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct FolderDeleteParams {
    /// The folder's id.
    pub id: i64,
    /// Also delete every folder and connection inside; without it only an empty folder goes.
    #[serde(default)]
    pub recursive: bool,
}

/// An outcome as these tools answer it.
#[derive(Serialize)]
#[serde(untagged)]
enum View {
    /// The tree with the SSH sessions that are up or being set up.
    Listed {
        #[serde(flatten)]
        tree: ConnectionTree,
        sessions: Vec<SessionStatus>,
        /// The tree's items (folders, connections, credentials, proxies), on every page.
        total: usize,
        truncated: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        next_cursor: Option<String>,
    },
    Tree(ConnectionTree),
    Connection(Connection),
    Folder(ConnectionFolder),
    Deleted {
        deleted: TreeItem,
        folders: u64,
        connections: u64,
    },
    Other(Outcome),
}

fn view(outcome: Outcome) -> View {
    match outcome {
        Outcome::ConnectionTree { tree } => View::Tree(tree),
        Outcome::Connection { connection } => View::Connection(connection),
        Outcome::Folder { folder } => View::Folder(folder),
        Outcome::Deleted {
            item,
            folders,
            connections,
        } => View::Deleted {
            deleted: item,
            folders,
            connections,
        },
        other => View::Other(other),
    }
}

impl RcMcpServer {
    async fn run_connections(&self, command: Command) -> ToolResult {
        self.dispatch_as(command, view).await
    }
}

#[tool_router(router = connections_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "The connection tree in display order: folders with their folders, connections and credentials, and the root's connections and credentials, then the proxies (id, name, kind socks5 or http, host, port, username, has_password, connections: how many use it); bar_folders (the folders the drive bar shows as buttons, connections_set_folder_favourite) and sessions (the connections with an SSH session up or being set up). A connection has its fields (id, name, kind, host, port, username, auth_method, key_path, the views, themes and FTP options), has_password, has_key, has_passphrase and has_totp_seed (whether such a secret is stored), key (a private key in the vault with its certificate, or null), credential_id (the shared credential it takes its secrets from), jump_id (the jump host its sessions go through) and proxy_id (the proxy its first connection goes through); every field: the instructions. Never a password, key, passphrase or one-time code seed itself. At most limit items (folders, connections, credentials and proxies, in display order; 1000 when omitted, at most 1000) per call, the folders above them kept around them; total counts the tree's items: with truncated true, call again with next_cursor as cursor for the next page."
    )]
    pub(crate) async fn connections_list(
        &self,
        Parameters(params): Parameters<ListParams>,
    ) -> ToolResult {
        let engine = &self.context.engine;
        let pages = &self.context.list_pages.connections;
        let request = paging::print(&"connections_list");
        let start = match pages.start(request, params.cursor.as_deref()) {
            Ok(start) => start,
            Err(refused) => return Ok(refused),
        };
        let tree = match start.kept.clone() {
            Some(kept) => kept,
            None => match engine.dispatch_mcp(Command::ListConnections).await {
                Ok(Outcome::ConnectionTree { tree }) => std::sync::Arc::new(tree),
                other => return respond(other.map(view)),
            },
        };
        let total = connections_page::items(&tree);
        // The tree has no print of its own: a cursor goes on with the tree as it is by then.
        let page = match pages.page(
            request,
            0,
            &start,
            params.limit.unwrap_or(paging::PAGE),
            (&tree, total),
        ) {
            Ok(page) => page,
            Err(refused) => return Ok(refused),
        };
        respond(Ok(View::Listed {
            tree: connections_page::page(&tree, page.from, page.to),
            sessions: engine.ssh_sessions(),
            total,
            truncated: page.truncated(),
            next_cursor: page.next_cursor,
        }))
    }

    #[tool(
        description = "One connection by id, with has_password, has_key, has_passphrase and has_totp_seed saying which secrets are stored and key describing a stored private key by type, fingerprint and comment, with certificate: its OpenSSH user certificate (type, key_id, serial, principals, valid_after and valid_before in Unix seconds - null is forever - and ca_fingerprint), absent without one (never key material). Errors: connection_not_found."
    )]
    pub(crate) async fn connections_get(
        &self,
        Parameters(params): Parameters<IdParams>,
    ) -> ToolResult {
        self.run_connections(Command::GetConnection {
            id: ConnectionId(params.id),
        })
        .await
    }

    #[tool(
        description = "Add an SSH, FTP or FTPS connection to the tree, in a folder or at the root. A host and port no stored connection has yet asks the person first. Takes no secrets: a password, key or passphrase among the arguments is refused (secret_not_accepted); the person enters them in rCommander. Answers the new connection. Errors: name_empty, name_taken, host_empty, host_invalid, port_invalid, folder_not_found, auth_unsupported (FTP logs in with password or anonymous, SSH never anonymous), username_empty (FTP with a password), view_unsupported (FTP has no terminal view), control_character (a line break or other control character in the name, username or start_directory), text_too_long (a name, host or user over 255 characters), path_too_long (a key path or start directory over 4096 characters), theme_unknown, theme_wrong_mode (theme_light names a dark theme or theme_dark a light one), jump_cycle, jump_chain_too_long (more than 4 jump hosts), jump_needs_ssh (jump_id names no SSH connection, or the new one is not SSH), proxy_not_found, proxy_needs_ssh (only SSH goes through a proxy), proxy_with_jump (a proxy belongs to the first jump host's connection)."
    )]
    pub(crate) async fn connections_create(
        &self,
        Parameters(params): Parameters<CreateParams>,
    ) -> ToolResult {
        let kind = params.kind.map_or_else(ConnectionKind::default, Into::into);
        let connection = ConnectionDraft {
            name: params.name,
            kind,
            host: params.host,
            port: params.port,
            username: params.username,
            auth_method: params
                .auth_method
                .map_or_else(AuthMethod::default, Into::into),
            key_path: params.key_path,
            default_view: params
                .default_view
                .map_or_else(DefaultView::default, Into::into),
            start_directory: params.start_directory,
            notes: params.notes,
            ftp_data_mode: params.ftp_data_mode.map(Into::into),
            ftp_encoding: params.ftp_encoding.map(Into::into),
            theme_light: params.theme_light,
            theme_dark: params.theme_dark,
            jump_id: params.jump_id.map(ConnectionId),
            proxy_id: params.proxy_id.map(ProxyId),
        };
        self.run_connections(Command::CreateConnection {
            folder_id: params.folder_id.map(FolderId),
            connection,
        })
        .await
    }

    #[tool(
        description = "Change fields of a connection; omitted fields stay, an empty string clears username, key_path, start_directory, notes, theme_light or theme_dark, jump_id 0 the jump host, proxy_id 0 the proxy. A change of the themes alone keeps an open session. A change to a host and port no stored connection has yet asks the person first. Takes no secrets (secret_not_accepted). The host, port, kind and username of a connection with a stored password, key or passphrase are changed only in rCommander's window (endpoint_change_needs_gui), and so are those of a jump host it goes through: the secret would go to the new endpoint. Answers the changed connection. Errors: connection_not_found, name_empty, name_taken, host_empty, host_invalid, port_invalid, auth_unsupported, username_empty, view_unsupported, control_character, text_too_long, path_too_long, theme_unknown, theme_wrong_mode, endpoint_change_needs_gui (also for a new jump_id or proxy_id: the route decides which server answers under the name; one that goes through a proxy, its own or its first jump host's, keeps jump_id and proxy_id whether it has secrets or not), jump_cycle, jump_chain_too_long, jump_needs_ssh, proxy_not_found, proxy_needs_ssh, proxy_with_jump (a connection has a jump host or a proxy, never both)."
    )]
    pub(crate) async fn connections_update(
        &self,
        Parameters(params): Parameters<UpdateParams>,
    ) -> ToolResult {
        let patch = ConnectionPatch {
            name: params.name,
            kind: params.kind.map(Into::into),
            host: params.host,
            port: params.port,
            username: params.username,
            auth_method: params.auth_method.map(Into::into),
            key_path: params.key_path,
            default_view: params.default_view.map(Into::into),
            start_directory: params.start_directory,
            notes: params.notes,
            ftp_data_mode: params.ftp_data_mode.map(Into::into),
            ftp_encoding: params.ftp_encoding.map(Into::into),
            theme_light: params.theme_light,
            theme_dark: params.theme_dark,
            jump_id: params.jump_id,
            proxy_id: params.proxy_id,
        };
        self.run_connections(Command::UpdateConnection {
            id: ConnectionId(params.id),
            patch,
        })
        .await
    }

    #[tool(
        description = "Move a connection into a folder (the root when folder_id is omitted), after its last connection or to the position sort_order among its connections (0 is the first); moving it within its own folder reorders it. Errors: connection_not_found, folder_not_found, name_taken."
    )]
    pub(crate) async fn connections_move(
        &self,
        Parameters(params): Parameters<MoveParams>,
    ) -> ToolResult {
        self.run_connections(Command::MoveConnection(rc_engine::MoveConnectionRequest {
            id: ConnectionId(params.id),
            folder_id: params.folder_id.map(FolderId),
            sort_order: params.sort_order,
        }))
        .await
    }

    #[tool(
        description = "Delete a connection. Destructive: the first call answers with a question and a confirmation code; ask the person, and only if they agree call again with confirmation set to the code. Errors: connection_not_found, connection_is_jump_host (other connections go through it; change those first)."
    )]
    pub(crate) async fn connections_delete(
        &self,
        Parameters(params): Parameters<DeleteParams>,
    ) -> ToolResult {
        self.run_connections(Command::DeleteConnection {
            id: ConnectionId(params.id),
        })
        .await
    }

    #[tool(
        description = "Add a folder to the connection tree, in a parent folder or at the root. Folders nest at most 32 levels. Answers the new folder. Errors: name_empty, name_taken, folder_not_found, folder_too_deep, text_too_long (a name over 255 characters)."
    )]
    pub(crate) async fn connections_folder_create(
        &self,
        Parameters(params): Parameters<FolderCreateParams>,
    ) -> ToolResult {
        self.run_connections(Command::CreateFolder {
            parent_id: params.parent_id.map(FolderId),
            name: params.name,
        })
        .await
    }

    #[tool(
        description = "Rename a connection folder. Errors: folder_not_found, name_empty, name_taken, text_too_long (a name over 255 characters)."
    )]
    pub(crate) async fn connections_folder_rename(
        &self,
        Parameters(params): Parameters<FolderRenameParams>,
    ) -> ToolResult {
        self.run_connections(Command::RenameFolder {
            id: FolderId(params.id),
            name: params.name,
        })
        .await
    }

    #[tool(
        description = "Move a connection folder with everything inside into another folder (the root when parent_id is omitted), after its last folder or to the position sort_order among its folders (0 is the first); moving it within its own parent reorders it. Never into itself or one of its subfolders (folder_cycle). Errors: folder_not_found, folder_cycle, folder_too_deep, name_taken, text_too_long."
    )]
    pub(crate) async fn connections_folder_move(
        &self,
        Parameters(params): Parameters<FolderMoveParams>,
    ) -> ToolResult {
        self.run_connections(Command::MoveFolder(rc_engine::MoveFolderRequest {
            id: FolderId(params.id),
            parent_id: params.parent_id.map(FolderId),
            sort_order: params.sort_order,
        }))
        .await
    }

    #[tool(
        description = "Delete a connection folder: an empty one, or with recursive=true everything inside it. Destructive: needs a confirmation code like connections_delete. Answers how many folders and connections went. Errors: folder_not_found, folder_not_empty, connection_is_jump_host (a connection outside goes through one inside)."
    )]
    pub(crate) async fn connections_folder_delete(
        &self,
        Parameters(params): Parameters<FolderDeleteParams>,
    ) -> ToolResult {
        self.run_connections(Command::DeleteFolder {
            id: FolderId(params.id),
            recursive: params.recursive,
        })
        .await
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
