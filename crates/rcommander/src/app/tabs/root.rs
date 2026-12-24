//! A server's files as root at their tab (RC-120-78): the red shield before the title - a shape of
//! its own, so it does not stand on the colour alone - the tab menu's switch between root and the
//! login user, and the offer beside a refused folder. The path bar and the panel say nothing more.

use iced::{
    Element,
    widget::{Space, button, row, text},
};
use rc_engine::{Command, PanelId, TabId, TabView, VfsPath, user_commands::symbols};

use super::{TabsMessage, popup::Popup};
use crate::{
    app::{App, Effect, Message},
    i18n::t,
    theme::{self, Tokens, fit, fonts::AreaFont},
};

/// The shield of the symbol collection.
const SHIELD: &str = "rc-symbol:shield";
/// Between the shield and the title.
const GAP: f32 = 3.0;

/// What the tab menu, the offer and the shield say and do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootMsg {
    /// A panel's way to this folder was refused with this error code.
    Refused(PanelId, String, &'static str),
    /// The offer taken: for this run, or for good with `true`.
    Take(bool),
    Dismiss,
}

/// A folder the login user may not open, offered as root while its panel stays where it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootOffer {
    panel: PanelId,
    folder: String,
    /// What the panel shows meanwhile: once it shows something else, the offer is over.
    at: VfsPath,
}

/// Whether `tab` shows a server's files as root.
pub(super) fn is_root(tab: &TabView) -> bool {
    tab.path.backend.is_root()
}

/// What the shield adds to a tab's width in `font`.
pub(super) fn shield_width(tab: &TabView, font: AreaFont) -> f32 {
    if is_root(tab) { font.size + GAP } else { 0.0 }
}

/// `title` with the shield before it on a tab that shows files as root.
pub(super) fn marked<'a>(
    title: text::Text<'a>,
    tab: &TabView,
    font: AreaFont,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let glyph = symbols::of_path(SHIELD).filter(|_| is_root(tab));
    match glyph {
        Some(symbol) => row![
            text(symbol.glyph)
                .font(theme::symbols::FONT)
                .size(font.size)
                .color(tokens.status.danger),
            title
        ]
        .spacing(GAP)
        .align_y(iced::Alignment::Center)
        .into(),
        None => title.into(),
    }
}

/// A tab's tooltip: the whole path of a shortened title, and whose files these are.
pub(super) fn tip(tab: &TabView, shortened: Option<String>) -> Option<String> {
    let root = is_root(tab).then(|| t!("tabs.root").to_owned());
    match (shortened, root) {
        (Some(path), Some(root)) => Some(format!("{root}: {path}")),
        (path, root) => path.or(root),
    }
}

/// The offer at the status bar's left: as root for this run, for good, or not.
pub(in crate::app) fn offer<'a>(app: &App, tokens: &'static Tokens) -> Element<'a, Message> {
    let Some(offer) = app.root_offer() else {
        return Space::new().into();
    };
    let link = |caption: &'static str, message: RootMsg| {
        button(
            fit::label_or_glyph(caption)
                .size(theme::STATUS_SIZE)
                .color(tokens.accent_text)
                .wrapping(text::Wrapping::None),
        )
        .padding(0)
        .style(button::text)
        .on_press(Message::Tabs(TabsMessage::Root(message)))
    };
    let open = link(t!("root.open"), RootMsg::Take(false));
    let mut line = row![fit::tip(
        open,
        t!("root.open_tip", folder = offer.folder.as_str()),
        tokens
    )]
    .spacing(8);
    if app.keeps_root(offer) {
        line = line.push(link(t!("root.always"), RootMsg::Take(true)));
    }
    line.push(link(t!("root.no"), RootMsg::Dismiss)).into()
}

impl App {
    /// The open offer, while its panel still shows what it showed then.
    pub(super) fn root_offer(&self) -> Option<&RootOffer> {
        let offer = self.tabs.root_offer.as_ref()?;
        (self.engine.panel(offer.panel).path == offer.at).then_some(offer)
    }

