//! The connection kind (RC-130-09): a tree of files on the server of a connection the person set
//! up. The component is compiled once ([`ConnectionPlugin`]); [`ConnectionPlugin::connect`] adds one
//! connection's form fields, address and secrets and answers a [`FilesystemPlugin`], so whoever
//! works on a plugin's tree works on a connection's the same way.
//!
//! The plugin reads the form's own fields (`connection.field`) and never a secret: the host signs
//! with it or fills it into a `{{secret:<slot>}}` marker, on requests to the entered address alone
//! (`http.rs`).

use std::sync::Arc;

use rc_plugin_types::{Failure, FailureKind};
use secrecy::SecretString;
use url::Url;
use wasmtime::component::Linker;

use super::{
    FilesystemOptions, FilesystemPlugin,
    link::link_tree,
    tree::{Kind, Tree},
};
use crate::{
    PluginIdentity,
    bindings::{rcommander::plugin::types, secrets_world::rcommander::plugin::http},
    failure::{self, codes},
    http::{HttpGrant, loopback_port},
    link::link_http,
    manifest::{PluginManifest, PluginType, Sign, secret_slots, sign},
    runtime::{PluginStoreState, http_granted, settings_granted, versioned},
};

/// One connection as the person set it up and approved it.
#[derive(Clone, Debug, Default)]
pub struct ConnectionOptions {
    /// The entered address: every request goes to its scheme, host and port. `None` (a conformance
    /// run, an address not approved) denies every request.
    pub address: Option<String>,
    /// What was entered in the form's fields; one the manifest does not name is dropped.
    pub fields: Vec<(String, String)>,
    /// The values stored for the manifest's `secrets` slots; one it does not name is dropped.
    pub secrets: Vec<(String, SecretString)>,
    /// Loopback ports no plugin reaches whatever was entered: rCommander's MCP port.
    pub refused_ports: Vec<u16>,
    /// The TLS of an HTTPS address, as [`crate::InventoryOptions::tls`].
    pub tls: Option<rustls::ClientConfig>,
}

/// What a store of one connection is given beside the tree.
#[derive(Clone)]
pub(super) struct Access {
    /// The form's fields that hold something, by key.
    fields: Arc<[(String, String)]>,
    http: Option<HttpGrant>,
}

impl Access {
    pub(super) fn prepare(&self, state: &mut PluginStoreState) {
        state.connection = Arc::clone(&self.fields);
        state.http.clone_from(&self.http);
    }
}

/// A connection plugin compiled and linked, ready to be given connections.
pub struct ConnectionPlugin {
    tree: Arc<Tree>,
    field_keys: Vec<String>,
    slots: Vec<String>,
    sign: Option<Sign>,
    max_response_bytes: u64,
}

impl ConnectionPlugin {
    /// Compiles a verified package's component against the connection world.
    ///
    /// # Errors
    ///
    /// As [`FilesystemPlugin::new`].
    pub fn new(
        manifest: &PluginManifest,
        component: &[u8],
        options: FilesystemOptions,
    ) -> Result<Self, Failure> {
        let kind = Kind {
            plugin_type: PluginType::Connection,
            name: "connection",
            link,
        };
        let tree = Arc::new(Tree::new(manifest, component, options, &kind)?);
        let invalid = |_| failure::coded(FailureKind::BadData, codes::PLUGIN_INVALID);
        Ok(Self {
            tree,
            field_keys: manifest
                .connection
                .iter()
                .flat_map(|form| &form.fields)
                .map(|field| field.key.clone())
                .collect(),
            slots: secret_slots(manifest).map_err(invalid)?,
            sign: sign(manifest).map_err(invalid)?,
            max_response_bytes: manifest.limits.max_response_bytes,
        })
    }

    #[must_use]
    pub fn identity(&self) -> &PluginIdentity {
        &self.tree.calls.identity
    }

    /// The tree of one connection. Nothing is sent yet, and nothing of `options` can be changed in
    /// it afterwards: an edited connection is connected again.
    ///
    /// # Errors
    ///
    /// `plugin_http_denied` for an address that is neither HTTPS nor plain HTTP to the loopback, or
    /// that is a refused port; `plugin_secret_missing` and `plugin_sign_region` when the host cannot
    /// sign with what is stored.
    pub fn connect(&self, options: ConnectionOptions) -> Result<FilesystemPlugin, Failure> {
        let fields: Vec<(String, String)> = options
            .fields
            .into_iter()
            .filter(|(key, value)| self.field_keys.contains(key) && !value.is_empty())
            .collect();
        let secrets = options
            .secrets
            .into_iter()
            .filter(|(slot, _)| self.slots.contains(slot))
            .collect();
        let http = options
            .address
            .map(|address| {
                self.grant(
                    &address,
                    &fields,
                    secrets,
                    &options.refused_ports,
                    options.tls,
                )
            })
            .transpose()?;
        Ok(FilesystemPlugin {
            tree: Arc::clone(&self.tree),
            access: Some(Access {
                fields: Arc::from(fields),
                http,
            }),
        })
    }

    fn grant(
        &self,
        address: &str,
        fields: &[(String, String)],
        secrets: Vec<(String, SecretString)>,
        refused_ports: &[u16],
        tls: Option<rustls::ClientConfig>,
    ) -> Result<HttpGrant, Failure> {
        let denied = || failure::coded(FailureKind::AccessDenied, codes::PLUGIN_HTTP_DENIED);
        let address = Url::parse(address).map_err(|_| denied())?;
        if loopback_port(&address).is_some_and(|port| refused_ports.contains(&port)) {
            return Err(denied());
        }
        let sign = self.sign.as_ref().map(|sign| {
            let region = fields
                .iter()
                .find(|(key, _)| *key == sign.region)
                .map_or("", |(_, value)| value.as_str());
            (sign, region)
        });
        HttpGrant::connection(
            &address,
            secrets,
            sign,
            tls,
            self.max_response_bytes,
            self.tree.calls.sandbox.timeout(),
        )
    }
}

type Sent = (Result<http::HttpResponse, types::Failure>,);
type Headers = Vec<(String, String)>;

/// A tree of files with `connection`, and `http` with `http-streams` when granted.
fn link(linker: &mut Linker<PluginStoreState>, manifest: &PluginManifest) -> wasmtime::Result<()> {
    let version = &manifest.api_version;
    link_tree(linker, version, settings_granted(manifest))?;
    linker
        .instance(&versioned("rcommander:plugin/connection", version))?
        .func_wrap_async::<(String,), (Option<String>,), _>("field", |store, (name,)| {
            let value = store
                .data()
                .connection
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone());
            Box::new(async move { Ok((value,)) })
        })?;
    if !http_granted(manifest) {
        return Ok(());
    }
    link_http(linker, version)?;
    let mut streams = linker.instance(&versioned("rcommander:plugin/http-streams", version))?;
    streams.func_wrap_async::<(String, String, Headers, u32, u64, u64), Sent, _>(
        "send",
        |mut store, (method, url, headers, body, offset, length)| {
            Box::new(async move {
                let state = store.data_mut();
                Ok((state
                    .http_send(method, url, headers, body, offset, length)
                    .await,))
            })
        },
    )?;
    streams.func_wrap_async::<(String, Headers, u32, u64), Sent, _>(
        "receive",
        |mut store, (url, headers, out, length)| {
            Box::new(async move {
                Ok((store
                    .data_mut()
                    .http_receive(url, headers, out, length)
                    .await,))
            })
        },
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
