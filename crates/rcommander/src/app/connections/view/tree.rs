//! The left side: the filter, the toolbar (`toolbar.rs`, RC-100-63), the tree's rows with the
//! cursor (`rcubes::tree`), the name field of a new or renamed node, the delete question, and the
//! tree's buttons; the context menu over it (`menu.rs`). A row is one line of a fixed height: the
//! name is cut at its column's end, the host in the middle (the whole value in a tooltip), and a
//! list too narrow for both shows the names alone. While a drag runs, a line shows where the node
//! would go, or the folder it would go into is highlighted (`drop.rs`).

use std::rc::Rc;

use iced::{
    Alignment, Element, Length,
    widget::{Space, column, container, responsive, row},
};
use rcubes::{
    list::{Keys, Rename},
    tree::{Draft, Level, Tree},
};

use super::{
    FILTER_FIELD, TREE_SCROLL_ID, TREE_SIDE_ID, TREE_STOP_ID, cut, field, hint, label, menu,
    path_cell, toolbar, wrap,
};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg, ConnectionManager, Focus, NameFor, Pending, RdmImportMsg, TreeItem, drop,
            import::ImportMsg, tree::Row,
        },
    },
    i18n::{counted::Counted, t},
    theme::{
        self, Tokens,
        cubes::lists::{self, TREE_GAP},
        focus,
        icon::Icon,
        layout, settle,
    },
};

/// A proxy: the way out through it (RC-130-76).
const PROXY_SIGN: &str = "\u{2192}";
/// A plugin's connection: the puzzle piece the drive bar has for it (`drive_bar/view.rs`).
const PLUGIN_SIGN: &str = "\u{1f9e9}";
/// Below this width the list shows the names without the hosts.
const HOST_MIN_WIDTH: f32 = 360.0;

pub(super) fn side<'a>(
    manager: &'a ConnectionManager,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let filter = layout::captioned_beside(
        t!("field.filter"),
        field(
            t!("field.filter"),
            t!("connections.filter"),
            &manager.tree.filter,
        )
        .id(FILTER_FIELD)
        .on_input(|text| wrap(ConnMsg::Filter(text))),
    );
    let active = manager.focus == Focus::Tree;
    // The list's width decides whether the hosts fit beside the names.
    let list = responsive(move |size| {
        let rows = rows_view(manager, size.width >= HOST_MIN_WIDTH, tokens);
        container(rows)
            .padding(1)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| theme::panel(tokens, active))
            .into()
    });
    // The tree is one stop of the ring; the manager moves its cursor (`keys.rs`).
    let list = focus::Stop::choice(list, TREE_STOP_ID, None, None).id(TREE_STOP_ID);
    let mut side = column![filter, toolbar::bar(manager, tokens), Element::from(list)].spacing(8);
    if let Some(Pending::Delete {
        item,
        folders,
        connections,
    }) = &manager.pending
    {
        side = side.push(delete_question(
            manager,
            *item,
            *folders,
            *connections,
            tokens,
        ));
    }
    let buttons = iced::widget::Row::with_children(
        buttons(
            manager.tree.offer_credentials,
            manager.addressed_sources().next().is_some(),
        )
        .into_iter()
        .map(|(icon, title, message)| small(icon, title, message)),
    )
    .spacing(6)
    .wrap()
    .vertical_spacing(6);
    let side = side
        .push(buttons)
        .push(hint(t!("connections.keys"), tokens));
    let side = container(side)
        .id(TREE_SIDE_ID)
        .width(Length::Fill)
        .height(Length::Fill);
    menu::over(manager, side.into(), tokens)
}

