use std::path::Path;

use iced::{
    Point, Rectangle,
    keyboard::{Key, Modifiers, key::Named},
};
use rc_db::Db;
use rc_engine::{Command, PanelId, TabView};
use rcubes::access;
use tempfile::TempDir;

use super::*;
use crate::app::harness::{self, Harness, Window, headless_engine};

/// A folder with `a` and `b`.
fn tree() -> TempDir {
    harness::tree(&[("a/", ""), ("b/", "")])
}

/// The left panel with three tabs - the folder, `a`, `b` (shown) - in a harness.
async fn three_tabs(root: &Path) -> Harness {
    let mut harness = Harness::with_db(root).await;
    for path in ["a", "../b"] {
        harness.press("Ctrl+T").await;
        harness
            .app
            .engine()
            .dispatch(Command::Navigate {
                panel: Some(PanelId::Left),
                path: path.into(),
            })
            .await
            .expect("navigate");
        harness.settle().await;
    }
    assert_eq!(titles(&harness)[1..], ["a", "b"]);
    harness
}

fn strip(harness: &Harness) -> &[TabView] {
    &harness.app.tabs.strips[0]
}

fn titles(harness: &Harness) -> Vec<&str> {
    strip(harness)
        .iter()
        .map(|tab| tab.title.as_str())
        .collect()
}

fn shown(harness: &Harness) -> &str {
    strip(harness)
        .iter()
        .find(|tab| tab.active)
        .map_or("", |tab| tab.title.as_str())
}

/// Where the left panel's tab `at` stands in the window.
async fn place(window: &mut Window, harness: &mut Harness, at: usize) -> Rectangle {
    let tabs = window.nodes(harness).await.into_iter();
    let mut tabs = tabs.filter(|node| node.info.role == access::Role::Tab);
    tabs.nth(at).expect("the tab shows").bounds
}

/// The pointer goes down on the left panel's tab `from` and to `to`; it is still down.
async fn hold(window: &mut Window, harness: &mut Harness, from: usize, to: Point) {
    let at = place(window, harness, from).await.center();
    window.button(harness, at, true).await;
    window.point(harness, to).await;
}

/// The right end of the left panel's tab `at`.
async fn behind(window: &mut Window, harness: &mut Harness, at: usize) -> Point {
    let tab = place(window, harness, at).await;
    Point::new(tab.x + tab.width - 2.0, tab.center_y())
}

/// The acceptance check of RC-010-24: the first tab dragged behind the last one goes there, the
/// shown tab stays shown, and the engine has the new order.
#[tokio::test]
async fn a_tab_dragged_to_the_end_of_its_bar_goes_there() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    let mut window = Window::new().await;
    let first = strip(&harness)[0].id;
    let name = titles(&harness)[0].to_owned();
    let end = behind(&mut window, &mut harness, 2).await;
    hold(&mut window, &mut harness, 0, end).await;
    window.button(&mut harness, end, false).await;
    assert_eq!(titles(&harness), ["a", "b", name.as_str()]);
    assert_eq!(shown(&harness), "b");
    assert_eq!(harness.app.engine().tabs(PanelId::Left)[2].id, first);
}

/// A press released without a drag is a click: it shows the tab and moves nothing; so is a press
/// whose pointer stayed within the threshold.
#[tokio::test]
async fn a_press_without_a_drag_shows_the_tab() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    let mut window = Window::new().await;
    let order = titles(&harness).join("|");
    let at = place(&mut window, &mut harness, 0).await.center();
    window.button(&mut harness, at, true).await;
    assert_eq!(shown(&harness), "b", "not before the button comes up");
    window.button(&mut harness, at, false).await;
    assert_eq!(shown(&harness), titles(&harness)[0]);

    let at = place(&mut window, &mut harness, 1).await.center();
    let near = Point::new(at.x + 3.0, at.y + 1.0);
    hold(&mut window, &mut harness, 1, near).await;
    window.button(&mut harness, near, false).await;
    assert_eq!(shown(&harness), "a");
    assert_eq!(titles(&harness).join("|"), order);
}

/// Escape cancels a drag, and so does letting go beside the bar: nothing moves, no tab is shown.
#[tokio::test]
async fn escape_or_leaving_the_bar_cancels_the_drag() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    let mut window = Window::new().await;
    let order = titles(&harness).join("|");
    let end = behind(&mut window, &mut harness, 2).await;
    hold(&mut window, &mut harness, 0, end).await;
    let escape = Key::Named(Named::Escape);
    window.press(&mut harness, escape, Modifiers::empty()).await;
    window.button(&mut harness, end, false).await;
    assert_eq!(titles(&harness).join("|"), order);
    assert_eq!(shown(&harness), "b", "no click either");

    let below = Point::new(end.x, end.y + 200.0);
    hold(&mut window, &mut harness, 0, below).await;
    window.button(&mut harness, below, false).await;
    assert_eq!(titles(&harness).join("|"), order);
    assert_eq!(shown(&harness), "b");
}

