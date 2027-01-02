//! The self-update in the window (RC-100-05 ... RC-100-07): the notice in the status bar, the
//! Updates page of the settings, the start of the engine's checks and the half-minute look of
//! "install when idle".
//!
//! The notice is quiet: one line at the status bar's left with "What's new" and "Later", never a
//! window of its own and never the focus. After an update, "Updated to X" offers "What's new",
//! which opens the changelog in the browser (the About page's address) and puts the notice away,
//! and "Close" - the Updates page has nothing new then, and "Later" would mean nothing. For an
//! offer, "What's new" opens the settings on the Updates page,
//! which shows the version, the date, the size and the release notes as plain text, and the
//! buttons: Check now, Open folder (the panel goes there), Copy the download address (the way
//! past a proxy that asks for a login; nothing here starts a browser), and Install and restart
//! with what ends with it. Install and restart downloads first when it must and installs once
//! the download is checked (RC-100-84), so a portable installation has no Download button. A
//! running, waiting or paused job holds the install back; changes in the diff window that are not
//! saved are asked about before the hand-over. "Updated to X" shows only while X runs.
//!
//! An installation a package manager owns (Scoop, Homebrew, winget, apt, dnf; RC-100-52 ...
//! RC-100-54) never installs: the page says so with the reason and shows the manager's command,
//! and "Copy command" stands where "Install and restart" would. An unknown installation does not
//! install itself either: "Download" is its main button.

use std::{
    hash::{Hash, Hasher},
    path::Path,
    time::Duration,
};

use iced::{
    Alignment, Element, Subscription, Task,
    futures::{Stream, stream},
    widget::{Space, button, row, text},
};
use rc_engine::{
    Command, DownloadState, Engine, EngineEvent, InstallStep, UpdateNotice, UpdateStatus,
    about::AboutLinkKind,
};

use super::{
    App, Effect, Message,
    compare::Then,
    settings::{Page, SettingsMessage},
    viewer::links,
};
use crate::{
    i18n::{error_text, t},
    theme::{self, Tokens, fit::label_or_glyph},
};

#[path = "update_ui_page.rs"]
mod page_view;

pub(in crate::app) use page_view::{InstallShown, page};
#[cfg(test)]
use page_view::{PageAction, PageButton, manager_line, page_buttons, up_to_date};

/// How often "install when idle" looks.
const IDLE_LOOK: Duration = Duration::from_secs(30);

/// What the notice, the Updates page and the background send.
#[derive(Debug, Clone)]
pub enum UpdateMsg {
    /// The engine's self-update started (the subscription's first message).
    Started,
    /// Half a minute passed: "install when idle" looks.
    Tick,
    /// The look ended, or an update was taken back; a hand-over ends the window through the
    /// engine's `Quit`.
    Looked,
    /// "What's new": the settings on the Updates page.
    WhatsNew,
    /// "Later" (an offer, a failure) or "Close" (after an update): the notice goes until the
    /// next check.
    Later,
    /// "What's new" after an update: the changelog in the browser, and the notice goes.
    Changelog,
    /// The browser was handed the changelog (or refused it); nothing follows.
    ChangelogOpened,
    CheckNow,
    Download,
    /// The panel goes to the folder of the downloaded file.
    OpenFolder,
    /// The artifact's address to the clipboard.
    CopyAddress,
    /// The package manager's update command to the clipboard.
    CopyCommand,
    Install,
    /// The engine's status, read for the Updates page.
    Status(Box<UpdateStatus>),
}

fn wrap(message: UpdateMsg) -> Message {
    Message::Update(message)
}

/// Reads the engine's status for the Updates page.
pub(super) fn status_task(engine: &Engine) -> Effect {
    let engine = engine.clone();
    Effect::Task(Task::perform(
        async move { engine.update_status().await },
        |status| wrap(UpdateMsg::Status(Box::new(status))),
    ))
}

