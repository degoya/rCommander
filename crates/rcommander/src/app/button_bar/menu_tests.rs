use super::OpenMenu;

#[test]
fn a_menu_opens_unanchored_until_its_button_is_measured() {
    let mut menu = OpenMenu::new(1, 0);
    assert!(menu.under.is_none());
    menu.anchor(None);
    assert!(menu.under.is_some(), "under the bar's start without bounds");
}
