//! `Engine::dispatch` for the `properties` group (`registry/properties.rs`).

/// The `properties` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::CopyNames { panel, format } => {
                on_heap(|| $self.copy_names(panel, format)).await
            }
            Command::CreateLink {
                panel,
                target,
                link,
                kind,
            } => {
                on_heap(|| $self.create_link(panel, target.as_deref(), link.as_deref(), kind)).await
            }
            Command::DirSize { panel, paths } => on_heap(|| $self.dir_size(panel, &paths)).await,
            Command::GetProperties {
                panel,
                paths,
                count,
            } => on_heap(|| $self.properties(panel, &paths, count)).await,
            Command::SetFileAttributes {
                panel,
                paths,
                change,
                recursive,
                apply_to,
            } => {
                on_heap(|| {
                    $self.set_file_attributes(panel, &paths, change, recursive, apply_to)
                })
                .await
            }
            Command::SetComment {
                panel,
                path,
                comment,
            } => {
                on_heap(|| $self.set_comment(panel, path.as_deref(), comment.as_deref())).await
            }
            Command::DiskUsage {
                panel,
                path,
                depth,
                limit,
            } => on_heap(|| $self.disk_usage(panel, path.as_deref(), depth, limit)).await,
            Command::DiskUsageDialog { panel } => Ok($self.disk_usage_dialog(panel)),
            Command::CancelDirSizes { panel } => Ok($self.cancel_dir_sizes(panel)),
            Command::CountDirContent { panel } => Ok($self.count_dir_content(panel)),
            Command::SelectAndSize { panel } => Ok(on_heap(|| $self.select_and_size(panel)).await),
        } }
    };
}
pub(crate) use arms;
