//! The breadcrumb path bar: whether a panel's path header shows its folders as buttons, with the
//! folder's item count and the volume's free space under them. Off by default; not protected.

use super::{SettingKind, SettingPage, SettingSpec};

/// Whether the path header is a breadcrumb bar with a count and free space line.
pub const PATH_BREADCRUMBS_KEY: &str = "appearance.path_breadcrumbs";

pub(super) const BREADCRUMBS: SettingSpec = SettingSpec {
    key: PATH_BREADCRUMBS_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.appearance.path_breadcrumbs",
    help: "setting.appearance.path_breadcrumbs.help",
    protected: false,
    restart: false,
};
