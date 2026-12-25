use rc_db::Db;

use super::Route;
use crate::{Connection, ConnectionDraft, Proxy, ProxyId, ProxyKind};

async fn connection(host: &str, port: i64, user: Option<&str>) -> Connection {
    let draft = ConnectionDraft {
        port: Some(port),
        username: user.map(str::to_owned),
        ..ConnectionDraft::new("box", host)
    };
    let db = Db::open_in_memory().await.expect("db");
    db.create_connection(None, &draft).await.expect("created")
}

#[tokio::test]
async fn a_route_tells_host_port_user_and_every_jump_host_apart() {
    let target = connection("a.example.org", 22, Some("tester")).await;
    let route = Route::to(&[], &target);
    for other in [
        connection("b.example.org", 22, Some("tester")).await,
        connection("a.example.org", 2222, Some("tester")).await,
        connection("a.example.org", 22, Some("root")).await,
        connection("a.example.org", 22, None).await,
    ] {
        assert!(route != Route::to(&[], &other));
    }
    let jump = connection("jump.example.org", 22, Some("tester")).await;
    let moved = connection("jump.example.net", 22, Some("tester")).await;
    let through = Route::to(std::slice::from_ref(&jump), &target);
    assert!(through != route);
    assert!(through != Route::to(&[moved], &target));
    assert!(through == Route::to(&[jump], &target));
    assert_eq!(format!("{through:?}"), "Route(..)");
}

#[tokio::test]
async fn the_proxy_in_front_is_part_of_it() {
    let target = connection("a.example.org", 22, Some("tester")).await;
    let proxy = Proxy {
        id: ProxyId(1),
        name: "office".to_owned(),
        kind: ProxyKind::Socks5,
        host: "proxy.example.org".to_owned(),
        port: 1080,
        username: None,
        has_password: false,
        created_at: String::new(),
        updated_at: String::new(),
        connections: 1,
    };
    let route = |proxy: Option<&Proxy>| Route::to(&[], &target).behind(proxy);
    assert!(route(None) == Route::to(&[], &target));
    assert!(route(Some(&proxy)) != route(None));
    let change = |change: fn(&mut Proxy)| {
        let mut changed = proxy.clone();
        change(&mut changed);
        route(Some(&changed)) != route(Some(&proxy))
    };
    assert!(change(|proxy| proxy.id = ProxyId(2)));
    assert!(change(|proxy| proxy.kind = ProxyKind::Http));
    assert!(change(|proxy| proxy.host = "proxy.example.net".to_owned()));
    assert!(change(|proxy| proxy.port = 1081));
    assert!(change(|proxy| proxy.username = Some("me".to_owned())));
    assert!(!change(|proxy| {
        proxy.name = "head office".to_owned();
        proxy.connections = 7;
    }));
}

#[tokio::test]
async fn a_name_and_a_start_directory_are_no_part_of_it() {
    let target = connection("a.example.org", 22, Some("tester")).await;
    let renamed = Connection {
        name: "other".to_owned(),
        start_directory: Some("/srv".to_owned()),
        theme_dark: Some("night".to_owned()),
        ..target.clone()
    };
    assert!(Route::to(&[], &target) == Route::to(&[], &renamed));
}
