use std::{fs, path::Path};

use rc_db::Db;
use rc_engine::{
    Command, Engine, ForwardsOutcome, Outcome, RemoteEditState, VfsPath,
    viewer::{ImageFormat, sniff},
};

use super::{
    ARCHIVE, BEHIND_JUMP, CONNECTIONS, FILES, FORWARDS, JUMP_HOST, THEME, add_connections,
    add_theme, claim, photos::PHOTOS, remote_edits, tar, write_tree,
};

#[test]
fn a_missing_or_empty_folder_is_claimed() {
    let temp = tempfile::tempdir().expect("temp dir");
    let missing = temp.path().join("demo").join("root");
    assert_eq!(claim(&missing).expect("made"), missing);
    assert!(missing.is_dir());
    assert_eq!(claim(&missing).expect("empty"), missing);
}

#[test]
fn a_folder_with_anything_in_it_a_file_or_a_relative_path_is_refused() {
    let temp = tempfile::tempdir().expect("temp dir");
    fs::write(temp.path().join("mine.txt"), b"the person's").expect("write");
    let error = claim(temp.path()).expect_err("not empty");
    assert!(error.to_string().contains("not empty"), "{error}");
    assert_eq!(
        fs::read(temp.path().join("mine.txt")).expect("kept"),
        b"the person's"
    );
    let file = temp.path().join("mine.txt");
    let error = claim(&file).expect_err("a file");
    assert!(error.to_string().contains("no folder"), "{error}");
    let error = claim(Path::new("demo")).expect_err("relative");
    assert!(error.to_string().contains("not absolute"), "{error}");
}

#[test]
fn the_tree_holds_every_file_and_the_archive() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_tree(temp.path()).expect("tree");
    for (name, text) in FILES {
        let read = fs::read_to_string(temp.path().join(name)).expect(name);
        assert_eq!(read, *text, "{name}");
    }
    let archive = fs::read(temp.path().join(ARCHIVE)).expect("archive");
    assert_eq!(archive.len() % 512, 0);
    assert!(archive.starts_with(b"website/"));
    // RC-100-89: the photos are pictures the thumbnails decode.
    for (name, _) in &PHOTOS {
        let photo = fs::read(temp.path().join(name)).expect(name);
        assert_eq!(
            sniff::sniff_image(&photo),
            Some(ImageFormat::Jpeg),
            "{name}"
        );
    }
}

#[test]
fn the_demo_names_nothing_real() {
    for (name, _) in FILES {
        assert!(!name.contains(".."), "{name}");
        assert!(!name.starts_with('/'), "{name}");
    }
    let hosts = CONNECTIONS
        .iter()
        .map(|(_, _, host, _)| *host)
        .chain([JUMP_HOST.1, BEHIND_JUMP.1]);
    for host in hosts {
        assert!(
            [".example.com", ".example.net", ".example.org"]
                .iter()
                .any(|domain| host.ends_with(domain)),
            "{host} is no example domain (RFC 2606)"
        );
    }
}

/// Reads a header's octal field.
fn octal(field: &[u8]) -> u64 {
    let text: String = field
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .map(|byte| char::from(*byte))
        .collect();
    u64::from_str_radix(&text, 8).expect("octal")
}

#[test]
fn the_tar_has_valid_headers_and_ends_with_two_empty_blocks() {
    let archive = tar(&[("a/one.txt", "hello"), ("two.txt", "")], 1_000);
    // A header and one data block, a header alone, two empty blocks.
    assert_eq!(archive.len(), 512 * 5);
    let header = &archive[..512];
    assert_eq!(&header[..9], b"a/one.txt");
    assert_eq!(octal(&header[124..136]), 5);
    assert_eq!(octal(&header[136..148]), 1_000);
    assert_eq!(header[156], b'0');
    assert_eq!(&header[257..263], b"ustar\0");
    let mut summed = header.to_vec();
    summed[148..156].fill(b' ');
    let sum: u64 = summed.iter().map(|byte| u64::from(*byte)).sum();
    assert_eq!(octal(&header[148..156]), sum);
    assert_eq!(&archive[512..517], b"hello");
    assert_eq!(&archive[1024..1031], b"two.txt");
    assert!(archive[1536..].iter().all(|byte| *byte == 0));
}

#[tokio::test]
async fn the_demo_connections_are_stored() {
    let temp = tempfile::tempdir().expect("temp dir");
    let engine = Engine::headless(VfsPath::local(temp.path()))
        .await
        .expect("engine");
    assert!(engine.attach_db(Db::open_in_memory().await.expect("db")));
    add_connections(&engine).await.expect("stored");
    let Ok(Outcome::ConnectionTree { tree }) = engine.dispatch(Command::ListConnections).await
    else {
        panic!("a tree");
    };
    let mut names: Vec<&str> = tree
        .connections
        .iter()
        .map(|connection| connection.name.as_str())
        .collect();
    names.sort_unstable();
    let mut wanted: Vec<&str> = CONNECTIONS
        .iter()
        .map(|(name, ..)| *name)
        .chain([JUMP_HOST.0, BEHIND_JUMP.0])
        .collect();
    wanted.sort_unstable();
    assert_eq!(names, wanted);
    // RC-110-03: the server behind the jump host is the last row, with its two forwards.
    let last = tree.connections.last().expect("connections");
    assert_eq!(last.name, BEHIND_JUMP.0);
    let jump = tree
        .connections
        .iter()
        .find(|connection| connection.name == JUMP_HOST.0)
        .expect("the jump host");
    assert_eq!(last.jump_id, Some(jump.id));
    let Ok(Outcome::Forwards(outcome)) = engine
        .dispatch(Command::ListForwards {
            connection_id: Some(last.id),
        })
        .await
    else {
        panic!("the forwards");
    };
    let ForwardsOutcome::Listed { forwards } = *outcome else {
        panic!("a list");
    };
    assert_eq!(forwards.len(), FORWARDS.len());
    assert!(forwards.iter().all(|forward| !forward.running));
}

/// RC-110-01: the list shows one change waiting and one uploaded, on the demo's web server.
#[test]
fn the_remote_edits_are_one_changed_and_one_uploaded() {
    let edits = remote_edits();
    assert_eq!(edits.len(), 2);
    assert!(edits.iter().all(|edit| edit.server == CONNECTIONS[0].0));
    assert!(matches!(edits[0].state, RemoteEditState::Changed));
    assert!(matches!(edits[1].state, RemoteEditState::Uploaded { .. }));
    assert_eq!(edits[1].name, "index.html");
    assert!(edits.iter().all(|edit| edit.question.is_none()));
}

/// RC-100-55: the run's database has an own dark theme beside the built-in ones, which the
/// `settings-themes` scene shows.
#[tokio::test]
async fn the_demo_theme_is_stored() {
    let temp = tempfile::tempdir().expect("temp dir");
    let engine = Engine::headless(VfsPath::local(temp.path()))
        .await
        .expect("engine");
    assert!(engine.attach_db(Db::open_in_memory().await.expect("db")));
    add_theme(&engine).await.expect("stored");
    let Ok(Outcome::Themes(outcome)) = engine.dispatch(Command::ListThemes {}).await else {
        panic!("the themes");
    };
    let own: Vec<_> = outcome
        .themes
        .iter()
        .filter(|theme| !theme.builtin)
        .collect();
    let [evening] = own.as_slice() else {
        panic!("one own theme: {own:?}");
    };
    assert_eq!(evening.name, THEME.0);
    assert_eq!(evening.mode, rc_engine::settings::themes::ThemeMode::Dark);
    assert!(outcome.themes.iter().any(|theme| theme.builtin));
}
