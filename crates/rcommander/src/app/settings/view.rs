//! Drawing the dialog in its window: the page list, the page - under its tabs where it has them
//! (`tabs.rs`) - the buttons and the last note. A schema page draws its rows by their type, so a
//! new setting needs no code here.

mod setting_row;

use iced::{
    Alignment, Background, Border, Color, Element, Length,
    widget::{Column, Space, button, column, container, row, scrollable},
};
use rc_engine::settings::{SCAN_ENABLED_KEY, SettingPage};
use rcubes::input;

use self::setting_row::setting_row;
use super::{
    Page, SettingsDialog, SettingsMessage, columns_page,
    draft::{Draft, Limit},
    find, host_keys_view, mcp_log_view, mcp_page, plugins_view, scan_page, shortcuts_view,
    tabs::{self, Tab, Tabs},
    themes_page, wrap,
};
use crate::{
    app::{
        Message,
        connections::{ConnMsg, TcImportMsg},
        database_dialog::{DatabaseMsg, DialogMode},
        vault_password,
    },
    i18n::t,
    theme::{self, Tokens, fit, focus, icon::Icon, layout},
};

pub(super) use crate::theme::fit::{hint, label};

/// A small square of `colour`, framed so white and black show on either look.
pub(super) fn swatch<'a>(
    colour: Color,
    size: f32,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    container(Space::new().width(size).height(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(colour)),
            border: Border::default()
                .rounded(3.0)
                .width(1.0)
                .color(tokens.stroke),
            ..container::Style::default()
        })
        .into()
}

impl SettingsDialog {
    /// The dialog's content - page list, page, buttons - without its title: the window's title
    /// bar carries it (`app/dialog_windows.rs`). `shown` is the tab each page shows.
    pub(in crate::app) fn view(
        &self,
        shown: Tabs,
        tokens: &'static Tokens,
    ) -> Element<'_, Message> {
        let pages = Page::ALL.into_iter().map(|page| {
            let chosen = page == self.page;
            button(label(page_title(page)))
                .width(Length::Fill)
                .padding([6, 10])
                .style(move |_, status| theme::page_entry(tokens, chosen, status))
                .on_press(wrap(SettingsMessage::Page(page)))
                .into()
        });
        // The page list is one stop of the ring; the arrows choose the page (RC-080-16).
        let pages = focus::pick(
            Column::with_children(pages).spacing(2).width(170),
            "settings.pages",
            &Page::ALL,
            Some(&self.page),
            |page| wrap(SettingsMessage::Page(page)),
        );
        let pages = column![find::field(&self.find), pages]
            .spacing(10)
            .width(170);
        let tab = shown.chosen(self.page);
        let found = self.find.found();
        let body: Element<'_, Message> = match &self.draft {
            _ if self.find.searching() => find::hits_view(&self.find, tokens),
            _ if self.page == Page::About => super::about::view(&self.about, tokens),
            _ if self.page == Page::HostKeys => host_keys_view::view(&self.host_keys, tokens),
            Some(draft) if tab == Some(Tab::Shortcuts) => {
                shortcuts_view::view(&self.shortcuts, draft, tokens)
            }
            // The themes and their editor, then the colours by file type (RC-100-50); a row's
            // context menu over them (RC-110-09).
            Some(draft) if tab == Some(Tab::Themes) => themes_page::with_menu(
                &self.themes,
                scrollable(
                    container(themes_page::view(&self.themes, draft, tokens)).padding([0, 12]),
                )
                .id(themes_page::SCROLL_ID)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
                tokens,
            ),
            // The column sets and their editor, then the automatic switch's rows (RC-100-90).
            Some(draft) if tab == Some(Tab::Columns) => form(
                column![
                    columns_page::view(&self.columns, tokens),
                    page_view(self.page, tab, found, draft, tokens),
                ]
                .spacing(16)
                .padding([0, 12]),
            ),
            // The switch over them all, then the plugins.
            Some(draft) if tab == Some(Tab::Installed) => scrollable(
                column![
                    page_view(self.page, tab, found, draft, tokens),
                    plugins_view::view(&self.plugins, tokens),
                ]
                .spacing(16)
                .padding([0, 12]),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            // The thumbnails' rows, then their disk cache and its button (RC-100-89).
            Some(draft) if tab == Some(Tab::Thumbnails) => form(
                column![
                    page_view(self.page, tab, found, draft, tokens),
                    super::thumbnails_page::cache(self.thumbnail_cache, tokens),
                ]
                .spacing(16)
                .padding([0, 12]),
            ),
            // The virus check's rows, then what the scanner does with a file and its test, once
            // the check is switched on (RC-130-64).
            Some(draft) if tab == Some(Tab::VirusCheck) => form(
                column![page_view(self.page, tab, found, draft, tokens)]
                    .extend(scan_page::block(draft.on(SCAN_ENABLED_KEY), tokens))
                    .spacing(16)
                    .padding([0, 12]),
            ),
            // The log's switch, then the agents' calls (RC-080-66).
            Some(draft) if tab == Some(Tab::McpLog) => scrollable(
                column![
                    page_view(self.page, tab, found, draft, tokens),
                    mcp_log_view::view(&self.mcp_log, tokens),
                ]
                .spacing(16)
                .padding([0, 12]),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            // The self-update's state over its switches (RC-100-05).
            Some(draft) if self.page == Page::Updates => form(
                column![
                    crate::app::update_ui::page(self.updates.as_deref(), &self.install, tokens),
                    page_view(self.page, tab, found, draft, tokens),
                ]
                .spacing(16)
                .padding([0, 12]),
            ),
            Some(draft) => form(page_view(self.page, tab, found, draft, tokens).padding([0, 12])),
            None => label(t!("settings.loading")).into(),
        };
        // The tabs stand over the page and stay while it scrolls.
        let body: Element<'_, Message> = match tab {
            Some(chosen) if !self.find.searching() => {
                column![tabs::strip(self.page, chosen, tokens), body]
                    .spacing(12)
                    .height(Length::Fill)
                    .into()
            }
            _ => body,
        };
        // The last note stands at the left of the row and wraps.
        let note = self.note.as_ref().map(|(note, error)| {
            let color = if *error {
                tokens.status.danger
            } else {
                tokens.text_secondary
            };
            Element::from(fit::prose(note.as_str()).color(color))
        });
        let ready = self.draft.is_some() && !self.busy;
        let on = |message: SettingsMessage| ready.then(|| wrap(message));
        let buttons = layout::button_row(
            Some(layout::primary_icon_button(
                Icon::Confirm,
                t!("settings.ok"),
                on(SettingsMessage::Ok),
            )),
            [
                layout::secondary_icon_button(
                    Icon::Close,
                    t!("settings.cancel"),
                    Some(wrap(SettingsMessage::Cancel)),
                ),
                layout::secondary_button(t!("settings.apply"), on(SettingsMessage::Apply)),
            ],
            note,
        );
        column![
            row![
                pages,
                container(body).width(Length::Fill).height(Length::Fill),
            ]
            .spacing(12)
            .height(Length::Fill),
            buttons,
        ]
        .spacing(12)
        .into()
    }
}

