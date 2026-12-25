//! The samples of the commands for files as root (RC-120-78) and for a key sign-in (RC-130-82);
//! `registry_samples_more.rs` is full.

use crate::{Command, ConnectionId};

pub(super) fn root() -> Vec<Command> {
    vec![
        Command::KeySetup {
            id: ConnectionId(1),
        },
        Command::KeySetupAnswer {
            question: 1,
            accept: true,
        },
        Command::GetRootFiles {
            id: ConnectionId(1),
        },
        Command::SetRootFiles {
            id: ConnectionId(1),
            files: crate::RootFiles::default(),
        },
        Command::PanelRootFiles {
            panel: None,
            root: Some(true),
            folder: Some("/root".into()),
            remember: false,
        },
    ]
}
