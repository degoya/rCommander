//! The contracts a test bed is built against: the current one, and earlier ones exactly as they
//! were, so a test shows that a plugin built before a step still runs.

/// The contract every plugin was built against before RC-100-14.
const WIT_0_1_0: &str = include_str!("rcommander-0.1.0.wit");
/// The contract of RC-100-14, before `http` and the secrets world (RC-100-33).
const WIT_0_2_0: &str = include_str!("rcommander-0.2.0.wit");
/// The contract of RC-100-33, before the inventory world (RC-100-39).
const WIT_0_3_0: &str = include_str!("rcommander-0.3.0.wit");
/// The contract of RC-100-39, before `checkout` and `checkin` (RC-100-38).
const WIT_0_4_0: &str = include_str!("rcommander-0.4.0.wit");
/// The contract of RC-120-40, before the content world (RC-120-42).
const WIT_0_7_0: &str = include_str!("rcommander-0.7.0.wit");
/// The contract of RC-120-42, before the file-system and connection worlds and `checkout-for`
/// (RC-120-41, RC-130-09, RC-130-11).
const WIT_0_8_0: &str = include_str!("rcommander-0.8.0.wit");
/// The contract of RC-120-41, before the version of a file (RC-130-13).
const WIT_0_9_0: &str = include_str!("rcommander-0.9.0.wit");

/// The WIT text of contract `version`.
pub(super) fn wit(version: &str) -> &'static str {
    match version {
        "0.1.0" => WIT_0_1_0,
        "0.2.0" => WIT_0_2_0,
        "0.3.0" => WIT_0_3_0,
        "0.4.0" => WIT_0_4_0,
        "0.7.0" => WIT_0_7_0,
        "0.8.0" => WIT_0_8_0,
        "0.9.0" => WIT_0_9_0,
        current if current == rc_plugin_api::API_VERSION => rc_plugin_api::WIT,
        other => panic!("the test bed knows no contract {other}"),
    }
}