/// The text of a page's entry in the list.
pub(in crate::app) fn page_title(page: Page) -> &'static str {
    match page {
        Page::Appearance => t!("settings.page.appearance"),
        Page::FileLists => t!("settings.page.file_lists"),
        Page::Viewer => t!("settings.page.viewer"),
        Page::Folders => t!("settings.page.folders"),
        Page::Keyboard => t!("settings.page.keyboard"),
        Page::Terminal => t!("settings.page.terminal"),
        Page::Vault => t!("settings.page.vault"),
        Page::HostKeys => t!("settings.page.host_keys"),
        Page::Retention => t!("settings.page.retention"),
        Page::Mcp => t!("settings.page.mcp"),
        Page::Programs => t!("settings.page.programs"),
        Page::Transfers => t!("settings.page.transfers"),
        Page::Plugins => t!("settings.page.plugins"),
        Page::Import => t!("settings.page.import"),
        Page::Updates => t!("settings.page.updates"),
        Page::About => t!("settings.page.about"),
    }
}

/// The schema page a dialog page draws; none for retention.
pub(super) fn schema_page(page: Page) -> Option<SettingPage> {
    match page {
        Page::Appearance => Some(SettingPage::Appearance),
        Page::FileLists => Some(SettingPage::FileLists),
        Page::Viewer => Some(SettingPage::Viewer),
        Page::Folders => Some(SettingPage::Folders),
        Page::Keyboard => Some(SettingPage::Keyboard),
        Page::Terminal => Some(SettingPage::Terminal),
        Page::Vault => Some(SettingPage::Vault),
        Page::Mcp => Some(SettingPage::Mcp),
        Page::Import => Some(SettingPage::Exchange),
        Page::Retention | Page::HostKeys | Page::About => None,
        Page::Programs => Some(SettingPage::Programs),
        Page::Transfers => Some(SettingPage::Transfers),
        Page::Plugins => Some(SettingPage::Plugins),
        Page::Updates => Some(SettingPage::Updates),
    }
}

