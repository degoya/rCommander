//! The logic against the example's own server, over a real socket, and against answers no honest
//! server gives.

use std::{
    io::{self, Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use super::types::{Failure, FailureKind, Host, HttpResponse, InventoryHost, Protocol};
use super::{AUTHORIZATION, BAD_ANSWER, MAX_HOSTS, MAX_PAGES, TOKEN_REFUSED, TOO_MANY, list};

#[path = "../examples/list_server.rs"]
#[allow(
    dead_code,
    reason = "the tests start the server themselves; its `main` is the example's"
)]
mod server;

/// What rCommander is to the component: a relative path goes to the entered address, the marker is
/// filled with the stored token on the way out, a log line is kept.
struct Wire {
    address: SocketAddr,
    token: &'static str,
    machines: Option<&'static str>,
    asked: Vec<String>,
    log: Vec<String>,
}

impl Wire {
    fn to_the_server() -> Self {
        let listener = server::listen(0).expect("a free port");
        let address = listener.local_addr().expect("a bound port");
        std::thread::spawn(move || server::serve(&listener));
        Self {
            address,
            token: server::TOKEN,
            machines: Some("active"),
            asked: Vec::new(),
            log: Vec::new(),
        }
    }
}

impl Host for Wire {
    fn get(&mut self, path: &str, headers: &[(String, String)]) -> Result<HttpResponse, Failure> {
        assert!(path.starts_with('/'), "a path, resolved by the host");
        self.asked.push(path.to_owned());
        let headers: String = headers
            .iter()
            .map(|(name, value)| {
                assert!(!value.contains(self.token), "the plugin has no token");
                let value = value.replace("{{secret:api_token}}", self.token);
                format!("{name}: {value}\r\n")
            })
            .collect();
        exchange(self.address, path, &headers).map_err(|_| Failure::of(FailureKind::Io))
    }

    fn log(&mut self, level: &str, message: &str) {
        self.log.push(format!("{level}: {message}"));
    }

    fn setting(&mut self, name: &str) -> Option<String> {
        assert_eq!(name, "machines");
        self.machines.map(str::to_owned)
    }
}

fn exchange(address: SocketAddr, path: &str, headers: &str) -> io::Result<HttpResponse> {
    let broken = || io::Error::from(io::ErrorKind::InvalidData);
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n");
    stream.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let end = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(broken)?;
    let head = String::from_utf8_lossy(&answer[..end]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .ok_or_else(broken)?;
    Ok(HttpResponse {
        status,
        body: answer[end + 4..].to_vec(),
    })
}

/// A server that answers every request alike.
struct Fixed {
    status: u16,
    body: String,
    requests: u32,
}

impl Fixed {
    fn answering(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            requests: 0,
        }
    }
}

impl Host for Fixed {
    fn get(&mut self, _: &str, _: &[(String, String)]) -> Result<HttpResponse, Failure> {
        self.requests += 1;
        Ok(HttpResponse {
            status: self.status,
            body: self.body.clone().into_bytes(),
        })
    }

    fn log(&mut self, _: &str, _: &str) {}

    fn setting(&mut self, _: &str) -> Option<String> {
        None
    }
}

/// The hosts rCommander would keep, by id: it leaves out what has no address.
fn reachable(hosts: &[InventoryHost]) -> Vec<&str> {
    hosts
        .iter()
        .filter(|host| !host.address.is_empty())
        .map(|host| host.external_id.as_str())
        .collect()
}

#[test]
fn every_page_is_read_into_one_list() {
    let mut wire = Wire::to_the_server();
    let hosts = list(&mut wire).expect("the list");
    assert_eq!(reachable(&hosts), ["11", "12", "13", "16", "18"]);
    assert_eq!(wire.asked.len(), 3);
    assert_eq!(wire.asked[2], "/v1/machines?state=active&size=100&page=3");

    let tide = &hosts[0];
    assert_eq!(tide.name, "tide-01");
    assert_eq!(tide.address, "tide-01.example.net");
    assert_eq!((tide.port, tide.protocol), (22, Protocol::Ssh));
    assert_eq!(tide.user.as_deref(), Some("warden"));
    assert_eq!(tide.folder, "North pier/Rack 1");
    assert_eq!(tide.tags, ["tides", "critical"]);
    let note = tide.note.as_deref().expect("a note");
    assert!(note.starts_with("Measures the tide.\n"));

    let charts = &hosts[2];
    assert_eq!(charts.protocol, Protocol::Sftp);
    assert_eq!(charts.note, None);
    let logbook = hosts.iter().find(|host| host.external_id == "16");
    let logbook = logbook.expect("the logbook");
    assert_eq!(logbook.folder, "Office/Cellar 1-2");
    let lamp = hosts.last().expect("a last one");
    assert_eq!((lamp.folder.as_str(), lamp.tags.len()), ("", 0));
}