/// The buttons under the tree: their texts and messages; a new shared credential only while
/// they are offered, the secret sources only while one needs an address (RC-130-11). The Total Commander import is not one; it takes more than connections, and
/// the settings open it (RC-050-10).
fn buttons(credentials: bool, sources: bool) -> Vec<(Option<Icon>, &'static str, ConnMsg)> {
    let mut buttons = vec![
        (
            Some(Icon::Add),
            t!("connections.new_connection"),
            ConnMsg::NewConnection,
        ),
        (
            Some(Icon::NewFolder),
            t!("connections.new_folder"),
            ConnMsg::NewFolder,
        ),
        (
            Some(Icon::Copy),
            t!("connections.duplicate"),
            ConnMsg::Duplicate,
        ),
    ];
    if credentials {
        buttons.push((
            Some(Icon::Add),
            t!("connections.new_credential"),
            ConnMsg::NewCredential,
        ));
    }
    buttons.extend([
        (
            Some(Icon::Add),
            t!("connections.new_proxy"),
            ConnMsg::NewProxy,
        ),
        (
            Some(Icon::Import),
            t!("connections.import"),
            ConnMsg::Import(ImportMsg::Open),
        ),
        (
            Some(Icon::Import),
            t!("rdm_import.open"),
            ConnMsg::RdmImport(RdmImportMsg::Open),
        ),
        (
            None,
            t!("inventory.open"),
            ConnMsg::Inventory(crate::app::connections::inventory::InventoryMsg::Open),
        ),
        (None, t!("connections.login_scripts"), ConnMsg::LoginScripts),
    ]);
    if sources {
        buttons.push((
            None,
            t!("source_access.open"),
            ConnMsg::SourceAccess(crate::app::connections::source_access::SourceAccessMsg::Open),
        ));
    }
    buttons
}

/// The tree's rows, the hosts beside the names when `hosts`, and the field for the name of a new
/// folder or of the node that gets another one.
fn rows_view<'a>(
    manager: &'a ConnectionManager,
    hosts: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let rows: Rc<[Row<'a>]> = manager.tree.rows().into();
    let cursor = manager.tree.cursor_index(&rows);
    let active = manager.focus == Focus::Tree;
    let (keys, levels, names, signs, styles) = (
        Rc::clone(&rows),
        Rc::clone(&rows),
        Rc::clone(&rows),
        Rc::clone(&rows),
        Rc::clone(&rows),
    );
    let (draft, rename) = naming(manager, &rows);
    let empty = if manager.tree.filter.trim().is_empty() {
        t!("connections.empty")
    } else {
        t!("connections.no_match")
    };
    Tree::new(
        t!("connections.title"),
        Keys::new(rows.len(), move |at| keys[at].item),
        manager.tree.drawn(),
        move |at| Level {
            depth: levels[at].depth,
            open: matches!(levels[at].item, TreeItem::Folder(_)).then_some(levels[at].open),
        },
        move |at| names[at].name.to_owned(),
        move |at| content(manager, &rows[at], hosts, tokens),
    )
    .on_event(|event| wrap(ConnMsg::List(event)))
    .sign(move |at| sign(manager, signs[at].item, signs[at].open, tokens))
    .single()
    .stays()
    .keeps_choice()
    .sortable(|items, spot| {
        let item = items.first();
        item.is_some_and(|item| drop::plan(&manager.tree, *item, spot).is_some())
    })
    .draft(draft)
    .rename(rename)
    .empty(container(hint(empty, tokens)).height(Length::Fill))
    .id(TREE_SCROLL_ID)
    .look(lists::tree(tokens))
    .shape(lists::tree_shape())
    .row_style(move |at, status, _| {
        // The folder a drop would go into shows as the cursor does.
        let cursor = cursor == Some(at) || status.goal;
        let cut_out = manager.clipboard == Some(styles[at].item);
        lists::file(tokens, (cursor, active), cut_out, theme::alternate(at))
    })
    .into()
}

type Naming<'a> = (
    Option<Draft<'a, Message>>,
    Option<Rename<'a, TreeItem, Message>>,
);

