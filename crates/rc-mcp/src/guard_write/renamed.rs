//! A folder renamed into a protected place's name (RC-120-89).

use std::path::Path;

use rc_engine::{VfsPath, shown_path};
use rmcp::model::CallToolResult;

use super::{
    WriteGuard, is_local,
    links::{Links, Walk, refusal_unjudged},
    places::in_a_chain,
    trees::real_path,
};
use crate::answer::error_result;

impl WriteGuard {
    /// [`WriteGuard::refuse_renamed_as`] for every pair of a name in `dir` and its new one.
    pub(crate) async fn refuse_renamed(
        &self,
        dir: &VfsPath,
        pairs: &[(&str, &str)],
    ) -> Option<CallToolResult> {
        for &(from, to) in pairs {
            if let Some(refusal) = self.refuse_renamed_as(dir, from, to).await {
                return Some(refusal);
            }
        }
        None
    }

    /// The refusal of renaming the local folder `from` in `dir` to `to` when an entry below it
    /// would be protected under the new name and is not under the old one: a prepared `.git2`
    /// with `hooks/` renamed to `.git`. What is protected under both names stays where it is
    /// for whoever runs it: a folder with a Git repository in it is renamed like any other
    /// (RC-110-19). The tree is read only when `to` is a name of one of the protected chains;
    /// any other name protects nothing below it that was not protected before. Links, `from`
    /// itself among them, stay links and are judged as such (`links.rs`).
    async fn refuse_renamed_as(
        &self,
        dir: &VfsPath,
        from: &str,
        to: &str,
    ) -> Option<CallToolResult> {
        let (old, new) = (dir.join(from), dir.join(to));
        if !is_local(&old)
            || crate::guard::on_another_machine(&old.path)
            || !in_a_chain(Path::new(to))
        {
            return None;
        }
        // As written, and in the folder as it really is.
        let mut names = vec![(old.path.clone(), new.path.clone())];
        if let Some(real) = real_path(dir).await {
            names.push((real.join(from), real.join(to)));
        }
        let tree = Walk::new(self, &new, Links::Kept).await.of(&old.path).await;
        if let Some(rel) = &tree.unjudged {
            return Some(refusal_unjudged(&old, rel));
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
