use std::{io, time::Duration};

use super::until_released;

fn denied() -> io::Error {
    io::Error::from_raw_os_error(5)
}

#[test]
fn a_folder_released_in_time_is_moved() {
    let mut tries = 0;
    let moved = until_released(
        Duration::from_secs(60),
        |_| true,
        || {
            tries += 1;
            if tries < 3 { Err(denied()) } else { Ok(()) }
        },
    );
    moved.expect("moved at the third try");
    assert_eq!(tries, 3);
}

#[test]
fn a_folder_held_for_good_keeps_its_error() {
    let mut tries = 0;
    let moved = until_released(
        Duration::from_millis(120),
        |_| true,
        || {
            tries += 1;
            Err(denied())
        },
    );
    assert_eq!(moved.expect_err("held").raw_os_error(), Some(5));
    assert!(tries > 1, "tried again before giving up");
}

#[test]
fn any_other_error_is_the_answer_at_once() {
    let mut tries = 0;
    let moved = until_released(
        Duration::from_secs(60),
        |_| false,
        || {
            tries += 1;
            Err(denied())
        },
    );
    assert!(moved.is_err());
    assert_eq!(tries, 1);
}

/// The real thing: a file in the folder is open while it is to be moved, and closed soon after.
#[cfg(windows)]
#[test]
fn a_folder_with_an_open_file_waits_for_it() {
    let root = tempfile::tempdir().expect("tempdir");
    let (from, to) = (root.path().join("staging"), root.path().join("1.0.0"));
    std::fs::create_dir(&from).expect("folder");
    std::fs::write(from.join("component.wasm"), b"x").expect("file");
    let open = std::fs::File::open(from.join("component.wasm")).expect("open");
    let closing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(open);
    });
    super::rename_folder(&from, &to).expect("moved once the file was closed");
    closing.join().expect("closed");
    assert!(to.join("component.wasm").is_file());
}
