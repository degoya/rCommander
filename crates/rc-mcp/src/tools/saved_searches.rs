//! The `searches_*` tools (RC-130-75): the saved searches of the find-files window, and what
//! `files_search` and `files_find_duplicates` make of one named in `saved`.
//!
//! A saved search is no way around a check. [`expand_saved`] runs in the gate before anything
//! judges the call: it puts the conditions and the start folders in place of the name, so the
//! network share check, the panels' folders, the read guard, a server's grants, the question
//! shown to the person, its code and the audit log all see the search as if the agent had
//! written it out. A tool that still finds a name in its arguments refuses it
//! ([`refuse_unexpanded`]): nothing resolves one later.

use rc_engine::{
    Command, Engine,
    search::{DuplicateQuery, SavedSearch},
};
use rmcp::{
    handler::server::wrapper::Parameters,
    model::{CallToolResult, JsonObject},
    schemars, tool, tool_router,
};
use serde::Deserialize;
use serde_json::Value;

use super::files_search::SearchParams;
use crate::{
    RcMcpServer,
    answer::{ToolResult, error_result, refused},
    confirm::CODE_ARGUMENT,
};

/// The search tools that take a saved search by its name.
const SEARCH: &str = "files_search";
const DUPLICATES: &str = "files_find_duplicates";

/// The argument that names one.
const SAVED: &str = "saved";

/// What may stand beside it: where to search, and the paging.
const BESIDE: &[&str] = &[SAVED, "panel", "paths", "limit", "cursor", CODE_ARGUMENT];

/// What makes two files duplicates; beside a saved search that does not say so itself.
const CRITERIA: &[&str] = &["same_name", "same_size", "same_contents"];

/// Puts the saved search a call names in place of its name; a call that names none stays as it
/// is.
///
/// # Errors
///
/// The refusal: no such search, a condition beside it, or a search of the other tool.
pub(crate) async fn expand_saved(
    engine: &Engine,
    tool: &str,
    arguments: &mut Option<JsonObject>,
) -> Result<(), CallToolResult> {
    if tool != SEARCH && tool != DUPLICATES {
        return Ok(());
    }
    let Some(given) = arguments.as_mut() else {
        return Ok(());
    };
    let name = match given.get(SAVED) {
        Some(Value::String(name)) => name.clone(),
        // Not a name: none, or what the schema refused already.
        _ => return Ok(()),
    };
    let search = engine
        .saved_search(&name)
        .await
        .map_err(|error| refused(&error))?;
    *given = expanded(tool, given, &search)?;
    Ok(())
}

/// The arguments of a call of `tool` that says everything `search` holds; `given` are the ones
/// that named it.
fn expanded(
    tool: &str,
    given: &JsonObject,
    search: &SavedSearch,
) -> Result<JsonObject, CallToolResult> {
    let query = search.resolved().map_err(|error| refused(&error.into()))?;
    let own_criteria = tool == DUPLICATES && query.duplicates.is_none();
    if tool == SEARCH && query.duplicates.is_some() {
        return Err(invalid(
            "the saved search finds duplicate files: run it with files_find_duplicates",
        ));
    }
    for (key, value) in given {
        let fits = value.is_null()
            || BESIDE.contains(&key.as_str())
            || (own_criteria && CRITERIA.contains(&key.as_str()));
        if !fits {
            return Err(invalid(&format!(
                "`{key}` cannot be given with saved: the saved search has its own conditions"
            )));
        }
    }
    let duplicates = query.duplicates;
    let Ok(Value::Object(mut whole)) = serde_json::to_value(&query) else {
        return Err(invalid("the saved search cannot be read"));
    };
    let filters = whole.remove("filters");
    let field = whole.remove("field");
    whole.remove("duplicates");
    // Off is what a switch left out means; the attributes in the filters are no switches.
    whole.retain(|_, value| *value != Value::Bool(false));
    if let Some(Value::Object(filters)) = filters {
        whole.extend(filters);
    }
    if let Some(field) = field {
        whole.insert("plugin_field".to_owned(), field);
    }
    if let Some(DuplicateQuery {
        name,
        size,
        content,
    }) = duplicates
    {
        for (key, on) in CRITERIA.iter().zip([name, size, content]) {
            whole.insert((*key).to_owned(), Value::Bool(on));
        }
    }
    if !search.paths.is_empty() {
        whole.insert("paths".to_owned(), search.paths.clone().into());
    }
    for (key, value) in given {
        // An empty list of start folders is none given, as everywhere.
        let empty = value.as_array().is_some_and(Vec::is_empty);
        if key != SAVED && !value.is_null() && !empty {
            whole.insert(key.clone(), value.clone());
        }
    }
    whole.retain(|_, value| !value.is_null());
    Ok(whole)
}

