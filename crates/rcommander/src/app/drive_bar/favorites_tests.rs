use std::path::PathBuf;

use rc_engine::{Command, PanelId};

use super::{Favorites, FavoritesMessage, Folders, Place, Wanted};
use crate::app::{
    Effect, Message,
    drive_bar::{DriveMessage, menu::Scope},
    harness::Harness,
};

fn place(name: &str) -> Place {
    Place {
        name: name.to_owned(),
        path: PathBuf::from("/home/ann").join(name),
        symbol: "x",
    }
}

fn favorites(places: bool, folders: Folders) -> Favorites {
    Favorites {
        wanted: Wanted {
            places,
            ..Wanted::default()
        },
        armed: false,
        folders,
        ..Favorites::default()
    }
}

#[test]
fn the_folders_are_listed_only_once_read_and_while_the_setting_is_on() {
    let read = Folders::Read(vec![place("Documents")]);
    assert_eq!(favorites(true, read.clone()).places().len(), 1);
    assert!(favorites(false, read).places().is_empty(), "setting off");
    assert!(favorites(true, Folders::Unread).places().is_empty());
    assert!(favorites(true, Folders::Reading).places().is_empty());
}

#[tokio::test]
async fn nothing_is_looked_up_before_a_key_or_a_click() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    harness.app.drive_bar.favorites.wanted = Wanted {
        places: true,
        ..Wanted::default()
    };
    assert!(!harness.app.places_wanted(false), "the start reads no disk");
    assert!(harness.app.places_wanted(true), "the first input starts it");
    assert!(!harness.app.places_wanted(true), "once");
    assert!(!harness.app.places_wanted(false), "once");
}

#[tokio::test]
async fn with_the_setting_off_nothing_is_ever_looked_up() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    assert!(!harness.app.places_wanted(true));
    assert!(!harness.app.places_wanted(true));
    assert_eq!(harness.app.drive_bar.favorites.folders, Folders::Unread);
}

#[tokio::test]
async fn the_lookup_does_not_wait_for_the_column() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    harness.app.drive_bar.favorites.wanted = Wanted {
        places: true,
        ..Wanted::default()
    };
    assert!(!harness.app.dock_shown().favorites, "the column is hidden");
    assert!(harness.app.places_wanted(true), "the drive menu needs them");
}

#[tokio::test]
async fn a_click_on_a_folder_shows_it_in_the_panel_and_closes_the_menu() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    harness.app.drive_bar.menu = Some(crate::app::drive_bar::menu::DriveMenu::scoped(
        PanelId::Left,
        Scope::All,
        &[],
        None,
    ));
    let effects = harness.app.apply(Message::Drive(DriveMessage::Favorites(
        FavoritesMessage::Go(PanelId::Left, PathBuf::from("/home/ann/Documents")),
    )));
    assert!(harness.app.drive_bar.menu.is_none());
    let commands = effects
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Dispatch(_, commands) => Some(commands),
            _ => None,
        })
        .expect("a dispatch");
    assert!(commands.contains(&Command::Navigate {
        panel: Some(PanelId::Left),
        path: "/home/ann/Documents".into()
    }));
}

#[tokio::test]
async fn the_open_menu_gains_the_folders_when_they_are_read() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    harness.app.drive_bar.favorites.wanted = Wanted {
        places: true,
        ..Wanted::default()
    };
    harness.app.drive_bar.menu = Some(crate::app::drive_bar::menu::DriveMenu::scoped(
        PanelId::Left,
        Scope::All,
        &[],
        None,
    ));
    harness.app.apply(Message::Drive(DriveMessage::Favorites(
        FavoritesMessage::Places(vec![place("Documents")]),
    )));
    let menu = harness.app.drive_bar.menu.as_ref().expect("still open");
    assert_eq!(menu.places.len(), 1);
}

#[tokio::test]
async fn the_setting_on_off_and_on_again_lists_the_folders_read_once() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    let on = Wanted {
        places: true,
        ..Wanted::default()
    };
    let read = |harness: &mut Harness, wanted: Wanted| {
        harness
            .app
            .on_favorites(FavoritesMessage::Read(wanted))
            .is_empty()
    };
    assert!(read(&mut harness, on));
    harness
        .app
        .on_favorites(FavoritesMessage::Places(vec![place("Documents")]));
    assert_eq!(harness.app.drive_bar.favorites.places().len(), 1);
    assert!(read(&mut harness, Wanted::default()));
    assert!(harness.app.drive_bar.favorites.places().is_empty());
    assert!(read(&mut harness, on));
    assert_eq!(harness.app.drive_bar.favorites.places().len(), 1);
    assert!(!harness.app.places_wanted(true), "no second lookup");
}

#[test]
fn the_sections_switch_is_its_own() {
    let on = Favorites {
        wanted: Wanted {
            sections: true,
            ..Wanted::default()
        },
        ..Favorites::default()
    };
    assert!(on.sections());
    assert!(on.places().is_empty(), "sections do not list the folders");
    assert!(!Favorites::default().sections());
}
