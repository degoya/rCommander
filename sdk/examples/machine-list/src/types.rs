//! The inventory world's shapes this plugin uses, mirrored from the contract
//! (`rcommander.wit`), so the logic in `lib.rs` is plain Rust that `cargo test` runs without a
//! WebAssembly toolchain. `guest.rs` maps each to its WIT twin and nothing more.

/// `protocol`: how rCommander connects to a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Ssh,
    Sftp,
    Ftp,
    Ftps,
}

/// `inventory-host`: one host of the inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryHost {
    /// The list's own id of the machine: what rCommander matches its connection by.
    pub external_id: String,
    pub name: String,
    /// A host name or an IP address, nothing else.
    pub address: String,
    pub port: u16,
    pub protocol: Protocol,
    pub user: Option<String>,
    /// The folder below the source's folder, `/`-separated; empty for the source's folder.
    pub folder: String,
    pub tags: Vec<String>,
    pub note: Option<String>,
}

/// `failure-kind`, the cases this inventory answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    AccessDenied,
    BadData,
    Io,
}

/// `failure`: a kind, an optional code from `locales/` and the values of its text's `{name}`s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: Option<&'static str>,
    pub params: Vec<(String, String)>,
}

impl Failure {
    /// A failure of `kind` rCommander has words for itself.
    #[must_use]
    pub fn of(kind: FailureKind) -> Self {
        Self {
            kind,
            code: None,
            params: Vec::new(),
        }
    }

    /// A failure with one of the codes in `locales/`.
    #[must_use]
    pub fn coded(kind: FailureKind, code: &'static str) -> Self {
        Self {
            code: Some(code),
            ..Self::of(kind)
        }
    }

    /// The failure with a value for its text.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.params.push((name.to_owned(), value.to_string()));
        self
    }
}

/// `http-response`, the parts this inventory reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// What the plugin asks of rCommander: the `http`, `host` and `settings` interfaces. The component
/// implements it with the host's functions, the tests with a socket.
pub trait Host {
    /// One `GET`. A relative `path` is resolved against the address the person entered; a redirect
    /// is answered, never followed; a refused or failed request is an `Err`.
    fn get(&mut self, path: &str, headers: &[(String, String)]) -> Result<HttpResponse, Failure>;
    /// A line for rCommander's log.
    fn log(&mut self, level: &str, message: &str);
    /// The value of a setting of `manifest.toml`.
    fn setting(&mut self, name: &str) -> Option<String>;
}