fn invalid(message: &str) -> CallToolResult {
    error_result("invalid_params", &format!("{message}; nothing was done"))
}

/// The refusal of a search whose saved search nothing expanded: the checks before the tool
/// judged a call without its conditions and start folders.
pub(crate) fn refuse_unexpanded(params: &SearchParams) -> Option<CallToolResult> {
    params
        .saved
        .is_some()
        .then(|| invalid("a saved search is not taken here"))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct SaveSearchParams {
    /// The name to save it under, at most 64 characters; case does not count.
    pub save_as: String,
    /// Replace a saved search of that name (asks first); without it such a name is refused.
    #[serde(default)]
    pub replace: bool,
    /// The search finds duplicates of the same name.
    #[serde(default)]
    pub same_name: bool,
    /// The search finds duplicates of the same size.
    #[serde(default)]
    pub same_size: bool,
    /// The search finds duplicates of the same contents.
    #[serde(default)]
    pub same_contents: bool,
    /// The conditions and start folders, as `files_search` takes them.
    #[serde(flatten)]
    pub search: SearchParams,
}

impl SaveSearchParams {
    /// The command of the call, for the tool and for the gate, which judges `replace` by it.
    pub(super) fn command(self) -> Result<Command, CallToolResult> {
        let replace = self.replace;
        let search = self.into_saved()?;
        Ok(Command::SaveSearch { search, replace })
    }

    /// The search to save; the refusal of what belongs to one call and is not kept.
    fn into_saved(self) -> Result<SavedSearch, CallToolResult> {
        let search = self.search;
        for (given, key) in [
            (search.saved.is_some(), SAVED),
            (search.panel.is_some(), "panel"),
            (search.limit.is_some(), "limit"),
            (search.cursor.is_some(), "cursor"),
        ] {
            if given {
                return Err(invalid(&format!("`{key}` is not part of a saved search")));
            }
        }
        let duplicates =
            (self.same_name || self.same_size || self.same_contents).then_some(DuplicateQuery {
                name: self.same_name,
                size: self.same_size || !self.same_contents,
                content: self.same_contents,
            });
        let (_, paths, query) = search.into_query();
        Ok(SavedSearch {
            name: self.save_as,
            paths,
            query: rc_engine::SearchQuery {
                duplicates,
                ..query
            },
            ..SavedSearch::default()
        })
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct SavedSearchNameParams {
    pub name: String,
}

#[tool_router(router = saved_searches_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "The saved searches (the Saved searches tab of Find files), sorted by name: name, paths (start folders; left out: the panel's folder when it runs), query with every condition, modified_from and modified_to (days, local time), and everything (the window asks the Everything index; files_search never does). Run one with files_search and saved, one that finds duplicates with files_find_duplicates and saved."
    )]
    pub(crate) async fn searches_list(&self) -> ToolResult {
        self.run(Command::ListSavedSearches).await
    }

    #[tool(
        description = "Save a search under a name (save_as) with the conditions files_search takes; it is not run. paths are kept only when given: without them the search starts in the panel's folder each time. max_age_secs stays relative to the day it runs. With same_name, same_size or same_contents it finds duplicates. panel, limit, cursor and saved are not part of it. A name in use (ignoring case) is refused unless replace is set; a call with replace is destructive and answers with a question and a confirmation code first, as searches_delete does. At most 200 are kept, 16 KiB each. Answers the saved searches. Errors: saved_search_exists, saved_search_invalid, saved_searches_unreadable, invalid_search."
    )]
    pub(crate) async fn searches_save(
        &self,
        Parameters(params): Parameters<SaveSearchParams>,
    ) -> ToolResult {
        match params.command() {
            Ok(command) => self.run(command).await,
            Err(refusal) => Ok(refusal),
        }
    }

    #[tool(
        description = "Delete a saved search by its name. Destructive: the first call answers with a question and a confirmation code, as connections_delete does. Answers the saved searches. Errors: saved_search_not_found."
    )]
    pub(crate) async fn searches_delete(
        &self,
        Parameters(params): Parameters<SavedSearchNameParams>,
    ) -> ToolResult {
        self.run(Command::DeleteSavedSearch { name: params.name })
            .await
    }
}

#[cfg(test)]
#[path = "saved_searches_tests.rs"]
mod tests;
