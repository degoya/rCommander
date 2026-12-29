use rc_engine::Keymap;

use super::super::{MENUS, build, reach};
use super::*;
use crate::app::harness::chord;
use crate::app::palette::entries;

fn menus() -> Vec<BarMenu> {
    build(
        MENUS,
        &Keymap::standard(),
        &entries(&Keymap::standard(), &reach::standard(), false),
    )
}

fn index(menus: &[BarMenu], title: &str) -> usize {
    menus
        .iter()
        .position(|menu| menu.title == title)
        .expect("the menu")
}

/// Alt with a title's access key names its menu - `o` of C&onfiguration too -, with Ctrl or
/// Shift or without Alt nothing.
#[test]
fn alt_with_a_titles_letter_names_its_menu() {
    let menus = menus();
    assert_eq!(
        menu_of(&menus, &chord("Alt+f")),
        Some(index(&menus, "&File"))
    );
    assert_eq!(
        menu_of(&menus, &chord("Alt+o")),
        Some(index(&menus, "C&onfiguration"))
    );
    for keys in ["f", "Ctrl+Alt+f", "Alt+Shift+f", "Alt+F5", "Alt+q"] {
        assert_eq!(menu_of(&menus, &chord(keys)), None, "{keys}");
    }
}

/// The arrows walk the entries over the separators and round, and the menus round; Home and
/// End go to the first and the last entry.
#[test]
fn the_arrows_walk_entries_and_menus_round() {
    let menus = menus();
    let file = index(&menus, "&File");
    let items = &menus[file].items;
    let mut open = OpenMenu::new(file, first(&menus, file));
    assert_eq!(open.cursor, Some(0));
    assert_eq!(key(&menus, &mut open, &chord("ArrowUp")), Step::Stay);
    assert_eq!(
        open.cursor,
        Some(items.len() - 1),
        "up from the first wraps"
    );
    assert_eq!(key(&menus, &mut open, &chord("Home")), Step::Stay);
    assert_eq!(open.cursor, Some(0));
    let separator = items
        .iter()
        .position(|item| *item == BarItem::Separator)
        .expect("File has a separator");
    open.cursor = Some(separator - 1);
    key(&menus, &mut open, &chord("ArrowDown"));
    assert_eq!(open.cursor, Some(separator + 1), "the separator is skipped");

    let last = menus.len() - 1;
    open = OpenMenu::new(last, None);
    key(&menus, &mut open, &chord("ArrowRight"));
    assert_eq!(open, OpenMenu::new(0, Some(0)));
    key(&menus, &mut open, &chord("ArrowLeft"));
    assert_eq!(open.menu, last);
}

/// Enter takes the entry under the cursor, an entry's letter takes it at once, Escape closes;
/// Alt with another title's letter opens that menu.
#[test]
fn enter_or_a_letter_takes_an_entry_and_escape_closes() {
    let menus = menus();
    let help = index(&menus, "&Help");
    let mut open = OpenMenu::new(help, first(&menus, help));
    assert_eq!(
        key(&menus, &mut open, &chord("Enter")),
        Step::Choose("palette")
    );
    assert_eq!(key(&menus, &mut open, &chord("c")), Step::Choose("palette"));
    assert_eq!(key(&menus, &mut open, &chord("Escape")), Step::Close);
    assert_eq!(key(&menus, &mut open, &chord("Alt+f")), Step::Stay);
    assert_eq!(open.menu, index(&menus, "&File"));
}

/// The setting's values; anything else is the default, the drawn bar.
#[test]
fn the_style_reads_its_values() {
    assert_eq!(Style::from_value(Some("native")), Style::Native);
    assert_eq!(Style::from_value(Some("drawn")), Style::Drawn);
    assert_eq!(Style::from_value(Some("Native")), Style::Drawn, "unknown");
    assert_eq!(Style::from_value(None), Style::Drawn);
    assert_eq!(Style::default(), Style::Drawn);
}

