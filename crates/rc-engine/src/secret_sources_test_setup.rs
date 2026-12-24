//! An engine with an installed test source at an entered address (RC-130-11), for the tests of its
//! access, its accounts, its words and its leases.

use std::sync::Arc;

use rc_db::Db;
use rc_plugin_host::{
    key_fingerprint, public_key_base64,
    test_support::{repackaged, secrets_package_speaking, signing_key},
    testbed::{
        self,
        secrets::{Export, LEASE_ID, SecretsBed, get_with_headers, ok_grant},
    },
};
use rc_remote::{OfferedKey, testkit::host_key_a, trust};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
    sync::{broadcast, mpsc},
};

use super::*;
use crate::{
    AuthMethod, Command, ConnectionDraft, ConnectionId, ConnectionKind, EngineEvent, Outcome,
    SecretKind, SecretParam, inventory::InventorySecret, test_support,
};

pub(super) const ID: &str = "019d0000-0000-7000-8000-0000000000b3";
pub(super) const SOURCE: &str = "plugin:019d0000-0000-7000-8000-0000000000b3";
pub(super) const TOKEN: &str = "canary-access-8842";
pub(super) const ACCOUNT: &str = "lent-admin";
const ENTERED: &str =
    "\n[capabilities]\nnet_http = { entered = true }\nsecrets = [\"token\", \"pin\"]\n";
pub(super) const LENDING: &str = "\n[secrets]\ncheckout = true\n";
/// An address nothing in these tests asks.
pub(super) const ADDRESS: &str = "https://vault.example.net/";

pub(super) struct Setup {
    root: tempfile::TempDir,
    pub(super) engine: Engine,
    pub(super) db: Db,
    pub(super) connection: ConnectionId,
    /// The login [`Setup::secret`] reads for.
    pub(super) login: Arc<LeaseClaim>,
}

impl Setup {
    /// An engine with an unlocked vault and the source of `bed` installed, which needs an
    /// address, and a connection to `port` of this machine whose password it holds.
    pub(super) async fn new(
        bed: &SecretsBed,
        extra: &str,
        kind: ConnectionKind,
        port: u16,
    ) -> Self {
        Self::speaking(bed, (extra, &[]), kind, port).await
    }

