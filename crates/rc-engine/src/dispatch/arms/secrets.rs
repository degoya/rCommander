//! `Engine::dispatch` for the `secrets` group (`registry/secrets.rs`).

/// The `secrets` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::SetCheckoutReason {
                connection_id,
                reason,
            } => on_heap(|| $self.set_checkout_reason(connection_id, &reason)).await,
            Command::ImportKey(crate::ImportKeyRequest {
                connection_id,
                path,
                passphrase,
            }) => {
                on_heap(|| $self.import_key(connection_id, &path, passphrase.as_ref())).await
            }
            Command::ProvidePassword(request) => on_heap(|| $self.provide_password(&request)).await,
            Command::GetSourceAccess { source } => on_heap(|| $self.source_access(&source)).await,
            Command::DeleteSourceAccess { source } => {
                on_heap(|| $self.delete_source_access(&source)).await
            }
            Command::SaveSourceAccess(request) => {
                on_heap(|| $self.save_source_access(request)).await
            }
            Command::MapSecretSource(reference) => {
                on_heap(|| $self.map_secret_source(reference)).await
            }
            Command::SearchSecretSource { source, query } => {
                on_heap(|| $self.search_secret_source(&source, &query)).await
            }
            Command::TestSecretSource { source } => on_heap(|| $self.test_source(&source)).await,
            Command::UnmapSecretSource {
                connection_id,
                kind,
            } => on_heap(|| $self.unmap_secret_source(connection_id, kind)).await,
            Command::ListSecretSources { connection_id } => {
                on_heap(|| $self.list_secret_sources(connection_id)).await
            }
        } }
    };
}
pub(crate) use arms;
