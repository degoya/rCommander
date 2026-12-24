//! ============================================================================================
//! A TOY. EVERY KEY, ACCOUNT AND SERVER IN HERE IS INVENTED, AND THIS IS NO MODEL FOR A REAL
//! SERVER: it asks nobody who they are, encrypts nothing, answers one request at a time and
//! forgets everything when it stops. It exists so that the plugin beside it has something to talk
//! to. Never put a real secret into it, and never let it listen on anything but this machine.
//! ============================================================================================
//!
//! The key cabinet of this example, standard library only. Run it with
//! `cargo run -p rc-example-key-cabinet --example cabinet_server`, or with `-- --locked` for a cabinet
//! nobody has unlocked. The tests of `src/lib.rs` start it on a free port.

use std::{
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The port `manifest.toml` grants the plugin.
const PORT: u16 = 8741;
/// The longest request read.
const MAX_REQUEST_BYTES: u64 = 64 * 1024;
/// The longest loan.
const MAX_MINUTES: u64 = 240;

const OK: &str = "200 OK";
const BAD_REQUEST: &str = "400 Bad Request";
const NOT_FOUND: &str = "404 Not Found";
const LOCKED: &str = "423 Locked";

/// One key on its hook: what a search shows, and its fields with their invented values.
struct Key {
    id: &'static str,
    title: &'static str,
    user: &'static str,
    address: &'static str,
    fields: &'static [(&'static str, &'static str)],
}

const KEYS: [Key; 3] = [
    Key {
        id: "k1",
        title: "Harbour gate",
        user: "warden",
        address: "harbour.example.net",
        fields: &[("password", "invented harbour word")],
    },
    Key {
        id: "k2",
        title: "Lighthouse",
        user: "keeper",
        address: "lighthouse.example.net",
        fields: &[
            ("private-key", "an invented key,\nof two lines\n"),
            ("passphrase", "invented lighthouse phrase"),
        ],
    },
    Key {
        id: "k3",
        title: "Weather station",
        user: "observer",
        address: "weather.example.net",
        fields: &[("password", "invented weather word"), ("totp", "000000")],
    },
];

/// The cabinet's state: whether it is locked, and the loans still out.
pub struct Cabinet {
    locked: bool,
    lent: u32,
    out: Vec<String>,
}

struct Request {
    method: String,
    target: String,
    body: String,
}

fn main() -> io::Result<()> {
    let locked = std::env::args()
        .skip(1)
        .any(|argument| argument == "--locked");
    let listener = listen(PORT)?;
    println!("The toy key cabinet, with invented keys only, on http://127.0.0.1:{PORT}");
    println!("Ctrl+C ends it.");
    Cabinet::new(locked).serve(&listener)
}

/// A listener on this machine's own address, `port` 0 for a free one. There is no way to name
/// another address.
pub fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

impl Cabinet {
    pub fn new(locked: bool) -> Self {
        Self {
            locked,
            lent: 0,
            out: Vec::new(),
        }
    }

    /// Answers one request after the other until the listener fails.
    pub fn serve(mut self, listener: &TcpListener) -> io::Result<()> {
        for stream in listener.incoming() {
            // A caller that hangs up half-way is no reason to stop.
            if let Err(error) = self.answer(stream?) {
                eprintln!("a request failed: {error}");
            }
        }
        Ok(())
    }

    fn answer(&mut self, mut stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let request = read_request(&stream)?;
        let (status, body) = self.route(&request);
        // The method and the path, never a body: it may hold a value.
        println!("{} {} -> {status}", request.method, request.target);
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )?;
        stream.flush()
    }

    fn route(&mut self, request: &Request) -> (&'static str, String) {
        let target = request.target.as_str();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let parts: Vec<String> = path.split('/').skip(1).map(decode).collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        match (request.method.as_str(), parts.as_slice()) {
            ("GET", ["status"]) => {
                let state = if self.locked { "locked" } else { "ready" };
                (OK, state.to_owned())
            }
            _ if self.locked => (LOCKED, String::new()),
            ("GET", ["keys"]) => (OK, find(&form(query, "find"))),
            ("GET", ["keys", id, field]) => match value(id, field) {
                Some(value) => (OK, value.to_owned()),
                None => (NOT_FOUND, String::new()),
            },
            ("POST", ["loans"]) => self.lend(&request.body),
            ("DELETE", ["loans", id]) => self.take_back(id),
            _ => (NOT_FOUND, String::new()),
        }
    }

    fn lend(&mut self, asked: &str) -> (&'static str, String) {
        if form(asked, "reason").trim().is_empty() {
            return (BAD_REQUEST, "reason-missing".to_owned());
        }
        let Some(value) = value(&form(asked, "key"), &form(asked, "field")) else {
            return (NOT_FOUND, String::new());
        };
        let minutes = form(asked, "minutes")
            .parse::<u64>()
            .unwrap_or(MAX_MINUTES)
            .clamp(1, MAX_MINUTES);
        self.lent += 1;
        let loan = format!("loan-{}", self.lent);
        // Each loan is for an account of its own, as a system would make one for a session.
        let account = format!("guest-{}", self.lent);
        let until = now() + minutes * 60;
        let answer = format!("loan: {loan}\naccount: {account}\nuntil: {until}\n\n{value}");
        self.out.push(loan);
        (OK, answer)
    }

    /// A loan whose time has passed is taken back like any other.
    fn take_back(&mut self, loan: &str) -> (&'static str, String) {
        let Some(at) = self.out.iter().position(|out| out == loan) else {
            return (NOT_FOUND, String::new());
        };
        self.out.remove(at);
        (OK, String::new())
    }
}

/// The keys whose title, user or address holds `text`: a line each, and no value in it.
fn find(text: &str) -> String {
    let text = text.to_lowercase();
    KEYS.iter()
        .filter(|key| {
            [key.title, key.user, key.address]
                .iter()
                .any(|shown| shown.to_lowercase().contains(&text))
        })
        .map(|key| {
            format!(
                "{}\t{}\t{}\tssh://{}\n",
                key.id, key.title, key.user, key.address
            )
        })
        .collect()
}

fn value(id: &str, field: &str) -> Option<&'static str> {
    let key = KEYS.iter().find(|key| key.id == id)?;
    key.fields
        .iter()
        .find(|(name, _)| *name == field)
        .map(|(_, value)| *value)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Reads one request: its first line, the length of its body, its body.
fn read_request(stream: &TcpStream) -> io::Result<Request> {
    let broken = || io::Error::from(io::ErrorKind::InvalidData);
    let mut reader = BufReader::new(stream.take(MAX_REQUEST_BYTES));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut words = first.split_whitespace();
    let method = words.next().ok_or_else(broken)?.to_owned();
    let target = words.next().ok_or_else(broken)?.to_owned();
    let mut length = 0;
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
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<u64>().map_err(|_| broken())?;
        }
    }
    let mut body = String::new();
    reader.take(length).read_to_string(&mut body)?;
    Ok(Request {
        method,
        target,
        body,
    })
}

/// The value of `name` in `a=1&b=2`, empty when it is not there.
fn form(text: &str, name: &str) -> String {
    text.split('&')
        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
        .map(decode)
        .unwrap_or_default()
}

/// `text` with every `%41` as the byte it stands for.
fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((first, behind)) = rest.split_first() {
        let escaped = behind
            .get(..2)
            .filter(|_| *first == b'%')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(escaped.unwrap_or(*first));
        rest = if escaped.is_some() {
            &behind[2..]
        } else {
            behind
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