/// Linux always draws the bar, Windows as the setting says, macOS never (RC-100-66).
#[test]
fn the_bar_is_drawn_per_system_and_style() {
    // (system, style, drawn)
    let table = [
        (System::Windows, Style::Drawn, true),
        (System::Windows, Style::Native, false),
        (System::Other, Style::Drawn, true),
        (System::Other, Style::Native, true),
        (System::MacOs, Style::Drawn, false),
        (System::MacOs, Style::Native, false),
    ];
    for (system, style, drawn) in table {
        assert_eq!(active_on(system, style), drawn, "{system:?} {style:?}");
    }
    assert_eq!(active(Style::Drawn), !cfg!(target_os = "macos"));
    assert_eq!(
        active(Style::Native),
        !cfg!(any(windows, target_os = "macos"))
    );
}

#[cfg(not(target_os = "macos"))]
mod drawn {
    use super::*;
    use crate::app::{Message, harness::Harness, palette::PaletteMsg};

    fn bar(message: MenuBarMsg) -> Message {
        Message::Palette(PaletteMsg::MenuBar(message))
    }

    /// Shown, Alt+O opens Configuration and S its settings, the menu closed; while they are open
    /// Alt with a letter and a click on a title open nothing.
    #[tokio::test]
    async fn the_keyboard_opens_a_menu_and_takes_an_entry() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        assert!(!harness.app.dialog_windows.menu_bar.menus.is_empty());
        harness.press("Alt+o").await;
        assert!(harness.app.dialog_windows.menu_bar.open.is_some());
        harness.press("s").await;
        assert!(harness.app.settings.is_some(), "Configuration > Settings");
        assert_eq!(harness.app.dialog_windows.menu_bar.open, None);

