//! The Updates page of the settings (RC-100-05 ... RC-100-07, RC-100-84): what runs, the last
//! check, the offer with its notes and the buttons. A portable installation has one button for
//! download and install, "Install and restart"; a package manager's copies its command; an
//! unknown one only downloads.

use iced::{
    Alignment, Element,
    widget::{Column, Row, row},
};
use rc_engine::{DownloadState, Engine, InstallProgress, InstallStep, UpdateStatus};

use super::{UpdateMsg, wrap};
use crate::app::Message;
use crate::{
    format,
    i18n::{error_text, t},
    theme::{
        self, Tokens,
        fit::{label, prose},
        icon::Icon,
        layout,
    },
};

/// What the page says about an install: the one under way, or why the last did not go ahead.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::app) struct InstallShown {
    pub(super) running: Option<InstallProgress>,
    /// The version and the reason's code.
    pub(super) failed: Option<(String, String)>,
}

impl InstallShown {
    /// What `engine` knows now; it reads no disk.
    pub(super) fn of(engine: &Engine) -> Self {
        Self {
            running: engine.update_install_progress(),
            failed: engine.update_install_failure(),
        }
    }
}

/// The step an install is at, in words.
fn step_line(step: InstallStep) -> &'static str {
    match step {
        InstallStep::Downloading => t!("update.install.downloading"),
        InstallStep::WaitingForQueue => t!("update.install.waiting"),
        InstallStep::Preparing => t!("update.install.preparing"),
        InstallStep::SavingDatabase => t!("update.install.saving"),
        InstallStep::StartingUpdater => t!("update.install.starting"),
        InstallStep::Restarting => t!("update.install.restarting"),
    }
}

/// The install under way in words: what is installed, that it restarts, and the step it is at.
pub(super) fn install_line(install: &InstallProgress) -> String {
    let running = t!("update.install.running", version = install.version);
    format!("{running} {}", step_line(install.step))
}

/// The same in the status bar's one short line: what it still waits for, then that it installs
/// and restarts. The whole is in its tooltip.
pub(super) fn install_status(install: &InstallProgress) -> String {
    match install.step {
        InstallStep::Downloading | InstallStep::WaitingForQueue => {
            step_line(install.step).to_owned()
        }
        _ => t!("update.install.running", version = install.version),
    }
}

/// Why the last install did not go ahead; the failed download has a line of its own.
pub(super) fn failure_line(status: &UpdateStatus, install: &InstallShown) -> Option<String> {
    if install.running.is_some() || matches!(status.download, DownloadState::Failed { .. }) {
        return None;
    }
    let (version, code) = install.failed.as_ref()?;
    Some(t!(
        "update.notice.failed",
        version = version,
        reason = error_text(code)
    ))
}