impl App {
    /// The self-update's share of every message: its own, the engine's update events, the
    /// menu's "Check for updates...", and every key and click for the quiet of `when_idle`.
    pub(super) fn update_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        match message {
            Message::Update(message) => Some(self.on_update(message.clone())),
            Message::Engine(EngineEvent::Update | EngineEvent::UpdateProgress { .. }) => {
                // At once, before the status is read: the click is answered here (#55).
                self.show_install();
                Some(match self.settings {
                    Some(_) => vec![status_task(&self.engine)],
                    None => Vec::new(),
                })
            }
            // The question about changes not saved before the hand-over; saved meanwhile, it installs.
            Message::Engine(EngineEvent::UpdateHeld) => Some(
                self.unsaved_first(Then::Install)
                    .unwrap_or_else(|| self.dispatch_update(Command::InstallUpdate {})),
            ),
            Message::Settings(SettingsMessage::OpenPage(Page::Updates)) => {
                let mut effects = self.settings_message(SettingsMessage::OpenPage(Page::Updates));
                effects.push(Effect::Dispatch(
                    self.active,
                    vec![Command::CheckForUpdates {}],
                ));
                Some(effects)
            }
            Message::Key(_) | Message::KeyCaptured(_) | Message::Press => {
                self.engine.note_input();
                None
            }
            _ => None,
        }
    }

    fn on_update(&mut self, message: UpdateMsg) -> Vec<Effect> {
        match message {
            UpdateMsg::Started | UpdateMsg::Looked | UpdateMsg::ChangelogOpened => Vec::new(),
            UpdateMsg::Tick => {
                let engine = self.engine.clone();
                let dialog_open = self.idle_update_waits();
                vec![Effect::Task(Task::perform(
                    async move { engine.update_idle_tick(dialog_open).await },
                    |_| wrap(UpdateMsg::Looked),
                ))]
            }
            UpdateMsg::WhatsNew => {
                let mut effects = self.settings_message(SettingsMessage::OpenPage(Page::Updates));
                effects.push(status_task(&self.engine));
                effects
            }
            UpdateMsg::Later => {
                self.engine.dismiss_update_notice();
                Vec::new()
            }
            UpdateMsg::Changelog => {
                self.engine.dismiss_update_notice();
                match changelog_url() {
                    Some(url) => vec![Effect::Task(Task::perform(links::open(url), |_| {
                        wrap(UpdateMsg::ChangelogOpened)
                    }))],
                    // No published changelog: the Updates page, as for an offer.
                    None => self.on_update(UpdateMsg::WhatsNew),
                }
            }
            UpdateMsg::CheckNow => self.dispatch_update(Command::CheckForUpdates {}),
            UpdateMsg::Download => self.dispatch_update(Command::DownloadUpdate {}),
            UpdateMsg::Install => self.dispatch_update(Command::InstallUpdate {}),
            UpdateMsg::OpenFolder => {
                let folder = self.downloaded_file().and_then(|file| {
                    Path::new(&file)
                        .parent()
                        .map(|folder| folder.to_string_lossy().into_owned())
                });
                let Some(path) = folder else {
                    return Vec::new();
                };
                self.settings = None;
                let panel = self.active;
                vec![Effect::Dispatch(
                    panel,
                    vec![Command::Navigate {
                        panel: Some(panel),
                        path,
                    }],
                )]
            }
            UpdateMsg::CopyAddress => {
                let address = self.shown_updates().and_then(|status| {
                    status
                        .offer
                        .as_ref()?
                        .artifact
                        .as_ref()
                        .map(|artifact| artifact.url.clone())
                });
                match address {
                    Some(address) => vec![Effect::Task(iced::clipboard::write(address))],
                    None => Vec::new(),
                }
            }
            UpdateMsg::CopyCommand => {
                match self
                    .shown_updates()
                    .and_then(|status| status.install_command.clone())
                {
                    Some(command) => vec![Effect::Task(iced::clipboard::write(command))],
                    None => Vec::new(),
                }
            }
            UpdateMsg::Status(status) => {
                if let Some(dialog) = self.settings.as_mut() {
                    dialog.set_updates(status);
                }
                self.show_install();
                Vec::new()
            }
        }
    }

    /// The open settings show the install as the engine knows it now.
    fn show_install(&mut self) {
        let shown = InstallShown::of(&self.engine);
        if let Some(dialog) = self.settings.as_mut() {
            dialog.set_install(shown);
        }
    }

    /// Whether an update waits for this window to end.
    pub(super) fn update_waits_for_the_end(&self) -> bool {
        self.engine
            .update_install_progress()
            .is_some_and(|install| install.step == InstallStep::Restarting)
    }

    /// The window stays after all: an update that waits for its end is taken back, so the button
    /// works again and the reason shows. Nothing without one.
    pub(super) fn take_update_back(&self) -> Vec<Effect> {
        if !self.update_waits_for_the_end() {
            return Vec::new();
        }
        let engine = self.engine.clone();
        vec![Effect::Task(Task::perform(
            async move { engine.withdraw_update().await },
            |()| wrap(UpdateMsg::Looked),
        ))]
    }

    /// Whether something open keeps the update from installing while idle: a dialog, the
    /// settings, or changes in the diff window or an editor window that are not saved, whichever
    /// window has the keyboard.
    pub(super) fn idle_update_waits(&self) -> bool {
        self.dialog_open() || self.settings.is_some() || self.any_unsaved()
    }

    /// A command of the Updates page; the engine's events bring the page up to date.
    fn dispatch_update(&self, command: Command) -> Vec<Effect> {
        vec![Effect::Dispatch(self.active, vec![command])]
    }

    /// The status the open settings dialog shows.
    fn shown_updates(&self) -> Option<&UpdateStatus> {
        self.settings.as_ref()?.updates()
    }

    fn downloaded_file(&self) -> Option<String> {
        match &self.shown_updates()?.download {
            DownloadState::Ready { file } => Some(file.clone()),
            _ => None,
        }
    }
}

