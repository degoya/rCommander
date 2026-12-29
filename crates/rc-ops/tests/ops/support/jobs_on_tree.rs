//! Jobs onto and out of a tree that tells versions apart (`versioned.rs`): the trees' features, the
//! jobs, and what a person answers.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use rc_ops::{
    Answer, Backend, ConflictChoice, ErrorPolicy, JobChange, JobKind, JobOptions, JobSnapshot,
    JobSpec, Question,
};
use rc_vfs::{BackendId, TreeFeatures, VfsPath};

use super::{
    Harness,
    versioned::{Files, Tree},
};

/// A tree whose files are renamed and continued, as a server's.
pub fn server_like() -> TreeFeatures {
    TreeFeatures {
        write: true,
        append: true,
        rename: true,
        rename_folders: true,
        mkdir: true,
        delete: true,
        ..TreeFeatures::default()
    }
}

/// One whose files appear whole, as object storage's.
pub fn whole() -> TreeFeatures {
    TreeFeatures {
        append: false,
        whole_writes: true,
        ..server_like()
    }
}

pub fn tree_id() -> BackendId {
    BackendId::Plugin {
        plugin: "test-drive".to_owned(),
        connection_id: None,
    }
}

pub fn in_tree(path: &str) -> VfsPath {
    VfsPath {
        backend: tree_id(),
        path: PathBuf::from(path),
    }
}

pub fn serve(harness: &Harness, features: TreeFeatures) -> Files {
    let files = Files::default();
    let tree = Tree {
        files: files.clone(),
        features,
    };
    harness
        .queue
        .register(tree_id(), Backend::new(Arc::new(tree)));
    files
}

pub fn moving(source: VfsPath, target: VfsPath) -> JobSpec {
    JobSpec {
        kind: JobKind::Move {
            sources: vec![source],
            target,
        },
        options: JobOptions {
            on_error: ErrorPolicy::Skip,
            ..JobOptions::default()
        },
    }
}

pub fn copying(source: VfsPath, target: VfsPath) -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![source],
            target,
        },
        options: JobOptions {
            on_error: ErrorPolicy::Skip,
            ..JobOptions::default()
        },
    }
}

pub fn codes(done: &JobSnapshot) -> Vec<&str> {
    done.failures.iter().map(|f| f.code.as_str()).collect()
}

/// Answers the first conflict with "overwrite", every later one with "skip"; how many there were.
pub fn overwrite_once(harness: &Harness) -> Arc<Mutex<usize>> {
    let asked = Arc::new(Mutex::new(0));
    let count = Arc::clone(&asked);
    harness.on_event(move |queue, event| {
        if let JobChange::Question {
            question: Question::Conflict { .. },
            ..
        } = &event.change
        {
            let mut asked = count.lock().expect("asked");
            *asked += 1;
            let choice = match *asked {
                1 => ConflictChoice::Overwrite,
                _ => ConflictChoice::Skip,
            };
            let answer = Answer::Conflict {
                choice,
                for_all: false,
            };
            queue.answer(event.job, answer).expect("answer");
        }
    });
    asked
}

/// One whose files are written in place, byte by byte.
pub fn in_place() -> TreeFeatures {
    TreeFeatures {
        append: false,
        rename: false,
        rename_folders: false,
        ..server_like()
    }
}

pub fn overwriting(spec: JobSpec, choice: ConflictChoice) -> JobSpec {
    JobSpec {
        options: JobOptions {
            on_conflict: Some(choice),
            ..spec.options
        },
        ..spec
    }
}
