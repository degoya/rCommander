//! A server that checks a signature the way S3 does, for the tests: from the bytes it received,
//! with an encoder and an HMAC of its own, nothing shared with the code that signed.

use std::sync::{Arc, Mutex};

use sha2::{Digest as _, Sha256};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
};

pub(crate) const KEY_ID: &str = "AKIACANARY5521";
pub(crate) const SECRET: &str = "canary/secret+key5521";
pub(crate) const TOKEN: &str = "canary/token+5521==";
pub(crate) const REGION: &str = "eu-test-1";

/// One request as it arrived.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    pub(crate) method: String,
    /// The path and query, byte for byte.
    pub(crate) target: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

impl Seen {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(other, _)| other == name)
            .map(|(_, value)| value.as_str())
    }

    /// The part of `Authorization` after `name=`.
    pub(crate) fn authorization(&self, name: &str) -> Option<&str> {
        self.header("authorization")?
            .split([',', ' '])
            .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
    }

    /// What S3 checks: the hash of the body, that `host` and every `x-amz-*` header is signed, and
    /// the signature over what was received.
    pub(crate) fn verify(&self) -> Result<(), String> {
        let hash = hex(&Sha256::digest(&self.body));
        if self.header("x-amz-content-sha256") != Some(hash.as_str()) {
            return Err("the body is not the one signed".to_owned());
        }
        let signed = self
            .authorization("SignedHeaders")
            .ok_or("no signed headers")?;
        let names: Vec<&str> = signed.split(';').collect();
        for (name, _) in &self.headers {
            let needed = name == "host" || name.starts_with("x-amz-");
            if needed && !names.contains(&name.as_str()) {
                return Err(format!("{name} is not signed"));
            }
        }
        let (path, query) = self.target.split_once('?').unwrap_or((&self.target, ""));
        let mut pairs: Vec<String> = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                format!("{}={}", again(name, ""), again(value, ""))
            })
            .collect();
        pairs.sort();
        let mut canonical = format!(
            "{}\n{}\n{}\n",
            self.method,
            again(path, "/"),
            pairs.join("&")
        );
        for name in &names {
            let values: Vec<&str> = self
                .headers
                .iter()
                .filter(|(other, _)| other == name)
                .map(|(_, value)| value.trim())
                .collect();
            canonical += &format!("{name}:{}\n", values.join(","));
        }
        canonical += &format!("\n{signed}\n{hash}");
        let moment = self.header("x-amz-date").ok_or("no date")?;
        let scope = format!("{}/{REGION}/s3/aws4_request", &moment[..8]);
        if self.authorization("Credential") != Some(format!("{KEY_ID}/{scope}").as_str()) {
            return Err("another credential".to_owned());
        }
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{moment}\n{scope}\n{}",
            hex(&Sha256::digest(&canonical))
        );
        let mut key = format!("AWS4{SECRET}").into_bytes();
        for part in [&moment[..8], REGION, "s3", "aws4_request"] {
            key = hmac(&key, part.as_bytes());
        }
        let expected = hex(&hmac(&key, to_sign.as_bytes()));
        if self.authorization("Signature") == Some(expected.as_str()) {
            Ok(())
        } else {
            Err(format!("SignatureDoesNotMatch:\n{canonical}"))
        }
    }
}

/// RFC 2104 by hand, over the hash alone.
fn hmac(key: &[u8], message: &[u8]) -> Vec<u8> {
    let mut block = [0_u8; 64];
    if key.len() > block.len() {
        block[..32].copy_from_slice(&Sha256::digest(key)[..]);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |with: u8| block.iter().map(|byte| byte ^ with).collect::<Vec<u8>>();
    let inner = Sha256::digest([pad(0x36), message.to_vec()].concat());
    Sha256::digest([pad(0x5c), inner[..].to_vec()].concat())[..].to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `text` decoded and encoded again as a server does it, with `keep` left as it is.
fn again(text: &str, keep: &str) -> String {
    let mut plain = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let digits = std::str::from_utf8(&after[..2]).expect("digits");
            plain.push(u8::from_str_radix(digits, 16).expect("an escape"));
            rest = &after[2..];
        } else {
            plain.push(byte);
            rest = after;
        }
    }
    plain
        .iter()
        .map(|&byte| {
            let character = char::from(byte);
            if character.is_ascii_alphanumeric() || format!("-._~{keep}").contains(character) {
                character.to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// `HTTP/1.1 <status>` with `headers` (each line with its end) and `body`.
pub(crate) fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut answer = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend_from_slice(body);
    answer
}

/// The server: every connection carries one request, `answer` says what comes back.
pub(crate) struct FakeS3 {
    pub(crate) port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl FakeS3 {
    pub(crate) async fn start(answer: impl Fn(&Seen) -> Vec<u8> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&seen);
        let answer = Arc::new(answer);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (answer, requests) = (Arc::clone(&answer), Arc::clone(&requests));
                tokio::spawn(async move {
                    let Some(request) = read(&mut stream).await else {
                        return;
                    };
                    let bytes = answer(&request);
                    requests.lock().expect("requests").push(request);
                    if bytes.is_empty() {
                        // No answer: the connection stays open as long as the client waits.
                        std::future::pending::<()>().await;
                    }
                    // A client that has read enough is gone before the end.
                    let _ = stream.write_all(&bytes).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self { port, seen }
    }

    /// A server that answers `200` to a request it can verify and the reason otherwise.
    pub(crate) async fn verifying() -> Self {
        Self::start(|seen| match seen.verify() {
            Ok(()) => reply("200 OK", "", b"stored"),
            Err(why) => reply("403 Forbidden", "", why.as_bytes()),
        })
        .await
    }

    /// A server that takes every `PUT` and never answers it.
    pub(crate) async fn silent() -> Self {
        Self::start(|seen| match seen.method.as_str() {
            "PUT" => Vec::new(),
            _ => reply("200 OK", "", b""),
        })
        .await
    }

    pub(crate) fn requests(&self) -> Vec<Seen> {
        self.seen.lock().expect("requests").clone()
    }
}

async fn read(stream: &mut TcpStream) -> Option<Seen> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    let end = loop {
        if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break at;
        }
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => return None,
            Ok(count) => bytes.extend_from_slice(&buffer[..count]),
        }
    };
    let head = String::from_utf8(bytes[..end].to_vec()).ok()?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_owned(), first.next()?.to_owned());
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let mut seen = Seen {
        method,
        target,
        headers,
        body: bytes[end + 4..].to_vec(),
    };
    let length = seen
        .header("content-length")
        .and_then(|length| length.parse().ok())
        .unwrap_or(0);
    while seen.body.len() < length {
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => return None,
            Ok(count) => seen.body.extend_from_slice(&buffer[..count]),
        }
    }
    Some(seen)
}
