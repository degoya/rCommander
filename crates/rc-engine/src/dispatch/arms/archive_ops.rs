//! `Engine::dispatch` for the `archive_ops` group (`registry/archive_ops.rs`).

/// The `archive_ops` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ArchiveAdd {
                panel,
                sources,
                target,
                settings,
                options,
            } => {
                on_heap(|| {
                    $self.archive_add(panel, &sources, target.as_deref(), settings, options)
                })
                .await
            }
            Command::ArchiveDelete {
                panel,
                entries,
                options,
                delete_last_copies,
            } => {
                on_heap(|| $self.archive_delete(panel, &entries, options, delete_last_copies)).await
            }
            Command::ArchiveExtract {
                panel,
                archives,
                target,
                settings,
                options,
            } => {
                on_heap(|| {
                    $self.archive_extract(panel, &archives, target.as_deref(), settings, options)
                })
                .await
            }
            Command::ArchivePack {
                panel,
                sources,
                target,
                settings,
                options,
            } => {
                on_heap(|| {
                    $self.archive_pack(panel, &sources, target.as_deref(), settings, options)
                })
                .await
            }
            Command::ArchivePassword { job, password } => {
                $self.archive_password(job, password.as_ref())
            }
        } }
    };
}
pub(crate) use arms;
