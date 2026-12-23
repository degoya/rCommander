//! The `drives` tool group: the drive bar (`drives.list`), the connections open now
//! (`drives.connections`, RC-110-38), changing a panel's drive
//! (`panel.change_drive`) and disconnecting a network drive (`drives.unmap_network`,
//! destructive). The drive menu (`panel.drive_menu`) is the window's, and so is mapping a network
//! drive (`drives.map_network`): the system's credential dialog needs a person.

use rc_engine::Command;
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::{RcMcpServer, answer::ToolResult, tools::panels::PanelArg};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DrivesListParams {
    /// Ask every drive again, network drives included (which may wake a sleeping share), and
    /// read the WSL distributions again. Default false.
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeDriveParams {
    /// The drive: an id from drives_list, a drive letter (c, C:, C:\) or a label such as a WSL
    /// distribution's name.
    pub drive: String,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct UnmapNetworkParams {
    /// The network drive, as drives_list lists it with kind network: its letter (Z, Z:, Z:\) on
    /// Windows, its id (the mount point, /Volumes/<share>) on macOS.
    pub drive: String,
    /// Disconnect even while files on the drive are open; programs may lose unsaved data.
    /// Default false: open files fail with network_drive_in_use.
    #[serde(default)]
    pub force: bool,
}

#[tool_router(router = drives_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "List the drive bar: every drive (group drives: id such as C:, label, kind fixed/removable/network/optical/ram/unknown, root, state ready/not_ready/waiting/unknown, volume, space.free and space.total in bytes), then the portable devices (group devices, kind device, id device:<device id>: phones, tablets and cameras over USB/MTP; panel_change_drive opens one, failing with device_unavailable while it is locked or not set to file transfer; its files are copied, moved and deleted with the usual file tools; listed with the setting drives.portable_devices on), then the WSL distributions (group wsl) and the servers (group servers, id server:<connection id>; folder: their folders in the connection tree from the root down; an SSH server has an sftp root and opens with panel_change_drive, an FTP server has no root yet; terminal: true marks an SSH server whose connection opens as a terminal - its entry in the window starts a shell on it, as terminal_open_ssh does, while panel_change_drive shows its files all the same; quick connections of the window have negative ids), then the trees of the file-system plugins (group plugins, kind plugin, id plugin:<plugin id>, remote <scheme>:///, what the paths there start with in list_dir, files_stat and the ops tools) and the open or top-level connections of connection plugins (id plugin:<plugin id>:<connection id>, as in plugin_connections_list). A drive that does not answer within 2 seconds is waiting; network drives are only asked with refresh."
    )]
    pub(crate) async fn drives_list(
        &self,
        Parameters(params): Parameters<DrivesListParams>,
    ) -> ToolResult {
        self.dispatch_mcp(Command::ListDrives {
            refresh: params.refresh,
        })
        .await
    }

    #[tool(
        description = "List the connections with a session open now, which the drive bar shows as buttons of their own: an SSH connection whose session is up (its files open over SFTP) and an FTP or FTPS connection whose session is kept. Each has drive (server:<connection id>, what panel_change_drive takes), connection_id, name, kind (ssh, ftp, ftps, ftps_implicit) and last_dir: the folder a panel showed last on it, where panel_change_drive returns while the session is open (absent before any). connections_disconnect ends a session. The window's quick connections are not listed."
    )]
    pub(crate) async fn drives_connections(&self) -> ToolResult {
        self.dispatch_mcp(Command::ListOpenConnections).await
    }

    #[tool(
        description = "Show a drive in a panel, as a click in the drive bar does: when the other panel shows that drive and this panel is on another one, the panel goes to the other panel's folder (setting drives.follow_other_panel, on by default); else it returns to the directory it last showed on that drive, else the drive's root. Answers the panel's new state. Errors: drive_not_found (no such entry), drive_not_ready (no medium, unreachable, or no answer within 2 seconds; the panel stays), backend_unavailable. A server (id server:<connection id>) with a session open (drives_connections) returns to the folder either panel showed last on it; otherwise it opens in the directory this panel last showed there, else its start directory or where its login starts: an SSH server over SFTP, its login failing with the codes of connections_connect; an FTP or FTPS server over FTP, failing with the FTP codes (ftp_login_failed, certificate_unknown, ...), vault_locked or password_not_stored."
    )]
    pub(crate) async fn panel_change_drive(
        &self,
        Parameters(params): Parameters<ChangeDriveParams>,
    ) -> ToolResult {
        self.run(Command::ChangeDrive {
            panel: params.panel.map(Into::into),
            drive: params.drive,
        })
        .await
    }

    #[tool(
        description = "Disconnect a network drive (kind network in drives_list): on Windows a drive letter, remote its \\\\server\\share, also forgotten for the next sign-in; on macOS a share mounted under /Volumes (id the mount point, remote its smb://server/share), unmounted. Destructive: the first call answers with a question and a confirmation code; ask the person, and only if they agree call again with confirmation set to the code. Without force, open files on the drive fail with network_drive_in_use - ask the person before calling again with force=true. Answers the drive bar as it is afterwards. Mapping a network drive is for the person in the rCommander window only (the system asks for the credentials). Linux has no network drive commands. Errors: drive_not_found, drive_not_network, network_drive_in_use, network_drives_unsupported, network_drive_failed."
    )]
    pub(crate) async fn drives_unmap_network(
        &self,
        Parameters(params): Parameters<UnmapNetworkParams>,
    ) -> ToolResult {
        self.dispatch_mcp(Command::UnmapNetworkDrive {
            drive: params.drive,
            force: params.force,
        })
        .await
    }
}

// The tests expect a Unix root as the first drive; Windows answers with its letters.
#[cfg(all(test, not(windows)))]
#[path = "drives_tests.rs"]
mod tests;
