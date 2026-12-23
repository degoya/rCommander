//! The parts of a multi-rename rule as the tools take them: the case and the search.

use rc_engine::{CaseMode, SearchReplace};
use rmcp::schemars;
use serde::Deserialize;

/// The case of the whole new name, as tools name it.
#[derive(Debug, Clone, Copy, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaseArg {
    /// As the masks rendered it.
    #[default]
    Unchanged,
    Lower,
    Upper,
    /// First character upper case, the rest lower case.
    FirstUpper,
    /// First character of every word upper case.
    WordsUpper,
    /// As words_upper, but English title words (a, an, the, of, ...) lower case inside.
    Title,
}

impl From<CaseArg> for CaseMode {
    fn from(case: CaseArg) -> Self {
        match case {
            CaseArg::Unchanged => Self::Unchanged,
            CaseArg::Lower => Self::Lower,
            CaseArg::Upper => Self::Upper,
            CaseArg::FirstUpper => Self::FirstUpper,
            CaseArg::WordsUpper => Self::WordsUpper,
            CaseArg::Title => Self::Title,
        }
    }
}

/// Search and replace after the masks and the case.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(default)]
pub(crate) struct SearchArg {
    /// What to look for. Plain text takes several terms separated by | (ae|oe), and the
    /// wildcards * (any characters) and ? (one character).
    pub find: String,
    /// What to put in its place: per term separated by | (a|o), or one text for all; with one
    /// plain term the n-th * or ? inserts what the n-th wildcard of find matched; with regex $1,
    /// ${name} insert groups and $$ is a literal $.
    pub replace: String,
    /// find is a regular expression (Rust regex syntax).
    pub regex: bool,
    /// Upper and lower case differ.
    pub case_sensitive: bool,
    /// Only the first occurrence.
    pub first_only: bool,
    /// Search in the name with its extension, not only in the name.
    pub include_extension: bool,
    /// When find matches, the whole name becomes replace.
    pub substitute: bool,
}

impl From<SearchArg> for SearchReplace {
    fn from(search: SearchArg) -> Self {
        Self {
            find: search.find,
            replace: search.replace,
            regex: search.regex,
            case_sensitive: search.case_sensitive,
            first_only: search.first_only,
            include_extension: search.include_extension,
            substitute: search.substitute,
        }
    }
}