/// The dialog page every schema page is drawn on: each setting appears on exactly one. The
/// tests hold every schema page against the dialog's.
#[cfg(test)]
pub(super) fn dialog_page(page: SettingPage) -> Page {
    match page {
        SettingPage::Appearance => Page::Appearance,
        SettingPage::FileLists => Page::FileLists,
        SettingPage::Viewer => Page::Viewer,
        SettingPage::Folders => Page::Folders,
        SettingPage::Keyboard => Page::Keyboard,
        SettingPage::Terminal => Page::Terminal,
        SettingPage::Vault => Page::Vault,
        SettingPage::Mcp => Page::Mcp,
        SettingPage::Programs => Page::Programs,
        SettingPage::Transfers => Page::Transfers,
        SettingPage::Exchange => Page::Import,
        SettingPage::Plugins => Page::Plugins,
        SettingPage::Updates => Page::Updates,
    }
}

/// The rows of `page` under its tab `tab` (`None`: a page without tabs, every row), the row the
/// search went to (`found`) framed.
pub(super) fn page_view<'a>(
    page: Page,
    tab: Option<Tab>,
    found: Option<&str>,
    draft: &'a Draft,
    tokens: &'static Tokens,
) -> Column<'a, Message> {
    let mut rows = Column::new().spacing(16);
    for spec in tabs::rows(page, tab) {
        if !tabs::here(spec.key) || !tabs::shown_now(spec.key, draft.on(SCAN_ENABLED_KEY)) {
            continue;
        }
        let row = setting_row(spec, draft, tokens);
        rows = rows.push(if found == Some(spec.key) {
            find::framed(row, tokens)
        } else {
            row
        });
    }
    match tab {
        Some(Tab::McpServer) => rows = rows.push(mcp_page::token(tokens)),
        Some(Tab::McpApprovals) => rows = rows.push(mcp_page::rules(draft, tokens)),
        _ => {}
    }
    match page {
        Page::Retention => rows = rows.push(retention(draft, tokens)),
        Page::Import => rows = rows.push(import(draft, tokens)),
        Page::Vault => {
            rows = rows.push(vault_password::settings_row(
                draft.has_vault(),
                draft.system_unlock(),
                tokens,
            ))
        }
        _ => {}
    }
    rows
}

/// The imports from other programs; Total Commander's opens its page of the connection manager.
/// The export and import of rCommander's own settings and connections (RC-080-19) open the
/// database dialog in the main window, which takes the settings' place: offered only while
/// nothing here is unsaved.
fn import<'a>(draft: &Draft, tokens: &'static Tokens) -> Element<'a, Message> {
    let open = Message::Connections(ConnMsg::TcImport(TcImportMsg::Open));
    let saved = draft.changes().is_ok_and(|changes| changes.is_empty());
    let exchange = |mode| saved.then_some(Message::Database(DatabaseMsg::OpenMode(mode)));
    column![
        label(t!("settings.import.total_commander")),
        hint(t!("settings.import.total_commander_help"), tokens),
        layout::secondary_icon_button(Icon::Import, t!("tc_import.open"), Some(open)),
        label(t!("settings.import.rcommander")),
        hint(t!("settings.import.rcommander_help"), tokens),
        row![
            layout::secondary_icon_button(
                Icon::Export,
                t!("settings.import.export"),
                exchange(DialogMode::Export)
            ),
            layout::secondary_icon_button(
                Icon::Import,
                t!("settings.import.import"),
                exchange(DialogMode::Import)
            ),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

/// The limits of each table that grows with use.
fn retention<'a>(draft: &'a Draft, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut rows = Column::new()
        .spacing(10)
        .push(label(t!("settings.retention.title")))
        .push(hint(t!("settings.retention.help"), tokens));
    let (rows_label, days_label) = (t!("settings.retention.rows"), t!("settings.retention.days"));
    for (index, table) in draft.retention.iter().enumerate() {
        let status = &table.status;
        let field = |name: &'static str, value: &'a str, limit: Limit| {
            // field-label: each use - its row's label (rows, days)
            input::field(name, value)
                .look(theme::cubes::window_field())
                .on_input(move |text| wrap(SettingsMessage::Retention(index, limit, text)))
                .width(100)
        };
        rows = rows.push(
            column![
                label(status.table.as_str()),
                row![
                    label(rows_label).width(120),
                    field(rows_label, &table.rows, Limit::Rows),
                    hint(
                        t!(
                            "settings.retention.bounds",
                            min = status.floor.max_rows,
                            max = status.ceiling.max_rows
                        ),
                        tokens
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![
                    label(days_label).width(120),
                    field(days_label, &table.days, Limit::Days),
                    hint(
                        t!(
                            "settings.retention.bounds",
                            min = status.floor.max_age_days,
                            max = status.ceiling.max_age_days
                        ),
                        tokens
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(6),
        );
    }
    rows.into()
}

/// A page that is a form: it fits the settings' window, the page list beside it stays
/// (RC-120-23).
fn form<'a>(page: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    crate::theme::form_area::form_area(
        page,
        crate::app::dialog_windows::form_report(crate::app::dialog_windows::DialogWindow::Settings),
    )
}
