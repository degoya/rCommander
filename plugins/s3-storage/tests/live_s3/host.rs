//! rCommander's side of the plugin, over curl: it signs what the plugin describes ([`sign`]). The
//! signature reaches curl on its standard input, never on a command line.

use rc_plugin_s3_storage::types::{Failure, FailureKind, Host, HttpResponse, Sink, Source};
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::sign;

pub const SRC: Source = 1;
pub const OUT: Sink = 2;

/// The server `scripts/live-servers/s3/run.sh` started.
#[derive(Clone)]
pub struct Server {
    pub url: String,
    pub region: String,
    pub key: String,
    pub secret: String,
    pub bucket: String,
}

impl Server {
    /// `None`, with a line that says so, without the variables of `run.sh`.
    pub fn from_env() -> Option<Self> {
        let read = |name: &str| std::env::var(format!("RC_LIVE_S3_{name}")).ok();
        let server = (|| {
            Some(Self {
                url: read("URL")?,
                region: read("REGION")?,
                key: read("KEY")?,
                secret: read("SECRET")?,
                bucket: read("BUCKET")?,
            })
        })();
        if server.is_none() {
            eprintln!("skipped: no server (scripts/live-servers/s3/run.sh starts one)");
        }
        server
    }
}

pub struct Curl {
    pub server: Server,
    /// The form's bucket; empty for the list of buckets.
    pub bucket: String,
    pub source: Vec<u8>,
    pub sink: Vec<u8>,
    /// The person stops the job once this many requests are sent.
    pub stop_after: Option<usize>,
    pub requests: Vec<String>,
    folder: PathBuf,
}

impl Curl {
    /// `name`: the test, for its files.
    pub fn new(server: Server, name: &str) -> Self {
        let base =
            std::env::var_os("RC_LIVE_S3_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let folder = base.join(format!("rc-live-s3-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder for curl's files");
        Self {
            bucket: server.bucket.clone(),
            server,
            source: Vec::new(),
            sink: Vec::new(),
            stop_after: None,
            requests: Vec::new(),
            folder,
        }
    }

    fn exchange(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure> {
        self.requests.push(format!("{method} {url}"));
        let [sent, head, answer] = ["sent", "head", "answer"].map(|name| self.folder.join(name));
        std::fs::write(&sent, body).expect("the body");
        std::fs::write(&answer, b"").expect("the answer");
        let mut curl = Command::new("curl");
        curl.args([
            "--silent",
            "--show-error",
            "--max-time",
            "60",
            "--config",
            "-",
        ])
        .arg("--dump-header")
        .arg(&head)
        .arg("--output")
        .arg(&answer);
        match method {
            "HEAD" => {
                curl.arg("--head");
            }
            "GET" | "DELETE" => {
                curl.args(["--request", method]);
            }
            _ => {
                let mut data = std::ffi::OsString::from("@");
                data.push(&sent);
                curl.args(["--request", method, "--header", "Expect:"])
                    .arg("--data-binary")
                    .arg(data);
                if !headers
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                {
                    curl.args(["--header", "Content-Type: application/octet-stream"]);
                }
            }
        }
        for (name, value) in headers {
            curl.arg("--header").arg(format!("{name}: {value}"));
        }
        curl.arg(format!("{}{url}", self.server.url));
        let mut child = curl
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("curl starts");
        let host = self.server.url.trim_start_matches("http://");
        let mut signature = String::new();
        for (name, value) in sign::headers(&self.server, (method, host, url), headers, body) {
            signature.push_str(&format!("header = \"{name}: {value}\"\n"));
        }
        child
            .stdin
            .take()
            .expect("piped above")
            .write_all(signature.as_bytes())
            .expect("the signature");
        if !child.wait().expect("curl ends").success() {
            return Err(Failure::coded(FailureKind::Io, "plugin_http_failed"));
        }
        let head = std::fs::read_to_string(&head).expect("the headers");
        // The last block: an interim answer has one of its own.
        let block = head
            .trim_end()
            .rsplit("\r\n\r\n")
            .next()
            .unwrap_or_default();
        let mut lines = block.lines();
        let status = lines
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .and_then(|status| status.parse().ok())
            .expect("a status line");
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
            .collect();
        let body = if method == "HEAD" {
            Vec::new()
        } else {
            std::fs::read(&answer).expect("the body")
        };
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}

impl Drop for Curl {
    fn drop(&mut self) {
        // Left behind, it goes with the folder of the run.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Host for Curl {
    fn log(&mut self, level: &str, message: &str) {
        println!("{level}: {message}");
    }

    fn source_size(&mut self, _src: Source) -> u64 {
        self.source.len() as u64
    }

    fn should_stop(&mut self) -> bool {
        self.stop_after
            .is_some_and(|most| self.requests.len() >= most)
    }

    fn field(&mut self, name: &str) -> Option<String> {
        match name {
            "region" => Some(self.server.region.clone()),
            "bucket" => Some(self.bucket.clone()),
            _ => None,
        }
    }

    fn http(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure> {
        self.exchange(method, url, headers, body)
    }

    fn send(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        _body: Source,
        offset: u64,
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        let from = usize::try_from(offset).expect("offset");
        let to = from + usize::try_from(length).expect("length");
        let part = self.source[from..to].to_vec();
        self.exchange(method, url, headers, &part)
    }

    fn receive(
        &mut self,
        url: &str,
        headers: &[(String, String)],
        _out: Sink,
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        let mut answer = self.exchange("GET", url, headers, &[])?;
        if (200..300).contains(&answer.status) {
            if answer.body.len() as u64 > length {
                return Err(Failure::coded(FailureKind::Io, "plugin_http_too_large"));
            }
            self.sink = std::mem::take(&mut answer.body);
        }
        Ok(answer)
    }

    fn committed(&mut self, _out: Sink) -> u64 {
        self.sink.len() as u64
    }
}