        harness.press("Alt+f").await;
        harness.send(bar(MenuBarMsg::Title(0))).await;
        assert_eq!(harness.app.dialog_windows.menu_bar.open, None);
    }

    /// In a terminal Alt with a title's letter is the shell's: Alt+V opens no menu (it is
    /// Claude Code's image paste).
    #[tokio::test]
    async fn alt_with_a_letter_in_a_terminal_opens_no_menu() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        harness.press("Ctrl+[Semicolon]").await;
        assert_eq!(
            harness.app.pane(harness.app.active).state.view,
            rc_engine::PanelView::Terminal
        );
        harness.press("Alt+v").await;
        assert_eq!(harness.app.dialog_windows.menu_bar.open, None);
    }

    /// A click on a title opens its menu and a second one closes it; the pointer on another
    /// title moves there; F10 and Escape close the menu, they quit nothing.
    #[tokio::test]
    async fn the_pointer_opens_and_closes_a_menu() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        harness.send(bar(MenuBarMsg::Title(0))).await;
        let open = |harness: &Harness| harness.app.dialog_windows.menu_bar.open;
        assert_eq!(open(&harness), Some(OpenMenu::new(0, None)));
        harness.send(bar(MenuBarMsg::HoverTitle(1))).await;
        assert_eq!(open(&harness).map(|open| open.menu), Some(1));
        harness.send(bar(MenuBarMsg::Title(1))).await;
        assert_eq!(open(&harness), None);

        harness.send(bar(MenuBarMsg::HoverTitle(1))).await;
        assert_eq!(open(&harness), None, "hovering opens nothing while closed");
        harness.send(bar(MenuBarMsg::Title(2))).await;
        harness.press("F10").await;
        assert_eq!(open(&harness), None);
        assert!(harness.app.quit.asking.is_none());
        harness.send(bar(MenuBarMsg::Title(2))).await;
        harness.press("Escape").await;
        assert_eq!(open(&harness), None);
    }

    /// A click on a submenu's title opens it, a second one closes it, the menu stays; an entry of
    /// it runs and closes the menu.
    #[tokio::test]
    async fn a_click_opens_and_closes_a_submenu() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        let menus = &harness.app.dialog_windows.menu_bar.menus;
        let view = index(menus, "&View");
        let title = lines(&menus[view].items, None)
            .iter()
            .find(|line| matches!(line.item, BarItem::Submenu { .. }))
            .map(|line| line.number)
            .expect("a submenu");
        harness.send(bar(MenuBarMsg::Title(view))).await;
        let opened = |harness: &Harness| {
            let open = harness.app.dialog_windows.menu_bar.open;
            open.expect("the menu stays open").opened
        };
        harness.send(bar(MenuBarMsg::Submenu(title))).await;
        assert_eq!(opened(&harness), Some(title));
        harness.send(bar(MenuBarMsg::Submenu(title))).await;
        assert_eq!(opened(&harness), None);
        harness.send(bar(MenuBarMsg::Submenu(title))).await;
        harness
            .send(bar(MenuBarMsg::Chosen("sort_size".to_owned())))
            .await;
        assert_eq!(harness.app.dialog_windows.menu_bar.open, None);
    }

    /// The style is kept in the books; where it turns the drawn bar off (Windows, `native`) an
    /// open menu closes and Alt with a letter opens nothing of it.
    #[tokio::test]
    async fn the_style_decides_whether_the_bar_is_drawn() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        harness.send(bar(MenuBarMsg::Title(0))).await;
        harness.send(bar(MenuBarMsg::Style(Style::Native))).await;
        assert_eq!(harness.app.dialog_windows.menu_bar.style, Style::Native);
        let drawn = active(Style::Native);
        assert_eq!(harness.app.drawn_bar_shown(), drawn);
        assert_eq!(harness.app.dialog_windows.menu_bar.open.is_some(), drawn);
        harness.send(bar(MenuBarMsg::Close)).await;
        harness.press("Alt+f").await;
        assert_eq!(harness.app.dialog_windows.menu_bar.open.is_some(), drawn);
        harness.send(bar(MenuBarMsg::Style(Style::Drawn))).await;
        assert!(harness.app.drawn_bar_shown());
    }

    /// "Reopen closed tab" is grey while there is none (RC-130-74): no key reaches it. A tab
    /// closed, it runs and brings the tab back.
    #[tokio::test]
    async fn reopening_a_tab_is_grey_without_a_closed_one() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        let open = |harness: &Harness| harness.app.dialog_windows.menu_bar.open;
        let shown = |harness: &Harness| {
            let menus = &harness.app.dialog_windows.menu_bar.menus;
            let menu = index(menus, "&Commands");
            let label = crate::i18n::code_text("menubar", REOPEN_TAB);
            let place = menus[menu].items.iter().position(|item| match item {
                BarItem::Entry { text, .. } | BarItem::Submenu { text, .. } => {
                    text.starts_with(&label)
                }
                BarItem::Separator => false,
            });
            let place = place.expect("the entry is always there");
            let runs = matches!(menus[menu].items[place], BarItem::Entry { .. });
            (menu, place, runs)
        };
        let (menu, place, runs) = shown(&harness);
        assert!(!runs);
        harness.send(bar(MenuBarMsg::Title(menu))).await;
        for _ in 0..place + 2 {
            harness.press("ArrowDown").await;
            assert_ne!(open(&harness).and_then(|open| open.cursor), Some(place));
        }
        harness.press("Escape").await;

        harness.press("Ctrl+T").await;
        harness.press("Ctrl+W").await;
        harness.send(bar(MenuBarMsg::Title(menu))).await;
        assert_eq!(shown(&harness), (menu, place, true));
        harness
            .send(bar(MenuBarMsg::Chosen(REOPEN_TAB.to_owned())))
            .await;
        assert_eq!(harness.app.engine().tabs(rc_engine::PanelId::Left).len(), 2);
        harness.send(bar(MenuBarMsg::Title(menu))).await;
        assert!(!shown(&harness).2, "grey again");
    }

    /// The setting off hides the bar: Alt with a letter opens nothing.
    #[tokio::test]
    async fn the_setting_off_hides_the_bar() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(false))).await;
        harness.press("Alt+f").await;
        assert_eq!(harness.app.dialog_windows.menu_bar.open, None);
    }
}

