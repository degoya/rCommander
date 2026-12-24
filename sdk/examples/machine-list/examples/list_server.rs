//! ============================================================================================
//! A TOY. EVERY MACHINE, PERSON AND TOKEN IN HERE IS INVENTED, AND THIS IS NO MODEL FOR A REAL
//! SERVER: its token is printed in this file, it encrypts nothing and answers one request at a
//! time. It exists so that the plugin beside it has something to talk to. Never put a real machine
//! into it, and never let it listen on anything but this machine.
//! ============================================================================================
//!
//! The machine list of this example, standard library only. Run it with
//! `cargo run -p rc-example-machine-list --example list_server`. The tests of `src/lib.rs` start it on a
//! free port.

use std::{
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::Duration,
};

const PORT: u16 = 8742;
/// What a caller has to send as `Authorization: Bearer <token>`.
pub const TOKEN: &str = "invented-token";
/// The most machines on one page, however many are asked for, so that these few make several.
const PAGE_SIZE: usize = 3;
/// The longest request read.
const MAX_REQUEST_BYTES: u64 = 64 * 1024;

/// The machines, each with whether it is still in use. Two of them have gaps, as real lists do.
const MACHINES: [(bool, &str); 8] = [
    (
        true,
        r#"{"id": 11, "name": "tide-01", "address": "tide-01.example.net", "port": 22,
            "protocol": "ssh", "user": "warden", "place": ["North pier", "Rack 1"],
            "tags": ["tides", "critical"], "note": "Measures the tide.\nRestart only at low water."}"#,
    ),
    (
        true,
        r#"{"id": 12, "name": "tide-02", "address": "192.0.2.12", "port": 2222,
            "protocol": "ssh", "user": null, "place": ["North pier", "Rack 2"], "tags": ["tides"]}"#,
    ),
    (
        true,
        r#"{"id": 13, "name": "charts", "address": "charts.example.net", "port": 22,
            "protocol": "sftp", "user": "mapmaker", "place": ["Office"], "tags": [], "note": ""}"#,
    ),
    (
        false,
        r#"{"id": 14, "name": "old-fog-horn", "address": "192.0.2.14", "port": 21,
            "protocol": "ftp", "place": ["Attic"], "tags": ["retired"]}"#,
    ),
    // No address yet.
    (
        true,
        r#"{"id": 15, "name": "buoy-07", "address": null, "port": 22, "protocol": "ssh",
            "place": ["Sea"], "tags": []}"#,
    ),
    (
        true,
        r#"{"id": 16, "name": "logbook", "address": "2001:db8::16", "port": 21,
            "protocol": "ftps", "user": "clerk", "place": ["Office", "Cellar 1/2"], "tags": []}"#,
    ),
    // Typed in by hand and never given an id.
    (
        true,
        r#"{"name": "spare lamp", "address": "192.0.2.99", "port": 22, "protocol": "ssh"}"#,
    ),
    (
        true,
        r#"{"id": 18, "name": "lamp", "address": "lamp.example.net", "port": 22,
            "protocol": "ssh", "user": "keeper"}"#,
    ),
];

struct Request {
    target: String,
    authorization: String,
}

fn main() -> io::Result<()> {
    let listener = listen(PORT)?;
    println!("The toy machine list, with invented machines only.");
    println!("Address: http://127.0.0.1:{PORT}   Token: {TOKEN}");
    println!("Ctrl+C ends it.");
    serve(&listener)
}

/// A listener on this machine's own address, `port` 0 for a free one. There is no way to name
/// another address.
pub fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

/// Answers one request after the other until the listener fails.
pub fn serve(listener: &TcpListener) -> io::Result<()> {
    for stream in listener.incoming() {
        // A caller that hangs up half-way is no reason to stop.
        if let Err(error) = answer(stream?) {
            eprintln!("a request failed: {error}");
        }
    }
    Ok(())
}

fn answer(mut stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let request = read_request(&stream)?;
    let (status, body) = route(&request);
    println!("{} -> {status}", request.target);
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

fn route(request: &Request) -> (&'static str, String) {
    if request.authorization != format!("Bearer {TOKEN}") {
        return ("401 Unauthorized", String::new());
    }
    let Some(query) = request.target.strip_prefix("/v1/machines?") else {
        return ("404 Not Found", String::new());
    };
    let asked = |name: &str| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
    };
    let number = |name: &str| asked(name).and_then(|value| value.parse::<usize>().ok());
    let all = asked("state") == Some("all");
    let size = number("size").unwrap_or(PAGE_SIZE).clamp(1, PAGE_SIZE);
    let page = number("page").unwrap_or(1).max(1);
    let machines: Vec<&str> = MACHINES
        .iter()
        .filter(|(active, _)| all || *active)
        .map(|(_, machine)| *machine)
        .collect();
    let pages = machines.len().div_ceil(size);
    let shown: Vec<&str> = machines
        .into_iter()
        .skip((page - 1).saturating_mul(size))
        .take(size)
        .collect();
    let body = format!(
        "{{\"pages\": {pages}, \"machines\": [{}]}}",
        shown.join(",")
    );
    ("200 OK", body)
}

/// Reads the head of one request; a `GET` has no body.
fn read_request(stream: &TcpStream) -> io::Result<Request> {
    let broken = || io::Error::from(io::ErrorKind::InvalidData);
    let mut reader = BufReader::new(stream.take(MAX_REQUEST_BYTES));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut words = first.split_whitespace();
    if words.next() != Some("GET") {
        return Err(broken());
    }
    let target = words.next().ok_or_else(broken)?.to_owned();
    let mut authorization = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(broken());
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("authorization")
        {
            authorization = value.trim().to_owned();
        }
    }
    Ok(Request {
        target,
        authorization,
    })
}