/// The Updates page above its switches: what runs, the last check, the offer with its notes and
/// the buttons.
pub(in crate::app) fn page<'a>(
    status: Option<&UpdateStatus>,
    install: &InstallShown,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let Some(status) = status else {
        return label(t!("settings.loading")).into();
    };
    let hint = |text: String| prose(text).color(tokens.text_secondary);
    let mut page = Column::new().spacing(8);
    page = page.push(label(t!(
        "update.page.running",
        version = status.running_version,
        channel = status.channel
    )));
    page = page.push(hint(last_check(status)));
    if let Some(reason) = &status.install_reason {
        page = page.push(hint(error_text(reason)));
    }
    if let Some(line) = manager_line(status) {
        page = page.push(label(line));
    }
    let offer = status.offer.as_ref();
    match offer {
        Some(offer) => {
            let size = offer.artifact.as_ref().map_or(0, |artifact| artifact.size);
            page = page.push(
                label(t!(
                    "update.page.offer",
                    version = offer.version,
                    date = format::day(offer.released_at),
                    size = format::size(size)
                ))
                .font(theme::UI_FONT_STRONG),
            );
            if !offer.notes.is_empty() {
                page = page.push(prose(offer.notes.clone()));
            }
        }
        None if up_to_date(status) => {
            page = page.push(hint(t!("update.page.up_to_date").to_owned()));
        }
        None => {}
    }
    page = page.push(hint(download_line(&status.download)));
    if status.install_after_download && install.running.is_none() {
        page = page.push(hint(t!("update.page.install_after_download").to_owned()));
    }
    if status.offer.is_some() && status.install_kind == "portable" {
        page = page.push(hint(t!("update.page.install_ends").to_owned()));
    }
    if let Some(failure) = failure_line(status, install) {
        page = page.push(prose(failure).color(tokens.status.danger));
    }
    if let Some(running) = &install.running {
        page = page.push(
            row![
                theme::cubes::spinner(install_line(running), tokens.accent_text),
                prose(install_line(running)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    page.push(buttons(status, install.running.is_some())).into()
}

/// "Update it with Scoop: scoop update rcommander" for a manager's installation.
pub(super) fn manager_line(status: &UpdateStatus) -> Option<String> {
    let command = status.install_command.as_deref()?;
    let manager = rc_update::InstallKind::parse(&status.install_kind)
        .and_then(rc_update::InstallKind::manager_name)
        .unwrap_or(status.install_kind.as_str());
    Some(t!(
        "update.page.manager_command",
        manager = manager,
        command = command
    ))
}

/// Whether the page may say that no newer version is offered: not beside a check that failed.
pub(super) fn up_to_date(status: &UpdateStatus) -> bool {
    status.offer.is_none() && status.last_code.is_none()
}

fn last_check(status: &UpdateStatus) -> String {
    match (&status.last_check, &status.last_code) {
        (None, _) => t!("update.page.never_checked").to_owned(),
        (Some(at), None) => t!("update.page.checked", time = format::instant(*at)),
        (Some(at), Some(code)) => t!(
            "update.page.check_failed",
            time = format::instant(*at),
            reason = error_text(code)
        ),
    }
}

fn download_line(download: &DownloadState) -> String {
    match download {
        DownloadState::None => String::new(),
        DownloadState::Running { received, total } => t!(
            "update.page.downloading",
            received = format::size(*received),
            total = format::size(*total)
        ),
        DownloadState::Ready { .. } => t!("update.page.downloaded").to_owned(),
        DownloadState::Failed { code } => {
            t!("update.page.download_failed", reason = error_text(code))
        }
    }
}

/// What a button of the Updates page does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PageAction {
    CheckNow,
    Download,
    OpenFolder,
    CopyAddress,
    CopyCommand,
    Install,
    /// "Install once the queue is empty": never pressable.
    InstallWhenEmpty,
}

/// One button of the Updates page: what it does, whether it can now, and whether it is the
/// page's main button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PageButton {
    pub(super) action: PageAction,
    pub(super) enabled: bool,
    pub(super) primary: bool,
}

/// The page's buttons in their order (RC-100-84): a portable installation has one button for
/// download and install, "Install and restart"; a package manager's keeps "Download" and copies
/// its command; an unknown one only downloads.
///
/// While an install runs (`installing`) the main button rests.
pub(super) fn page_buttons(status: &UpdateStatus, installing: bool) -> Vec<PageButton> {
    let artifact = status
        .offer
        .as_ref()
        .is_some_and(|offer| offer.artifact.is_some());
    let ready = matches!(status.download, DownloadState::Ready { .. });
    let running = matches!(status.download, DownloadState::Running { .. });
    let portable = status.install_kind == "portable";
    let button = |action, enabled, primary| PageButton {
        action,
        enabled,
        primary,
    };
    let download = artifact && !ready && !running;
    let mut buttons = vec![button(PageAction::CheckNow, true, false)];
    if status.install_command.is_some() {
        buttons.push(button(PageAction::Download, download, false));
    }
    buttons.push(button(PageAction::OpenFolder, ready, false));
    buttons.push(button(PageAction::CopyAddress, artifact, false));
    buttons.push(if status.install_command.is_some() {
        button(PageAction::CopyCommand, true, true)
    } else if !portable {
        button(PageAction::Download, download, true)
    } else if status.queue_busy {
        button(PageAction::InstallWhenEmpty, false, true)
    } else {
        let waiting = running || installing || status.installing || status.install_after_download;
        button(PageAction::Install, artifact && !waiting, true)
    });
    buttons
}

/// The page's buttons, each a stop of the focus ring (`layout`'s helpers); one that cannot act
/// now is drawn disabled.
fn buttons<'a>(status: &UpdateStatus, installing: bool) -> Element<'a, Message> {
    let row =
        page_buttons(status, installing)
            .into_iter()
            .fold(Row::new().spacing(8), |row, shown| {
                let (icon, caption, message) = match shown.action {
                    PageAction::CheckNow => (
                        Icon::Refresh,
                        t!("update.page.check_now"),
                        UpdateMsg::CheckNow,
                    ),
                    PageAction::Download => (
                        Icon::Download,
                        t!("update.page.download"),
                        UpdateMsg::Download,
                    ),
                    PageAction::OpenFolder => (
                        Icon::Open,
                        t!("update.page.open_folder"),
                        UpdateMsg::OpenFolder,
                    ),
                    PageAction::CopyAddress => (
                        Icon::Copy,
                        t!("update.page.copy_address"),
                        UpdateMsg::CopyAddress,
                    ),
                    PageAction::CopyCommand => (
                        Icon::Copy,
                        t!("update.page.copy_command"),
                        UpdateMsg::CopyCommand,
                    ),
                    PageAction::Install => {
                        (Icon::Resume, t!("update.page.install"), UpdateMsg::Install)
                    }
                    PageAction::InstallWhenEmpty => (
                        Icon::Resume,
                        t!("update.page.install_when_empty"),
                        UpdateMsg::Install,
                    ),
                };
                let message = shown.enabled.then(|| wrap(message));
                row.push(if shown.primary {
                    layout::primary_icon_button(icon, caption, message)
                } else {
                    layout::secondary_icon_button(icon, caption, message)
                })
            });
    // A second line where the words are longer: the main button stands last.
    row.wrap().vertical_spacing(8).into()
}
