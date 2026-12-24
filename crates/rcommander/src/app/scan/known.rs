//! What the window knows of the virus check for the run: whether a person has switched it on, and
//! what the last trial of the scanner showed. Statics (`app/known.rs`), as the palette, the menus,
//! the settings and the results window all read them while they draw.

use rc_engine::ScannerTest;

use crate::app::known::Known;

/// Off until the engine says otherwise, as it is delivered.
static ON: Known<bool> = Known::new("app.scan.on", false);
static TRIAL: Known<Trial> = Known::new("app.scan.trial", Trial::Untried);

/// Where "Test scanner" stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trial {
    /// Not pressed since the program started, or the switch or the address changed since.
    Untried,
    Running,
    Done(ScannerTest),
    /// The engine refused, with this error code.
    Refused(&'static str),
}

/// Whether the virus check is switched on.
pub fn on() -> bool {
    ON.get()
}

pub fn set_on(on: bool) {
    ON.set(on);
}

pub fn trial() -> Trial {
    TRIAL.get()
}

pub fn set_trial(trial: Trial) {
    TRIAL.set(trial);
}