    /// [`Self::new`] of a source with texts of its own.
    pub(super) async fn speaking(
        bed: &SecretsBed,
        (extra, locales): (&str, &[(String, Vec<u8>)]),
        kind: ConnectionKind,
        port: u16,
    ) -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let engine = test_support::headless(root.path()).await;
        let db = Db::open(root.path().join("rcommander.db"))
            .await
            .expect("db");
        assert!(engine.attach_db(db.clone()));
        engine.attach_agent_sources(Vec::new());
        engine.attach_vault(test_support::fast_vault(db.clone()).await);
        engine
            .dispatch(Command::CreateVault {
                password: SecretParam::from("correct horse battery"),
            })
            .await
            .expect("vault created");
        db.set(crate::settings::FTP_ASK_PLAINTEXT_KEY, &false)
            .await
            .expect("no plaintext question");
        engine
            .set_protected_setting(WINCRED_SOURCE_KEY, &false.into())
            .await
            .expect("off");
        assert!(engine.attach_plugins(root.path().join("data"), None));
        let package = root.path().join("vault.rcplug");
        let key = signing_key(9);
        let extra = format!("{ENTERED}{extra}");
        let bytes = secrets_package_speaking(ID, ("tests-v1", &key), &bed.build(), &extra, locales);
        std::fs::write(&package, &bytes).expect("write");
        engine
            .dispatch(Command::InstallPlugin {
                path: package.display().to_string(),
                fingerprint: Some(key_fingerprint(&key.verifying_key())),
                digest: rc_plugin_host::sha256_hex(&bytes),
            })
            .await
            .expect("the window installs");
        let connection = db
            .create_connection(
                None,
                &ConnectionDraft {
                    kind,
                    port: Some(i64::from(port)),
                    username: Some("tester".to_owned()),
                    auth_method: AuthMethod::Password,
                    ..ConnectionDraft::new("db01", "127.0.0.1")
                },
            )
            .await
            .expect("create")
            .id;
        let setup = Self {
            login: engine.lease_claim(),
            root,
            engine,
            db,
            connection,
        };
        setup.map(SecretKind::Password).await;
        setup
    }

    /// Installs the same source once more as `version`.
    pub(super) async fn install(&self, version: &str) {
        let first = std::fs::read(self.root.path().join("vault.rcplug")).expect("the package");
        let named = format!("\nversion = \"{version}\"\n");
        let bytes = repackaged(&first, &signing_key(9), |manifest| {
            manifest.replace("\nversion = \"1.0.0\"\n", &named)
        });
        let package = self.root.path().join(format!("vault-{version}.rcplug"));
        std::fs::write(&package, &bytes).expect("write");
        let install = Command::InstallPlugin {
            path: package.display().to_string(),
            fingerprint: None,
            digest: rc_plugin_host::sha256_hex(&bytes),
        };
        self.engine.dispatch(install).await.expect("installed");
    }

    /// A source that lends `value` with [`ACCOUNT`], set up and approved.
    pub(super) async fn lending(value: &str, kind: ConnectionKind, port: u16) -> Self {
        let setup = Self::new(&account_bed(value), LENDING, kind, port).await;
        setup.save(ADDRESS, true, TOKEN).await.expect("approved");
        setup
    }

    pub(super) async fn map(&self, kind: SecretKind) {
        self.engine
            .dispatch(Command::MapSecretSource(SecretSourceRef {
                connection_id: self.connection,
                kind,
                source: SOURCE.to_owned(),
                entry_id: "acct-17".to_owned(),
                entry_label: "db01".to_owned(),
            }))
            .await
            .expect("mapped");
    }

    pub(super) async fn save(
        &self,
        address: &str,
        approved: bool,
        token: &str,
    ) -> Result<SourceAccess, EngineError> {
        let request = SourceAccessRequest {
            source: SOURCE.to_owned(),
            plugin_key: public_key_base64(&signing_key(9)),
            address: address.to_owned(),
            approved,
            secrets: vec![InventorySecret {
                slot: "token".to_owned(),
                value: SecretParam::from(token),
            }],
        };
        self.engine
            .dispatch(Command::SaveSourceAccess(request))
            .await
            .map(access)
    }

    pub(super) async fn access(&self) -> SourceAccess {
        let source = SOURCE.to_owned();
        let read = self.engine.dispatch(Command::GetSourceAccess { source });
        access(read.await.expect("the window reads it"))
    }

    /// A connect's read of the password, the person's (`announce`) or an agent's.
    pub(super) async fn secret(&self, announce: bool) -> Result<String, EngineError> {
        let secret = SecretRef {
            connection: self.connection,
            kind: SecretKind::Password,
        };
        self.engine
            .secret_for(secret, announce, &self.login)
            .await
            .map(|value| value.expect("a value").expose_secret().to_owned())
    }

    /// What MCP reads of the sources, as JSON.
    pub(super) async fn seen_by_mcp(&self) -> String {
        let listed = self
            .engine
            .dispatch_mcp(Command::ListSecretSources {
                connection_id: Some(self.connection),
            })
            .await
            .expect("a read");
        serde_json::to_string(&listed).expect("json")
    }

    pub(super) async fn trust(&self, port: u16) {
        let offered = OfferedKey::from_public_key(host_key_a().public_key()).expect("a key");
        trust::trust(&self.db, "127.0.0.1", port, offered)
            .await
            .expect("trusted");
    }

    pub(super) async fn connect(&self) -> Result<Outcome, EngineError> {
        self.engine
            .dispatch(Command::ConnectSession {
                id: self.connection,
            })
            .await
    }

    /// How often the source was asked `operation`.
    pub(super) fn calls(&self, operation: &str) -> usize {
        self.engine
            .plugin_execution_log()
            .expect("an execution log")
            .records(ID)
            .iter()
            .filter(|record| record.operation == operation)
            .count()
    }

    pub(super) fn held(&self) -> usize {
        self.engine.inner.remotes.leases.held_by(self.connection)
    }

    /// Whether `text` is in the database, its journal included.
    pub(super) fn stored(&self, text: &str) -> bool {
        ["rcommander.db", "rcommander.db-wal"].iter().any(|name| {
            std::fs::read(self.root.path().join(name)).is_ok_and(|bytes| {
                bytes
                    .windows(text.len())
                    .any(|window| window == text.as_bytes())
            })
        })
    }
}

fn access(outcome: Outcome) -> SourceAccess {
    let Outcome::SecretSources(outcome) = outcome else {
        panic!("a source, got {outcome:?}");
    };
    match *outcome {
        SecretSourcesOutcome::Access(access) => access,
        other => panic!("an access, got {other:?}"),
    }
}

/// `checkout-for` lending `value` with [`ACCOUNT`].
pub(super) fn account_bed(value: &str) -> SecretsBed {
    let mut bed = SecretsBed::new();
    let [id, value, user] = [LEASE_ID, value, ACCOUNT].map(|text| bed.data(text.as_bytes()));
    bed.body(Export::CheckoutFor, ok_grant(id, value, Some(user), None))
}

/// `get` answering what `GET /v1/secret` with `Authorization: Bearer {{secret:token}}` answers.
pub(super) fn asking_bed() -> SecretsBed {
    let mut bed = SecretsBed::new();
    let method = bed.data(b"GET");
    let url = bed.data(b"/v1/secret");
    let name = bed.data(b"Authorization");
    let value = bed.data(b"Bearer {{secret:token}}");
    let headers = bed.data(&testbed::list_bytes(&[name, value]));
    bed.body(Export::Get, get_with_headers(method, url, (headers.0, 1)))
}

/// A vault on a free port of this machine that hands out `from-the-vault`; the requests it saw.
pub(super) async fn vault() -> (String, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (sender, seen) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = vec![0_u8; 4096];
            let read = stream.read(&mut request).await.unwrap_or(0);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\nfrom-the-vault")
                .await;
            let _ = sender.send(String::from_utf8_lossy(&request[..read]).into_owned());
        }
    });
    (format!("http://127.0.0.1:{port}/"), seen)
}

pub(super) fn drain(events: &mut broadcast::Receiver<EngineEvent>) -> Vec<EngineEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}
