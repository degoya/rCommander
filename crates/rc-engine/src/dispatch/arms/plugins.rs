//! `Engine::dispatch` for the `plugins` group (`registry/plugins.rs`).

/// The `plugins` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::AnswerPluginQuestion { question, answer } => {
                $self.answer_plugin_question(question, answer)
            }
            Command::DisablePlugin { id } => on_heap(|| $self.enable_plugin(&id, false)).await,
            Command::EnablePlugin { id } => on_heap(|| $self.enable_plugin(&id, true)).await,
            Command::InstallPlugin {
                path,
                fingerprint,
                digest,
            } => {
                on_heap(|| $self.install_plugin(&path, fingerprint.as_deref(), &digest)).await
            }
            Command::ListPlugins { id } => on_heap(|| $self.list_plugins(id.as_deref())).await,
            Command::PreviewPlugin { path } => on_heap(|| $self.preview_plugin(&path)).await,
            Command::RemovePlugin { id, version } => {
                on_heap(|| $self.remove_plugin_version(&id, &version)).await
            }
            Command::RemoveOldPlugins { versions } => {
                on_heap(|| $self.remove_old_plugin_versions(versions.as_deref())).await
            }
            Command::ResumePlugin { id } => on_heap(|| $self.resume_plugin(&id)).await,
            Command::RevokePluginDigest {
                id,
                version,
                reason,
            } => {
                on_heap(|| $self.revoke_plugin_digest(&id, &version, reason.as_deref())).await
            }
            Command::RevokePluginKey { fingerprint } => {
                on_heap(|| $self.revoke_plugin_key(&fingerprint)).await
            }
            Command::RollbackPlugin { id } => on_heap(|| $self.rollback_plugin(&id)).await,
        } }
    };
}
pub(crate) use arms;
