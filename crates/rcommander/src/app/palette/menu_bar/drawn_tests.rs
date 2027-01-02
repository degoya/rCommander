use rc_engine::Keymap;

use super::super::{MENUS, build, reach};
use super::*;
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
    use iced::keyboard::{
        Key, Modifiers,
        key::Named::{self, ArrowDown, ArrowRight, Enter, Escape, F10},
    };

    use super::*;
    use crate::app::{
        Message,
        harness::{Harness, Window},
        palette::{PaletteMsg, menu_bar::MenuBarMsg},
    };

    fn bar(message: MenuBarMsg) -> Message {
        Message::Palette(PaletteMsg::MenuBar(message))
    }

    /// The bar shown, in a window.
    async fn shown() -> (tempfile::TempDir, Harness, Window) {
        let (root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        (root, harness, Window::new().await)
    }

    async fn alt(window: &mut Window, harness: &mut Harness, letter: &str) {
        let key = Key::Character(letter.into());
        window.press(harness, key, Modifiers::ALT).await;
    }

    async fn letter(window: &mut Window, harness: &mut Harness, letter: &str) {
        let key = Key::Character(letter.into());
        window.press(harness, key, Modifiers::empty()).await;
    }

    async fn named(window: &mut Window, harness: &mut Harness, keys: &[Named]) {
        for key in keys {
            window
                .press(harness, Key::Named(*key), Modifiers::empty())
                .await;
        }
    }

    fn open(harness: &Harness) -> bool {
        harness.app.dialog_windows.menu_bar.open.is_open()
    }

    /// Alt+O opens Configuration and S its settings, the menu closed; while they are open Alt
    /// with a letter opens nothing.
    #[tokio::test]
    async fn the_keyboard_opens_a_menu_and_takes_an_entry() {
        let (_root, mut harness, mut window) = shown().await;
        assert!(!harness.app.dialog_windows.menu_bar.menus.is_empty());
        alt(&mut window, &mut harness, "o").await;
        assert!(open(&harness));
        letter(&mut window, &mut harness, "s").await;
        assert!(harness.app.settings.is_some(), "Configuration > Settings");
        assert!(!open(&harness));

        alt(&mut window, &mut harness, "f").await;
        assert!(!open(&harness));
    }

    /// In a terminal Alt with a title's letter is the shell's: Alt+V opens no menu (it is
    /// Claude Code's image paste).
    #[tokio::test]
    async fn alt_with_a_letter_in_a_terminal_opens_no_menu() {
        let (_root, mut harness, mut window) = shown().await;
        harness.press("Ctrl+[Semicolon]").await;
        assert_eq!(
            harness.app.pane(harness.app.active).state.view,
            rc_engine::PanelView::Terminal
        );
        alt(&mut window, &mut harness, "v").await;
        assert!(!open(&harness));
    }

    /// F10 and Escape close the menu: they quit nothing and go no further.
    #[tokio::test]
    async fn f10_and_escape_close_the_menu_alone() {
        let (_root, mut harness, mut window) = shown().await;
        for key in [F10, Escape] {
            alt(&mut window, &mut harness, "f").await;
            assert!(open(&harness));
            named(&mut window, &mut harness, &[key]).await;
            assert!(!open(&harness), "{key:?}");
            assert!(harness.app.quit.asking.is_none());
            assert!(!harness.app.menu_shut, "the key came and went no further");
        }
    }

    /// Escape closes a submenu before the menu round it; an entry of the submenu runs and closes
    /// both.
    #[tokio::test]
    async fn the_keys_open_a_submenu_and_run_an_entry_of_it() {
        let (_root, mut harness, mut window) = shown().await;
        let menus = &harness.app.dialog_windows.menu_bar.menus;
        let view = &menus[index(menus, "&View")].items;
        let above = view
            .iter()
            .take_while(|item| !matches!(item, BarItem::Submenu { .. }))
            .filter(|item| matches!(item, BarItem::Entry { .. }))
            .count();
        let BarItem::Submenu { items: inside, .. } = view
            .iter()
            .find(|item| matches!(item, BarItem::Submenu { .. }))
            .expect("a submenu")
        else {
            unreachable!("a submenu was looked for")
        };
        assert!(matches!(inside[0], BarItem::Entry { .. }), "{inside:?}");

        alt(&mut window, &mut harness, "v").await;
        named(&mut window, &mut harness, &vec![ArrowDown; above]).await;
        named(&mut window, &mut harness, &[ArrowRight, Escape]).await;
        assert!(open(&harness), "only the submenu closed");
        named(&mut window, &mut harness, &[Enter]).await;
        assert!(open(&harness), "it opened again");
        named(&mut window, &mut harness, &[Enter]).await;
        assert!(!open(&harness), "its first entry ran");
    }

    /// The style is kept in the books; where it turns the drawn bar off (Windows, `native`) an
    /// open menu closes and Alt with a letter opens nothing of it.
    #[tokio::test]
    async fn the_style_decides_whether_the_bar_is_drawn() {
        let (_root, mut harness, mut window) = shown().await;
        alt(&mut window, &mut harness, "f").await;
        harness.send(bar(MenuBarMsg::Style(Style::Native))).await;
        assert_eq!(harness.app.dialog_windows.menu_bar.style, Style::Native);
        let drawn = active(Style::Native);
        assert_eq!(harness.app.drawn_bar_shown(), drawn);
        assert_eq!(open(&harness), drawn);
        harness
            .send(bar(MenuBarMsg::State(Default::default())))
            .await;
        alt(&mut window, &mut harness, "f").await;
        assert_eq!(open(&harness), drawn);
        harness.send(bar(MenuBarMsg::Style(Style::Drawn))).await;
        assert!(harness.app.drawn_bar_shown());
    }

    /// "Reopen closed tab" is grey while there is none (RC-130-74). A tab closed, it runs and
    /// brings the tab back.
    #[tokio::test]
    async fn reopening_a_tab_is_grey_without_a_closed_one() {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.send(bar(MenuBarMsg::Shown(true))).await;
        // As after every update of the program.
        let runs = |harness: &mut Harness| {
            harness.app.refresh_drawn_menus();
            let menus = &harness.app.dialog_windows.menu_bar.menus;
            let label = crate::i18n::code_text("menubar", REOPEN_TAB);
            let found = menus[index(menus, "&Commands")]
                .items
                .iter()
                .find(|item| match item {
                    BarItem::Entry { text, .. } | BarItem::Submenu { text, .. } => {
                        text.starts_with(&label)
                    }
                    BarItem::Separator => false,
                });
            matches!(
                found.expect("the entry is always there"),
                BarItem::Entry { .. }
            )
        };
        assert!(!runs(&mut harness));
        harness.press("Ctrl+T").await;
        harness.press("Ctrl+W").await;
        assert!(runs(&mut harness));
        harness
            .send(bar(MenuBarMsg::Chosen(REOPEN_TAB.to_owned())))
            .await;
        assert_eq!(harness.app.engine().tabs(rc_engine::PanelId::Left).len(), 2);
        assert!(!runs(&mut harness), "grey again");
    }

    /// The setting off hides the bar: Alt with a letter opens nothing.
    #[tokio::test]
    async fn the_setting_off_hides_the_bar() {
        let (_root, mut harness, mut window) = shown().await;
        harness.send(bar(MenuBarMsg::Shown(false))).await;
        alt(&mut window, &mut harness, "f").await;
        assert!(!open(&harness));
    }
}

/// View has its submenus and stays short: at most 14 lines, where it had 26 entries.
#[test]
fn view_is_short() {
    let menus = menus();
    let view = &menus[index(&menus, "&View")];
    let lines = view.items.iter();
    let shown = lines.filter(|item| **item != BarItem::Separator).count();
    assert!(shown <= 14, "{shown}");
}
