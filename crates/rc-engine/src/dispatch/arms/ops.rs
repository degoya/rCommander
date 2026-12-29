//! `Engine::dispatch` for the `ops` group (`registry/ops.rs`).

/// The `ops` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::OpsAnswer {
                job,
                question,
                answer,
            } => {
                let ops = &$self.inner.ops;
                Ok(Outcome::job(ops.answer_question(job, question, answer)?))
            }
            Command::OpsCancel { job } => Ok(Outcome::job($self.inner.ops.cancel(job)?)),
            Command::OpsCopy(crate::TransferRequest {
                panel,
                sources,
                target,
                options,
                rename_mask,
            }) => {
                let target = (target.as_deref(), rename_mask.as_deref());
                on_heap(|| $self.ops_transfer(panel, &sources, target, options, false)).await
            }
            Command::OpsDelete(crate::DeleteRequest {
                panel,
                sources,
                mode,
                on_error,
                queue,
                delete_last_copies,
            }) => {
                on_heap(|| {
                    $self.ops_delete(
                        panel,
                        &sources,
                        (mode, on_error),
                        queue,
                        delete_last_copies,
                    )
                })
                .await
            }
            Command::OpsList { job } => $self.ops_list(job),
            Command::OpsMkdir { panel, path } => on_heap(|| $self.ops_mkdir(panel, &path)).await,
            Command::OpsMove(crate::TransferRequest {
                panel,
                sources,
                target,
                options,
                rename_mask,
            }) => {
                let target = (target.as_deref(), rename_mask.as_deref());
                on_heap(|| $self.ops_transfer(panel, &sources, target, options, true)).await
            }
            Command::OpsPause { job } => Ok(Outcome::job($self.inner.ops.pause(job)?)),
            Command::OpsResume { job } => Ok(Outcome::job($self.inner.ops.resume(job)?)),
        } }
    };
}
pub(crate) use arms;