/// A machine without an address keeps its id in the answer, one without an id cannot; both are in
/// the one line of the log.
#[test]
fn unusable_machines_are_counted_in_the_log() {
    let mut wire = Wire::to_the_server();
    let hosts = list(&mut wire).expect("the list");
    let buoy = hosts.iter().find(|host| host.external_id == "15");
    let buoy = buoy.expect("its id is known");
    assert_eq!((buoy.address.as_str(), buoy.port), ("", 0));
    assert!(hosts.iter().all(|host| host.name != "spare lamp"));
    assert_eq!(
        wire.log,
        ["info: left out 2 of 7: no id, address, port or known protocol"]
    );
}

#[test]
fn the_setting_brings_the_retired_machines_too() {
    let mut wire = Wire::to_the_server();
    wire.machines = Some("all");
    let hosts = list(&mut wire).expect("the list");
    assert!(reachable(&hosts).contains(&"14"));
    // A value this version does not know is the default.
    for machines in [None, Some("all&state=x")] {
        let mut wire = Wire::to_the_server();
        wire.machines = machines;
        list(&mut wire).expect("the list");
        assert!(wire.asked[0].contains("?state=active&"));
    }
}

#[test]
fn a_wrong_token_is_access_denied() {
    let mut wire = Wire::to_the_server();
    wire.token = "another-token";
    let refused = list(&mut wire).expect_err("refused");
    let wanted = Failure::coded(FailureKind::AccessDenied, TOKEN_REFUSED);
    assert_eq!(refused, wanted);
    assert_eq!(wire.asked.len(), 1);
    assert!(AUTHORIZATION.1.contains("{{secret:api_token}}"));
}

#[test]
fn a_list_that_is_too_long_is_refused_as_a_whole() {
    let machines = vec!["{\"id\": 1}"; MAX_HOSTS + 1].join(",");
    let long = format!("{{\"pages\": 1, \"machines\": [{machines}]}}");
    let refused = list(&mut Fixed::answering(200, long)).expect_err("refused");
    assert_eq!(refused.code, Some(TOO_MANY));
    let limit = ("limit".to_owned(), "10000".to_owned());
    assert_eq!(refused.params, [limit]);

    // A server that claims endless pages is asked once.
    let endless = format!("{{\"pages\": {}, \"machines\": []}}", MAX_PAGES + 1);
    let mut server = Fixed::answering(200, endless);
    assert_eq!(list(&mut server).expect_err("refused").code, Some(TOO_MANY));
    assert_eq!(server.requests, 1);
}

#[test]
fn an_answer_that_is_no_list_fails_the_call() {
    for body in [
        "",
        "<html></html>",
        "[]",
        "{\"machines\": []}",
        "{\"pages\": 1}",
        "{\"pages\": 1, \"machines\": {}}",
    ] {
        let refused = list(&mut Fixed::answering(200, body)).expect_err(body);
        assert_eq!(refused.code, Some(BAD_ANSWER), "{body}");
    }
    let broken = list(&mut Fixed::answering(500, "")).expect_err("no answer");
    assert_eq!(broken, Failure::of(FailureKind::Io));
}

/// One machine written in a way nobody expects costs that machine, not the list.
#[test]
fn an_odd_machine_is_no_reason_to_fail() {
    let body = r#"{"pages": 1, "machines": [
        7, null, {"id": "text"}, {"id": 1, "address": "a", "port": 70000, "protocol": "ssh"},
        {"id": 2, "address": "a", "port": 0, "protocol": "ssh"},
        {"id": 3, "address": "a", "port": 22, "protocol": "smoke signals"},
        {"id": 4, "address": "a.example.net", "port": 22, "protocol": "ssh", "tags": [1, " x ", ""]}
    ]}"#;
    let hosts = list(&mut Fixed::answering(200, body)).expect("the list");
    assert_eq!(hosts.len(), 4);
    assert_eq!(reachable(&hosts), ["4"]);
    assert_eq!(hosts[3].name, "a.example.net");
    assert_eq!(hosts[3].tags, ["x"]);
}

#[test]
fn the_code_agrees_with_the_manifest_and_the_catalogue() {
    let manifest = include_str!("../manifest.toml");
    assert!(manifest.contains("secrets = [\"api_token\"]"));
    assert!(manifest.contains("key = \"machines\""));
    let english = include_str!("../locales/en.json");
    for code in [TOKEN_REFUSED, BAD_ANSWER, TOO_MANY] {
        assert!(english.contains(&format!("\"{code}\"")), "{code}");
    }
}
