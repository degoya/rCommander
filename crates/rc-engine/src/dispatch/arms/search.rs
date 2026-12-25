//! `Engine::dispatch` for the `search` group (`registry/search.rs`).

/// The `search` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::SearchFiles(crate::SearchRequest {
                panel,
                paths,
                query,
                limit,
                cursor,
            }) => {
                on_heap(|| {
                    $self.search_files(panel, &paths, &query, limit, cursor.as_deref())
                })
                .await
            }
            Command::BranchView {
                panel,
                selection,
                show,
            } => on_heap(|| $self.branch_view(panel, selection, show)).await,
            Command::FindDuplicates(crate::DuplicatesRequest {
                panel,
                paths,
                query,
                duplicates,
                limit,
                cursor,
            }) => {
                on_heap(|| {
                    $self.find_duplicates(panel, &paths, query, duplicates, limit, cursor.as_deref())
                })
                .await
            }
            Command::FeedPaths {
                panel,
                root,
                paths,
                groups,
                seen,
            } => {
                on_heap(|| $self.feed_paths(panel, root.as_deref(), &paths, &groups, &seen)).await
            }
            Command::SelectDuplicates { panel, spec } => $self.select_duplicates(panel, &spec),
            Command::FindFilesDialog { panel } => Ok($self.find_dialog(panel)),
            Command::ListSavedSearches => on_heap(|| $self.list_saved_searches()).await,
            Command::SaveSearch { search, replace } => {
                on_heap(|| $self.save_search(search, replace)).await
            }
            Command::DeleteSavedSearch { name } => {
                on_heap(|| $self.delete_saved_search(&name)).await
            }
        } }
    };
}
pub(crate) use arms;