/// A locked tab moves like any other (Total Commander), here to the front.
#[tokio::test]
async fn a_locked_tab_is_dragged_too() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    let lock = Command::LockTab(rc_engine::LockTabRequest::default());
    harness.app.engine().dispatch(lock).await.expect("lock");
    harness.settle().await;
    let mut window = Window::new().await;
    let last = strip(&harness)[2].id;
    let first = place(&mut window, &mut harness, 0).await;
    let front = Point::new(first.x + 2.0, first.center_y());
    hold(&mut window, &mut harness, 2, front).await;
    window.button(&mut harness, front, false).await;
    assert_eq!(strip(&harness)[0].id, last);
    assert!(strip(&harness)[0].locked && strip(&harness)[0].active);
}

/// With `tabs.drag_reorder` off a press shows its tab at once and starts no drag.
#[tokio::test]
async fn with_dragging_off_a_press_only_shows_the_tab() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    let settings = TabsMessage::Settings {
        drag: false,
        keys: true,
    };
    harness.send(Message::Tabs(settings)).await;
    let mut window = Window::new().await;
    let order = titles(&harness).join("|");
    let end = behind(&mut window, &mut harness, 2).await;
    hold(&mut window, &mut harness, 0, end).await;
    assert_eq!(shown(&harness), titles(&harness)[0]);
    window.button(&mut harness, end, false).await;
    assert_eq!(titles(&harness).join("|"), order);
}

/// The tab's menu shows each entry's key from the keymap - Close tab Ctrl+W, Reopen closed tab Ctrl+Shift+T,
/// the others none -
/// and none with `keys.context_menu_shortcuts` off.
#[tokio::test]
async fn the_tab_menu_shows_the_keymaps_keys() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    let first = strip(&harness)[0].id;
    let menu = Message::Tabs(TabsMessage::Menu(PanelId::Left, first));
    harness.send(menu.clone()).await;
    let keys = |harness: &Harness| -> Vec<Option<String>> {
        let popup = harness.app.tabs.popup.as_ref().expect("the menu");
        popup.rows.iter().map(|row| row.key.clone()).collect()
    };
    assert_eq!(
        keys(&harness),
        [
            None,
            None,
            Some(crate::keymap::label_text("Ctrl+W")),
            Some(crate::keymap::label_text("Ctrl+Shift+T")),
            None,
            None
        ]
    );

    let settings = TabsMessage::Settings {
        drag: true,
        keys: false,
    };
    harness.send(Message::Tabs(settings)).await;
    harness.send(menu).await;
    assert_eq!(keys(&harness), [None, None, None, None, None, None]);
    crate::app::context_menu::keys::set_shown(true);
}

/// Ctrl+Shift+A lists the tabs; Ctrl+Up there moves the tab under the cursor one place left,
/// the list staying open on it.
#[tokio::test]
async fn ctrl_up_in_the_list_of_tabs_moves_the_tab() {
    let root = tree();
    let mut harness = three_tabs(root.path()).await;
    harness.press("Ctrl+Shift+A").await;
    let mut window = Window::new().await;
    window.keys(&mut harness, "Ctrl+ArrowUp").await;
    assert_eq!(
        titles(&harness)[1..],
        ["b", "a"],
        "from the shown tab, the last"
    );
    let popup = harness.app.tabs.popup.as_ref().expect("still open");
    assert_eq!(popup.rows[1].label, "b");
    window.keys(&mut harness, "Ctrl+ArrowDown").await;
    window.keys(&mut harness, "Ctrl+ArrowDown").await;
    assert_eq!(titles(&harness)[1..], ["a", "b"], "there and no further");
    window.keys(&mut harness, "ArrowUp").await;
    window.keys(&mut harness, "Enter").await;
    assert_eq!(shown(&harness), "a", "the keyboard went with the tab");
}

/// Both settings are on unless stored off, and a change of either is read again.
#[tokio::test]
async fn the_settings_read_on_unless_stored_off() {
    let db = Db::open_in_memory().await.expect("db");
    assert_eq!(load(db.clone()).await, (true, true));
    let engine = headless_engine(&std::env::temp_dir()).await;
    assert!(engine.attach_db(db.clone()));
    engine
        .dispatch(Command::SetSetting {
            key: TAB_DRAG_KEY.to_owned(),
            value: false.into(),
        })
        .await
        .expect("set");
    assert_eq!(load(db).await, (false, true));

    let harness = Harness::new(engine);
    assert_eq!(harness.app.tabs_setting_changed(TAB_DRAG_KEY).len(), 1);
    assert_eq!(
        harness
            .app
            .tabs_setting_changed(CONTEXT_MENU_KEYS_KEY)
            .len(),
        1
    );
    assert!(
        harness
            .app
            .tabs_setting_changed("appearance.theme")
            .is_empty()
    );
}
