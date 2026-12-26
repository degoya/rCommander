use std::path::PathBuf;

use rc_term::{Platform, ShellEnv, ShellProfile, detect_shells};

use super::{reserved_keys, shell_label, shells};

fn profile(id: &str, label_key: &str) -> ShellProfile {
    ShellProfile {
        id: id.to_owned(),
        label_key: label_key.to_owned(),
        program: PathBuf::from(id),
        args: Vec::new(),
        distro: None,
    }
}

#[test]
fn the_windows_shells_have_names() {
    let shells = detect_shells(Platform::Windows, &ShellEnv::default());
    let labels: Vec<String> = shells.iter().map(shell_label).collect();
    assert_eq!(labels, ["Windows PowerShell", "Command Prompt"]);
}

#[test]
fn a_shell_the_catalogue_does_not_name_shows_its_id() {
    assert_eq!(
        shell_label(&profile("pwsh", "terminal.shell.pwsh")),
        "PowerShell 7"
    );
    assert_eq!(
        shell_label(&profile("nu", "terminal.shell.other")),
        "nu",
        "an unknown login shell"
    );
    assert_eq!(
        shell_label(&profile("ssh-box", "terminal.shell.ssh")),
        "ssh-box",
        "a profile of a later back end"
    );
    let debian = ShellProfile {
        distro: Some("Debian".to_owned()),
        ..profile("wsl", "terminal.shell.wsl")
    };
    assert_eq!(
        shell_label(&debian),
        "WSL: Debian",
        "one profile per distribution"
    );
}

#[test]
fn there_is_always_a_shell_to_offer() {
    assert!(!shells().is_empty());
}

/// The chords a terminal leaves to the app are the toggle's, the key right of L by place
/// (RC-100-48) and the key left of 1 by place, the maximize's (RC-040-05), the key beside it by place,
/// the search in the output (RC-130-88), Ctrl+Shift+G, and the list of the sessions (RC-080-16),
/// Ctrl+Shift+A; nothing else. With the search off its chord is the program's.
#[test]
fn the_reserved_keys_are_the_toggle_the_maximize_and_the_session_list() {
    use iced::keyboard::Modifiers;
    use rc_engine::Keymap;
    use rc_term_widget::ReservedKey;

    let toggle = |character: &str| ReservedKey {
        character: character.to_owned(),
        modifiers: Modifiers::CTRL,
    };
    let list = ReservedKey {
        character: "a".to_owned(),
        modifiers: Modifiers::CTRL | Modifiers::SHIFT,
    };
    // The image pasted as a path (RC-040-08).
    let image = ReservedKey {
        character: "v".to_owned(),
        modifiers: Modifiers::CTRL | Modifiers::ALT,
    };
    let find = ReservedKey {
        character: "g".to_owned(),
        modifiers: Modifiers::CTRL | Modifiers::SHIFT,
    };
    let mut expected = vec![
        toggle("[Semicolon]"),
        toggle("[Backquote]"),
        toggle("[Quote]"),
        image,
        find.clone(),
        list,
    ];
    let keymap = Keymap::standard();
    assert_eq!(reserved_keys(&keymap, true), expected);
    expected.retain(|key| *key != find);
    assert_eq!(reserved_keys(&keymap, false), expected);
}