/// A menu with a submenu between two entries (RC-130-102): lines 0, 1 with 2 and 3 in it, 4.
fn with_submenu() -> Vec<BarMenu> {
    let entry = |id: &'static str, text: &str| BarItem::Entry {
        id,
        text: text.to_owned(),
    };
    let menu = |title: &str, items| BarMenu {
        title: title.to_owned(),
        items,
    };
    vec![
        menu(
            "&Start",
            vec![
                entry("change", "&Change"),
                BarItem::Submenu {
                    text: "&Tools".into(),
                    items: vec![entry("putty", "&Putty"), entry("calc", "&Calculator")],
                },
                entry("quit", "&Quit"),
            ],
        ),
        menu("&Help", vec![entry("about", "&About")]),
    ]
}

/// Right or Enter opens the submenu under the cursor, the cursor on its first entry; the arrows
/// walk through it as it stands; Left and Escape close it alone, the cursor back on its title.
#[test]
fn the_keys_open_a_submenu_walk_it_and_close_it() {
    let menus = with_submenu();
    for (opens, closes) in [("ArrowRight", "ArrowLeft"), ("Enter", "Escape")] {
        let mut open = OpenMenu::new(0, Some(0));
        let mut press = |keys: &str| {
            let step = key(&menus, &mut open, &chord(keys));
            assert_eq!(step, Step::Stay, "{keys}");
            (open.cursor, open.opened)
        };
        assert_eq!(press("ArrowDown"), (Some(1), None));
        assert_eq!(press(opens), (Some(2), Some(1)));
        assert_eq!(press("ArrowDown"), (Some(3), Some(1)));
        assert_eq!(press("ArrowDown"), (Some(4), Some(1)), "past its end");
        assert_eq!(press("ArrowUp"), (Some(3), Some(1)));
        assert_eq!(press(closes), (Some(1), None));
        assert_eq!(press("ArrowDown"), (Some(4), None), "closed: past it");
    }
    let mut open = OpenMenu::new(0, Some(0));
    assert_eq!(key(&menus, &mut open, &chord("Escape")), Step::Close);
}

/// Left and Right go to the next menu where no submenu is under the cursor.
#[test]
fn beside_a_submenu_the_arrows_change_the_menu() {
    let menus = with_submenu();
    let mut open = OpenMenu::new(0, Some(0));
    key(&menus, &mut open, &chord("ArrowRight"));
    assert_eq!(open, OpenMenu::new(1, Some(0)));
    key(&menus, &mut open, &chord("ArrowLeft"));
    assert_eq!(open, OpenMenu::new(0, Some(0)));
}

/// A letter opens the submenu it names; open, its own letters come before the menu's.
#[test]
fn a_letter_opens_a_submenu_and_its_entries_come_first() {
    let menus = with_submenu();
    let mut open = OpenMenu::new(0, None);
    assert_eq!(key(&menus, &mut open, &chord("p")), Step::Stay, "closed");
    assert_eq!(key(&menus, &mut open, &chord("c")), Step::Choose("change"));
    assert_eq!(key(&menus, &mut open, &chord("t")), Step::Stay);
    assert_eq!(open.opened, Some(1));
    assert_eq!(key(&menus, &mut open, &chord("c")), Step::Choose("calc"));
    assert_eq!(key(&menus, &mut open, &chord("q")), Step::Choose("quit"));
}

/// View has its submenus and stays short: at most 14 lines, where it had 26 entries.
#[test]
fn view_is_short() {
    let menus = menus();
    let view = &menus[index(&menus, "&View")];
    let lines = lines(&view.items, None);
    let shown = lines.iter().filter(|line| line.stops()).count();
    assert!(shown <= 14, "{shown}");
}