/// The changelog's published address, the one the About page opens.
pub(super) fn changelog_url() -> Option<String> {
    rc_engine::about::about()
        .links
        .into_iter()
        .find(|link| link.kind == AboutLinkKind::Changelog && link.published)
        .and_then(|link| link.url)
}

/// The notice's two actions: the first one's caption and message, and the caption of the one
/// that puts the notice away ([`UpdateMsg::Later`]).
pub(super) struct NoticeActions {
    pub(super) first: (&'static str, UpdateMsg),
    pub(super) away: &'static str,
}

/// The actions of `notice`: after an update the changelog and "Close"; else the Updates page and
/// "Later".
pub(super) fn notice_actions(notice: &UpdateNotice, first: &'static str) -> NoticeActions {
    match notice {
        UpdateNotice::UpdatedTo { .. } => NoticeActions {
            first: (first, UpdateMsg::Changelog),
            away: t!("update.notice.close"),
        },
        _ => NoticeActions {
            first: (first, UpdateMsg::WhatsNew),
            away: t!("update.notice.later"),
        },
    }
}

/// The notice at the status bar's left, with its two actions; nothing without one. While an
/// install runs, that and its step, whatever started it and whether or not the settings are open.
pub(super) fn notice<'a>(app: &App, tokens: &'static Tokens) -> Element<'a, Message> {
    if let Some(install) = app.engine.update_install_progress() {
        let line = label_or_glyph(page_view::install_status(&install))
            .size(theme::STATUS_SIZE)
            .color(tokens.accent_text)
            .wrapping(text::Wrapping::None);
        return row![
            theme::cubes::spinner(page_view::install_line(&install), tokens.accent_text),
            theme::fit::tip(line, page_view::install_line(&install), tokens),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into();
    }
    let Some(notice) = app.engine.update_notice() else {
        return Space::new().into();
    };
    let (line, action) = notice_line(&notice);
    let actions = notice_actions(&notice, action);
    let link = |caption: &'static str, message: UpdateMsg| {
        button(
            label_or_glyph(caption)
                .size(theme::STATUS_SIZE)
                .color(tokens.accent_text)
                .wrapping(text::Wrapping::None),
        )
        .padding(0)
        .style(button::text)
        .on_press(wrap(message))
    };
    row![
        label_or_glyph(line)
            .size(theme::STATUS_SIZE)
            .color(tokens.accent_text)
            .wrapping(text::Wrapping::None),
        link(actions.first.0, actions.first.1),
        link(actions.away, UpdateMsg::Later),
    ]
    .spacing(8)
    .into()
}

/// The notice's text and the caption of its first action.
pub(super) fn notice_line(notice: &UpdateNotice) -> (String, &'static str) {
    match notice {
        UpdateNotice::Available {
            version,
            on_quit: false,
        } => (
            t!("update.notice.available", version = version),
            t!("update.notice.whats_new"),
        ),
        UpdateNotice::Available {
            version,
            on_quit: true,
        } => (
            t!("update.notice.on_quit", version = version),
            t!("update.notice.whats_new"),
        ),
        UpdateNotice::UpdatedTo { version, .. } => (
            t!("update.notice.updated", version = version),
            t!("update.notice.whats_new"),
        ),
        UpdateNotice::Failed { version, code } => (
            t!(
                "update.notice.failed",
                version = version,
                reason = error_text(code)
            ),
            t!("update.notice.details"),
        ),
    }
}

/// Starts the engine's self-update once the window runs, then looks every half minute.
pub(super) fn subscription(engine: &Engine) -> Subscription<Message> {
    Subscription::run_with(Updates(engine.clone()), updates)
}

/// The engine whose self-update the window runs; one per window.
struct Updates(Engine);

impl Hash for Updates {
    fn hash<H: Hasher>(&self, state: &mut H) {
        "rcommander.updates".hash(state);
    }
}

fn updates(updates: &Updates) -> impl Stream<Item = Message> + use<> {
    stream::unfold((updates.0.clone(), false), |(engine, started)| async move {
        if !started {
            if let Ok(executable) = std::env::current_exe() {
                engine.start_updates(&executable).await;
            }
            return Some((wrap(UpdateMsg::Started), (engine, true)));
        }
        tokio::time::sleep(IDLE_LOOK).await;
        Some((wrap(UpdateMsg::Tick), (engine, true)))
    })
}

#[cfg(test)]
#[path = "update_ui_tests.rs"]
mod tests;
