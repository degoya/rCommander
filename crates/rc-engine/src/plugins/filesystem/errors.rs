//! A tree's failures as every other backend's, and its paths in the plugin's form.

use std::{
    io,
    path::{Component, Path, PathBuf},
};

use rc_plugin_api::filesystem::is_version_changed;
use rc_plugin_host::codes;
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::{VfsError, safe_listed_name};

use super::{
    super::{PLUGIN_FAILED, PLUGIN_FILE_CHANGED, PLUGIN_TREE_MISSING, failure_code, words::hosts},
    call::Refusal,
};

/// The plugin of a tree is gone: switched off, removed or replaced.
pub(super) fn gone() -> Failure {
    Failure::coded(FailureKind::Other, PLUGIN_TREE_MISSING)
}

/// What the plugin answered makes no sense.
pub(super) fn bad_output() -> Failure {
    Failure::coded(FailureKind::BadData, codes::PLUGIN_BAD_OUTPUT)
}

/// The file is not the one it was.
pub(super) fn changed() -> Failure {
    Failure::coded(FailureKind::Io, PLUGIN_FILE_CHANGED)
}

/// What a call for one version of a file failed with: [`changed`] for the contract's own code,
/// which means that nowhere else. What the plugin put beside it is left out.
pub(super) fn of_version(failure: Failure) -> Failure {
    if is_version_changed(&failure) {
        changed()
    } else {
        failure
    }
}

/// `refusal` as the panels, the jobs and MCP know failures: the kind decides what is done about it,
/// the host's codes keep their texts, and the plugin's own words go along where it has some. A
/// request that got no answer counts as a lost connection, which a job waits for, and so does a call
/// whose requests used up their time: the repetition after a silent one ends that way.
///
/// What the engine itself refused a connection for keeps its code: the vault is locked, a
/// certificate is the person's to judge.
///
/// "Not found" and "not supported" stay what they are, without the plugin's words: whoever looks,
/// renames or removes goes on by them. [`told_error`] is for the calls where they are the end.
pub(super) fn tree_error(refusal: &Refusal, path: &Path) -> VfsError {
    let failure = &refusal.failure;
    let path = path.to_path_buf();
    if let Some(code) = refusal.engine {
        return VfsError::Plugin {
            path,
            code,
            said: None,
        };
    }
    let code = failure.code().filter(|code| hosts(code));
    let said = refusal.said.clone();
    match (failure.kind, code) {
        (FailureKind::Cancelled, _) | (_, Some(codes::PLUGIN_CANCELLED)) => {
            VfsError::Cancelled { path }
        }
        (_, Some(code @ (codes::PLUGIN_HTTP_FAILED | codes::PLUGIN_HTTP_TIME_BUDGET))) => {
            VfsError::Io {
                path,
                source: io::Error::new(io::ErrorKind::NotConnected, code),
            }
        }
        (FailureKind::NotSupported, None | Some(codes::PLUGIN_FEATURE_MISSING)) => {
            VfsError::Unsupported {
                path,
                operation: "this operation of the plugin's file system",
            }
        }
        (_, Some(code)) => VfsError::Plugin {
            path,
            code: failure_code(Some(code)),
            said: None,
        },
        (FailureKind::NotFound, None) => VfsError::NotFound { path },
        (FailureKind::Exists, None) => VfsError::AlreadyExists { path },
        (FailureKind::AccessDenied | FailureKind::WrongPassword, None) if said.is_none() => {
            VfsError::PermissionDenied { path }
        }
        (FailureKind::AccessDenied | FailureKind::WrongPassword, None) => VfsError::Plugin {
            path,
            code: "permission_denied",
            said,
        },
        (_, None) => VfsError::Plugin {
            path,
            code: PLUGIN_FAILED,
            said,
        },
    }
}

/// [`tree_error`] for a listing, a file read or written and a change nobody has another way for:
/// the plugin's words go along with "not found" and "not supported" too, under the same code.
/// "Exists" stays: a file that is to be new asks about it.
pub(super) fn told_error(refusal: &Refusal, path: &Path) -> VfsError {
    let error = tree_error(refusal, path);
    match (error, &refusal.said) {
        (error @ (VfsError::NotFound { .. } | VfsError::Unsupported { .. }), Some(said)) => {
            VfsError::Plugin {
                code: error.code(),
                path: path.to_path_buf(),
                said: Some(said.clone()),
            }
        }
        (error, _) => error,
    }
}

/// `path` as the contract writes one: absolute, `/`-separated, only names a folder can hold.
///
/// # Errors
///
/// `invalid_path` for anything else; the plugin never sees it.
pub(super) fn wire_path(path: &Path) -> Result<String, VfsError> {
    let refused = |reason| VfsError::InvalidPath {
        path: path.to_path_buf(),
        reason,
    };
    if !path.has_root() {
        return Err(refused("not absolute"));
    }
    let mut wire = String::new();
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                let name = name.to_str().ok_or_else(|| refused("not Unicode"))?;
                if !safe_listed_name(name) {
                    return Err(refused("a name no folder can hold"));
                }
                wire.push('/');
                wire.push_str(name);
            }
            Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                return Err(refused("not a path in a plugin's tree"));
            }
        }
    }
    if wire.is_empty() {
        wire.push('/');
    }
    Ok(wire)
}

/// An I/O error a stream of `path` ends with; [`VfsError::from_io`] gives the failure back.
pub(super) fn stream_error(refusal: &Refusal, path: &Path) -> io::Error {
    told_error(refusal, path).into_io()
}

/// A refusal of a call the tree's features do not name.
pub(super) fn unsupported(path: &Path, operation: &'static str) -> VfsError {
    VfsError::Unsupported {
        path: PathBuf::from(path),
        operation,
    }
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
