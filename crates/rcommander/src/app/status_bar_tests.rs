//! The status bar's count of the running port forwards (RC-110-03): "Forwards: n" while some
//! run, each in the tooltip with its name; nothing while none runs. Whether the setting
//! `ssh.forwards_in_status_bar` shows them is the engine's (`rc-engine` `forwards_tests.rs`).

use rc_engine::{ConnectionId, Forward};

use super::forwards_text;
use crate::app::harness::Harness;

fn forward(id: i64, bind: (&str, u16), target: (&str, u16), name: Option<&str>) -> Forward {
    Forward {
        id,
        connection_id: ConnectionId(7),
        bind_address: bind.0.to_owned(),
        bind_port: bind.1,
        target_host: target.0.to_owned(),
        target_port: target.1,
        auto_start: false,
        name: name.map(str::to_owned),
        sort_order: id,
    }
}

/// None runs: nothing shown. Two run: the count and each forward in the tooltip, named ones with
/// their name, an IPv6 bind in brackets; one alone counts one.
#[tokio::test]
async fn the_status_bar_counts_the_running_forwards_and_names_each_in_its_tooltip() {
    let (_root, harness) = Harness::temp_with_db().await;
    let none = harness.app.engine.status_bar_forwards();
    assert_eq!(forwards_text(&none), None, "no forward runs");

    let running = [
        forward(1, ("127.0.0.1", 5432), ("db", 5432), Some("prod")),
        forward(2, ("::1", 8080), ("web", 80), None),
    ];
    let (shown, tip) = forwards_text(&running).expect("shown");
    assert!(shown.contains('2') && !shown.contains('{'), "{shown}");
    assert_eq!(
        tip,
        "127.0.0.1:5432 \u{2192} db:5432 (prod), [::1]:8080 \u{2192} web:80"
    );
    let (shown, tip) = forwards_text(&running[1..]).expect("shown");
    assert!(shown.contains('1') && !shown.contains('2'), "{shown}");
    assert_eq!(tip, "[::1]:8080 \u{2192} web:80");
}
