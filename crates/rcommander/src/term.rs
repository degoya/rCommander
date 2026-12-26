//! What a panel's terminal takes from the app: the shells to offer, their names, and the
//! widget's look from the theme. The sessions are the engine's (`rc-term`); the widget is
//! `rc-term-widget`, the iced_term fork of ADR 0001.

use std::sync::OnceLock;

use iced::keyboard::Modifiers;
use rc_engine::{Command, Engine, KeyContext, Keymap, Outcome};
use rc_term::ShellProfile;
use rc_term_widget::{CopySettings, FontSettings, ReservedKey, Settings};

use crate::{
    i18n::t,
    theme::{self, Tokens},
};

/// The shells the picker offers, as `terminal.list` found them; filled once.
static SHELLS: OnceLock<Vec<ShellProfile>> = OnceLock::new();
/// The local shells alone, offered until [`SHELLS`] is filled.
static LOCAL: OnceLock<Vec<ShellProfile>> = OnceLock::new();

/// This machine's shells, the default first, then one WSL profile per installed distribution -
/// looked up once: the `PATH` scan stats files and WSL is asked through `wsl.exe`, which the UI
/// thread does not do on every Ctrl+Shift+O-umlaut. The start fills it from the engine's
/// `terminal.list` after the window opens ([`load_shells`], RC-110-64); until then the local
/// shells. `terminal.list` puts the same local shells first, so a row picked from the shorter
/// list names the same shell in the longer one.
pub fn shells() -> &'static [ShellProfile] {
    SHELLS.get().map_or_else(
        || LOCAL.get_or_init(rc_term::local_shells).as_slice(),
        Vec::as_slice,
    )
}

/// Keeps `shells` (`terminal.list`'s) as the picker's list; the first call wins.
pub fn set_shells(shells: Vec<ShellProfile>) {
    // A list read before is as good: the second one is dropped.
    let _ = SHELLS.set(shells);
}

/// The picker's list from the engine's `terminal.list`, asked once the window is open: WSL may
/// take seconds to answer, and the window does not wait for it (RC-110-64).
pub async fn load_shells(engine: Engine) {
    match engine.dispatch(Command::ListTerminals {}).await {
        Ok(Outcome::Terminals { shells, .. }) => set_shells(shells),
        Ok(_) => {}
        Err(error) => tracing::warn!(code = error.code(), "the terminal shells were not found"),
    }
}

/// A shell's name in the picker: the catalogue's for a shell it names, the profile's id for
/// any other (a login shell it does not know, a profile of a later back end).
pub fn shell_label(profile: &ShellProfile) -> String {
    let named = match profile.label_key.as_str() {
        "terminal.shell.pwsh" => t!("terminal.shell.pwsh"),
        "terminal.shell.powershell" => t!("terminal.shell.powershell"),
        "terminal.shell.cmd" => t!("terminal.shell.cmd"),
        "terminal.shell.bash" => t!("terminal.shell.bash"),
        "terminal.shell.zsh" => t!("terminal.shell.zsh"),
        "terminal.shell.fish" => t!("terminal.shell.fish"),
        "terminal.shell.sh" => t!("terminal.shell.sh"),
        "terminal.shell.wsl" => {
            return t!(
                "terminal.shell.wsl",
                distro = profile.distro.as_deref().unwrap_or_default()
            );
        }
        _ => return t!("terminal.shell.other", name = profile.id),
    };
    named.to_owned()
}

/// The chords the app keeps while a terminal has the keyboard: the keymap's `always` bindings
/// and window keys on character keys and on keys named by place - the toggle, `Ctrl+[Semicolon]`
/// (Ctrl+O-umlaut on a German layout) and `Ctrl+[Backquote]` (Ctrl+` on US), the terminal over the whole window,
/// `Ctrl+[Quote]` (Ctrl+A-umlaut), and the list of the sessions, Ctrl+Shift+A (`term_tests` holds
/// that there are no others). With `finds` (`terminal.search`) the `terminal` bindings too: the
/// search's Ctrl+Shift+G (RC-130-88), the program's while it is off.
pub fn reserved_keys(keymap: &Keymap, finds: bool) -> Vec<ReservedKey> {
    let bindings = keymap
        .bindings()
        .iter()
        .map(|binding| (&binding.chord, binding.when));
    let window = keymap.window().iter().map(|key| (&key.chord, key.when));
    bindings
        .chain(window)
        .filter(|(chord, when)| {
            (*when == KeyContext::Always || (finds && *when == KeyContext::Terminal))
                && (chord.key.chars().count() == 1 || chord.code().is_some())
        })
        .map(|(chord, _)| {
            let mut modifiers = Modifiers::empty();
            modifiers.set(Modifiers::CTRL, chord.ctrl);
            modifiers.set(Modifiers::SHIFT, chord.shift);
            modifiers.set(Modifiers::ALT, chord.alt);
            ReservedKey {
                character: chord.key.clone(),
                modifiers,
            }
        })
        .collect()
}

/// The widget's look: the chosen terminal font ([`font`]) and the theme's terminal colours;
/// `reserved` stays with the app, `copy` is how it copies (`terminal.copy_*`), `finds` whether
/// it can be searched (`terminal.search`).
pub fn settings(
    tokens: &Tokens,
    reserved: Vec<ReservedKey>,
    copy: CopySettings,
    finds: bool,
) -> Settings {
    Settings {
        font: font(),
        palette: theme::terminal_palette(tokens),
        reserved,
        copy,
        cmd_f_finds: cmd_f_finds(finds),
    }
}

/// Whether Cmd+F opens the search: on a Mac, where Cmd is never the program's, while the search is
/// on (`finds`).
pub fn cmd_f_finds(finds: bool) -> bool {
    cfg!(target_os = "macos") && finds
}

/// The terminal's font in force (RC-010-17): Cascadia Mono at 13 until another is chosen.
pub fn font() -> FontSettings {
    let chosen = theme::fonts::fonts().terminal;
    FontSettings {
        size: chosen.size,
        scale_factor: 1.3,
        font_type: chosen.font,
    }
}

#[cfg(test)]
#[path = "term_tests.rs"]
mod tests;
