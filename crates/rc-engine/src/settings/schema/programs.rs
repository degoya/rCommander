//! The rows of the programs that run on F3 and F4. Protected: which they are is a person's choice,
//! never an agent's.

use super::{EDITOR_KEY, SettingKind, SettingPage, SettingSpec, VIEWER_KEY};

pub(super) const VIEWER: SettingSpec = SettingSpec {
    key: VIEWER_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Path { default: "" },
    label: "setting.files.viewer",
    help: "setting.files.viewer.help",
    protected: true,
    restart: false,
};

pub(super) const EDITOR: SettingSpec = SettingSpec {
    key: EDITOR_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Path { default: "" },
    label: "setting.files.editor",
    help: "setting.files.editor.help",
    protected: true,
    restart: false,
};