    /// Whether the offer's connection is a stored one, whose option a person can switch on.
    fn keeps_root(&self, offer: &RootOffer) -> bool {
        offer
            .at
            .backend
            .connection_id()
            .is_some_and(|id| !self.engine.is_quick(rc_engine::ConnectionId(id)))
    }

    pub(super) fn on_root(&mut self, message: RootMsg) -> Vec<Effect> {
        match message {
            RootMsg::Refused(panel, folder, code) => {
                self.offer_root(panel, folder);
                self.apply(Message::Done(panel, Err(code)))
            }
            RootMsg::Take(remember) => {
                let offer = self.root_offer().cloned();
                self.tabs.root_offer = None;
                let Some(offer) = offer else {
                    return Vec::new();
                };
                let command = Command::PanelRootFiles {
                    panel: Some(offer.panel),
                    root: Some(true),
                    folder: Some(offer.folder),
                    remember,
                };
                vec![Effect::Dispatch(offer.panel, vec![command])]
            }
            RootMsg::Dismiss => {
                self.tabs.root_offer = None;
                Vec::new()
            }
        }
    }

    /// Offers `folder` of the server `panel` shows as root; nothing where the panel shows another
    /// place or root's files already.
    pub(in crate::app) fn offer_root(&mut self, panel: PanelId, folder: String) {
        let at = self.engine.panel(panel).path;
        let login = matches!(at.backend, rc_engine::BackendId::Sftp { root: false, .. });
        self.tabs.root_offer = login.then_some(RootOffer { panel, folder, at });
    }

    /// The menu of `tab`, each entry with its key.
    pub(super) fn open_tab_menu(&mut self, panel: PanelId, tab: TabId) -> Vec<Effect> {
        let locked = self.tabs.strips[panel.index()]
            .iter()
            .any(|view| view.id == tab && view.locked);
        let root = self.tab_root(panel, tab);
        let keymap = &self.keymap;
        let key_of = |id: &str| crate::app::context_menu::keys::of_command(keymap, id);
        let reopens = self.engine.can_reopen_tab(panel);
        self.tabs.popup = Some(Popup::tab_menu(panel, tab, locked, root, reopens, key_of));
        Vec::new()
    }

    /// Whether the menu of `tab` offers the files as root (`Some(false)`: it shows the login's)
    /// or as the login user again; `None` for a tab on no SSH server.
    pub(super) fn tab_root(&self, panel: PanelId, tab: TabId) -> Option<bool> {
        self.tabs.strips[panel.index()]
            .iter()
            .find(|view| view.id == tab)
            .and_then(|view| match view.path.backend {
                rc_engine::BackendId::Sftp { root, .. } => Some(root),
                _ => None,
            })
    }

    /// `tab` is shown, then turned to root's files or back.
    pub(super) fn turn_tab(&mut self, panel: PanelId, tab: TabId, root: bool) -> Vec<Effect> {
        let mut effects = self.on_tabs(TabsMessage::Select(panel, tab));
        let turn = Command::PanelRootFiles {
            panel: Some(panel),
            root: Some(root),
            folder: None,
            remember: false,
        };
        // After the switch in the same job, so it never turns the tab shown before.
        match effects.iter_mut().find_map(|effect| match effect {
            Effect::Dispatch(_, commands) => Some(commands),
            _ => None,
        }) {
            Some(commands) => commands.push(turn),
            None => effects.push(Effect::Dispatch(panel, vec![turn])),
        }
        effects
    }
}

/// The folder a refused command wanted to show on a server, for the offer.
pub(in crate::app) fn refused_folder(
    command: &Command,
    error: &rc_engine::EngineError,
) -> Option<String> {
    let shows = matches!(
        command,
        Command::Navigate { .. } | Command::OpenEntry { .. } | Command::ChangeDrive { .. }
    );
    match error {
        rc_engine::EngineError::Vfs(rc_vfs::VfsError::PermissionDenied { path }) if shows => path
            .to_str()
            .filter(|path| path.starts_with('/'))
            .map(str::to_owned),
        _ => None,
    }
}

#[cfg(test)]
#[path = "root_tests.rs"]
mod tests;