/// The field a new or changed name is typed into: Enter takes it, Escape drops it. A new folder's
/// stands right under the folder it goes into, or at the end of the root.
fn naming<'a>(manager: &'a ConnectionManager, rows: &[Row<'a>]) -> Naming<'a> {
    let Some(Pending::Name { target, text }) = &manager.pending else {
        return (None, None);
    };
    let label = t!("connections.name");
    let say = |naming| wrap(ConnMsg::Naming(naming));
    match target {
        NameFor::Rename(item) => {
            let field = Rename::new(*item, label, text, say);
            (None, Some(field.look(lists::row_field())))
        }
        NameFor::NewFolder(parent) => {
            let place = match parent {
                None => Some((rows.len(), 0)),
                Some(parent) => rows
                    .iter()
                    .position(|row| row.item == TreeItem::Folder(*parent))
                    .map(|at| (at + 1, rows[at].depth + 1)),
            };
            let draft = place.map(|(at, depth)| {
                let field = Rename::new((), label, text, say);
                Draft::new(at, depth, field.look(lists::row_field()))
            });
            (draft, None)
        }
    }
}

/// The sign before a row: a folder's arrow, a connection's star or dot, a credential's diamond.
fn sign<'a>(
    manager: &ConnectionManager,
    item: TreeItem,
    open: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let sign = match item {
        TreeItem::Folder(_) if open => "\u{25BE}",
        TreeItem::Folder(_) => "\u{25B8}",
        TreeItem::Connection(id) if manager.favourites.contains(&id) => "\u{2605}",
        TreeItem::Connection(_) => "\u{00B7}",
        TreeItem::Credential(_) => "\u{25C6}",
        TreeItem::Plugin(_) => PLUGIN_SIGN,
        TreeItem::Proxy(_) => PROXY_SIGN,
    };
    let sign = label(sign).width(Length::Fill).color(tokens.accent_text);
    sign.into()
}

/// A row behind its sign: the star of a folder in the drive bar, the name, and the host (a
/// credential's user) when `hosts`.
fn content<'a>(
    manager: &ConnectionManager,
    tree_row: &Row<'_>,
    hosts: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let mut line = row![].spacing(TREE_GAP).align_y(Alignment::Center);
    let mut font = theme::UI_FONT;
    if let TreeItem::Folder(id) = tree_row.item {
        font = theme::UI_FONT_STRONG;
        // A folder the drive bar shows as a button carries the star too (RC-100-63).
        if manager.tree.on_bar(id) {
            line = line.push(label("\u{2605}").color(tokens.accent_text));
        }
    }
    line = line.push(cut(tree_row.name, font, None, 3, tokens));
    if hosts {
        line = line.push(path_cell(tree_row.detail, 2, true, tokens));
    }
    line.width(Length::Fill).into()
}

/// "Delete ...?" with what goes with it, Yes and No.
fn delete_question<'a>(
    manager: &'a ConnectionManager,
    item: TreeItem,
    folders: u64,
    connections: u64,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let name = manager.tree.name_of(item);
    let question = match item {
        TreeItem::Folder(_) => {
            Counted::now().delete_folder(&name, folders.saturating_sub(1), connections)
        }
        TreeItem::Connection(_) | TreeItem::Plugin(_) => {
            t!("connections.delete_connection", name = name)
        }
        TreeItem::Proxy(_) => t!("connections.delete_proxy", name = name),
        TreeItem::Credential(_) => t!(
            "connections.delete_credential",
            name = name,
            count = connections
        ),
    };
    let name = question.clone();
    let asked = container(
        column![
            label(question),
            row![
                Space::new().width(Length::Fill),
                small(None, t!("connections.yes"), ConnMsg::Confirm(true)),
                small(None, t!("connections.no"), ConnMsg::Confirm(false)),
            ]
            .spacing(6),
        ]
        .spacing(6),
    )
    .padding(8)
    .style(move |_| theme::panel(tokens, true));
    settle::question(name, asked)
}

/// A small button with its icon, a stop of the focus ring with the access key its title marks;
/// its title stays on one line, a row of them wraps instead.
fn small<'a>(icon: Option<Icon>, title: &'static str, message: ConnMsg) -> Element<'a, Message> {
    layout::small_icon_button(icon, title, Some(wrap(message)))
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
