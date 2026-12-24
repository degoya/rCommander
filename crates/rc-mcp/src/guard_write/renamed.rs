//! A folder renamed into a protected place's name (RC-120-89), judged when the call is made and
//! by its job right before each step ([`job_renames`]).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_db::Db;
use rc_engine::{RenameGuard, RenameVerdict, RenamedAs, VfsPath, shown_path};
use rmcp::model::CallToolResult;

use super::{
    WriteGuard, is_local,
    linked::refuse_as_git_file,
    links::{Links, Walk, refusal_unjudged},
    places::in_a_chain,
    trees::real_path,
};
use crate::{answer::error_result, guard::sensitive_tree};

impl WriteGuard {
    /// [`WriteGuard::refuse_renamed_as`] for every pair of a name in `dir` and its new one.
    pub(crate) async fn refuse_renamed(
        &self,
        dir: &VfsPath,
        pairs: &[(&str, &str)],
    ) -> Option<CallToolResult> {
        for &(from, to) in pairs {
            let step = RenamedAs {
                now: from,
                was: from,
                to,
            };
            if let Some(refusal) = self.refuse_renamed_as(dir, step).await {
                return Some(refusal);
            }
        }
        None
    }

    /// The refusal of renaming the local folder `now` in `dir`, called `was` first, to `to` when an entry below it
    /// would be protected under the new name and is not under the first one: a prepared `.git2`
    /// with `hooks/` renamed to `.git`. What is protected under both names stays where it is
    /// for whoever runs it: a folder with a Git repository in it is renamed like any other
    /// (RC-110-19). The tree is read only when `to` is a name of one of the protected chains;
    /// any other name protects nothing below it that was not protected before. Links, `now`
    /// itself among them, stay links and are judged as such (`links.rs`).
    async fn refuse_renamed_as(
        &self,
        dir: &VfsPath,
        RenamedAs { now, was, to }: RenamedAs<'_>,
    ) -> Option<CallToolResult> {
        let (at, old, new) = (dir.join(now), dir.join(was), dir.join(to));
        if let Some(refusal) = refuse_as_git_file(&at, &old, &new).await {
            return Some(refusal);
        }
        if !is_local(&old)
            || crate::guard::on_another_machine(&old.path)
            || !in_a_chain(Path::new(to))
        {
            return None;
        }
        // As written, and in the folder as it really is.
        let mut names = vec![(old.path.clone(), new.path.clone())];
        if let Some(real) = real_path(dir).await {
            names.push((real.join(was), real.join(to)));
        }
        let tree = Walk::new(self, &new, Links::Kept).await.of(&at.path).await;
        if let Some(rel) = &tree.unjudged {
            return Some(refusal_unjudged(&at, rel));
        }
        if let Some(refusal) = self.refuse_kept(&old, &new, &tree.kept).await {
            return Some(refusal);
        }
        for rel in tree.own.iter().chain(&tree.behind) {
            for (old_name, new_name) in &names {
                if let Some(reason) = self.judge(&new_name.join(rel))
                    && self.judge(&old_name.join(rel)).is_none()
                {
                    return Some(error_result(
                        "protected_target",
                        &format!(
                            "{} holds {}, which would become or lie in {reason} under the name \
                             {to}: MCP never renames it so. A person can do it in rCommander.",
                            shown_path(&old).display(),
                            rel.display()
                        ),
                    ));
                }
            }
        }
        None
    }
}

/// The write guard as the job of a multi-rename asks it.
struct JobRenames(WriteGuard);

impl RenameGuard for JobRenames {
    fn refuses<'a>(&'a self, dir: &'a VfsPath, step: RenamedAs<'a>) -> RenameVerdict<'a> {
        Box::pin(self.judge(dir, step))
    }
}

impl JobRenames {
    /// What the call is judged by (`tools/multi_rename.rs`), once more for this step.
    async fn judge(&self, dir: &VfsPath, step: RenamedAs<'_>) -> Option<&'static str> {
        for name in [step.now, step.to] {
            let at = dir.join(name);
            let real = real_path(&at).await;
            let sensitive = real.as_deref().and_then(sensitive_tree);
            if let Some(reason) = sensitive.or_else(|| sensitive_tree(&at.path)) {
                return Some(reason);
            }
            if let Some(reason) = self.0.refuses(&at).await {
                return Some(reason);
            }
            if self.0.refuse_renaming(&at).await.is_some() {
                return Some("a folder that holds a protected place");
            }
        }
        self.0
            .refuse_renamed_as(dir, step)
            .await
            .map(|_| "a folder whose content the new name would protect")
    }
}

/// The guard of the multi-renames MCP calls submit, asked right before each step (RC-120-40).
pub(crate) fn job_renames(db: &Db, program_dirs: &[PathBuf]) -> Arc<dyn RenameGuard> {
    Arc::new(JobRenames(WriteGuard::new(db, program_dirs)))
}
