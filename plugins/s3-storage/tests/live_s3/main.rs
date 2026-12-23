//! The plugin against a real server (RC-130-10), which `scripts/live-servers/s3/run.sh` starts in
//! Docker. Every test works in a folder of its own in the one bucket.

mod host;

use host::{Curl, OUT, SRC, Server};
use rc_plugin_s3_storage::types::{EntryKind, Failure, FailureKind, Host, WriteMode};
use rc_plugin_s3_storage::{S3, VERSION_CHANGED, codes};

const MIB: usize = 1024 * 1024;

/// The storage and its host, or `None` without a server.
fn start(name: &str) -> Option<(S3, Curl)> {
    Some((S3::default(), Curl::new(Server::from_env()?, name)))
}

fn put(
    s3: &mut S3,
    curl: &mut Curl,
    path: &str,
    data: &[u8],
    mode: WriteMode,
) -> Result<(), Failure> {
    curl.source = data.to_vec();
    let host: &mut dyn Host = curl;
    s3.write(host, path, mode, SRC)
}

fn get(s3: &mut S3, curl: &mut Curl, path: &str, from: u64, length: Option<u64>) -> Vec<u8> {
    curl.sink.clear();
    let host: &mut dyn Host = curl;
    s3.read(host, path, from, length, OUT).expect(path);
    std::mem::take(&mut curl.sink)
}

/// Every name of the folder, over all pages, and how many pages there were.
fn names(s3: &mut S3, curl: &mut Curl, path: &str) -> (Vec<(String, EntryKind)>, usize) {
    let host: &mut dyn Host = curl;
    let (mut found, mut pages, mut cursor) = (Vec::new(), 0, None::<String>);
    loop {
        let page = s3.list(host, path, cursor.as_deref()).expect(path);
        pages += 1;
        found.extend(
            page.entries
                .into_iter()
                .map(|entry| (entry.name, entry.kind)),
        );
        cursor = page.next;
        if cursor.is_none() {
            return (found, pages);
        }
    }
}

/// `size` bytes that tell their place.
fn bytes(size: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(size + 8);
    let mut block = 0_u64;
    while data.len() < size {
        data.extend_from_slice(&block.to_le_bytes());
        block += 1;
    }
    data.truncate(size);
    data
}

#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn a_tree_with_odd_names() {
    let Some((mut s3, mut curl)) = start("tree") else {
        return;
    };
    let odd = [
        "a b+c.txt",
        "50%.txt",
        "x&y=z?#.txt",
        "\u{e4}\u{20ac}\u{1f600}.txt",
        "it's (1).txt",
    ];
    {
        let host: &mut dyn Host = &mut curl;
        s3.mkdir(host, "/tree").expect("made");
        s3.mkdir(host, "/tree/sub").expect("made");
    }
    for name in odd {
        let path = format!("/tree/{name}");
        put(
            &mut s3,
            &mut curl,
            &path,
            name.as_bytes(),
            WriteMode::CreateNew,
        )
        .expect(name);
        assert_eq!(get(&mut s3, &mut curl, &path, 0, None), name.as_bytes());
    }
    let (mut found, _) = names(&mut s3, &mut curl, "/tree");
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let mut wanted: Vec<_> = odd.map(|name| (name.to_owned(), EntryKind::File)).to_vec();
    wanted.push(("sub".to_owned(), EntryKind::Folder));
    wanted.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(found, wanted);

    let host: &mut dyn Host = &mut curl;
    let entry = s3.stat(host, "/tree/50%.txt").expect("there");
    assert_eq!((entry.size, entry.kind), (Some(7), EntryKind::File));
    assert!(entry.modified.is_some());
    let failure = s3.remove_dir(host, "/tree").expect_err("not empty");
    assert_eq!(failure.code(), Some(codes::NOT_EMPTY));
    s3.rename(host, "/tree/a b+c.txt", "/tree/sub/\u{fc} b+c.txt", false)
        .expect("renamed");
    // Not asked for by its name: curl signs a `+` in a query wrongly. The host's own signature has a
    // live test of its own (rc-plugin-host, `http/signed_live_tests.rs`).
    let (left, _) = names(&mut s3, &mut curl, "/tree");
    assert!(left.iter().all(|(name, _)| name != "a b+c.txt"), "{left:?}");
    let host: &mut dyn Host = &mut curl;
    s3.remove_file(host, "/tree/sub/\u{fc} b+c.txt")
        .expect("removed");
    for name in &odd[1..] {
        s3.remove_file(host, &format!("/tree/{name}")).expect(name);
    }
    s3.remove_dir(host, "/tree/sub").expect("removed");
    s3.remove_dir(host, "/tree").expect("removed");
    let failure = s3.stat(host, "/tree").expect_err("gone");
    assert_eq!(failure.kind, FailureKind::NotFound);
}

#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn a_listing_of_more_than_one_page() {
    let Some((mut s3, mut curl)) = start("pages") else {
        return;
    };
    for number in 0..1010 {
        let path = format!("/pages/{number:04}");
        put(&mut s3, &mut curl, &path, b"", WriteMode::Truncate).expect("written");
    }
    let (found, pages) = names(&mut s3, &mut curl, "/pages");
    assert_eq!(found.len(), 1010);
    assert_eq!(pages, 2);
    assert_eq!(found[1009].0, "1009");
}

#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn a_large_file_in_parts_and_from_any_position() {
    let Some((mut s3, mut curl)) = start("parts") else {
        return;
    };
    let data = bytes(33 * MIB + 5);
    put(
        &mut s3,
        &mut curl,
        "/parts/big",
        &data,
        WriteMode::CreateNew,
    )
    .expect("written");
    let parts = curl
        .requests
        .iter()
        .filter(|line| line.contains("partNumber="));
    assert_eq!(parts.count(), 3);
    assert!(get(&mut s3, &mut curl, "/parts/big", 0, None) == data);
    let from = 16 * MIB - 3;
    let read = get(&mut s3, &mut curl, "/parts/big", from as u64, Some(10));
    assert_eq!(read, &data[from..from + 10]);
    let end = get(
        &mut s3,
        &mut curl,
        "/parts/big",
        (data.len() - 4) as u64,
        Some(100),
    );
    assert_eq!(end, &data[data.len() - 4..]);

    // Another version in the middle of a reading.
    get(&mut s3, &mut curl, "/parts/big", 0, Some(10));
    put(
        &mut S3::default(),
        &mut curl,
        "/parts/big",
        b"short",
        WriteMode::Truncate,
    )
    .expect("written");
    let host: &mut dyn Host = &mut curl;
    let failure = s3
        .read(host, "/parts/big", 10, Some(10), OUT)
        .expect_err("another version");
    assert_eq!(failure.code(), Some(codes::CHANGED));
}

#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn a_stopped_upload_leaves_nothing() {
    let Some((mut s3, mut curl)) = start("stop") else {
        return;
    };
    // The begin and the first part.
    curl.stop_after = Some(2);
    let data = bytes(33 * MIB);
    let failure =
        put(&mut s3, &mut curl, "/stop/big", &data, WriteMode::Truncate).expect_err("stopped");
    assert_eq!(failure.kind, FailureKind::Cancelled);
    curl.stop_after = None;
    let url = format!("/{}?prefix=stop%2F&uploads=", curl.bucket);
    let open = curl.http("GET", &url, &[], &[]).expect("the uploads");
    assert_eq!(open.status, 200);
    let open = String::from_utf8(open.body).expect("XML");
    assert!(!open.contains("<UploadId>"), "{open}");
    let host: &mut dyn Host = &mut curl;
    let failure = s3.stat(host, "/stop/big").expect_err("no half file");
    assert_eq!(failure.kind, FailureKind::NotFound);
}

#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn something_new_replaces_nothing() {
    let Some((mut s3, mut curl)) = start("new") else {
        return;
    };
    put(&mut s3, &mut curl, "/new/a", b"first", WriteMode::CreateNew).expect("written");
    for data in [b"second".to_vec(), bytes(17 * MIB)] {
        let failure = put(&mut s3, &mut curl, "/new/a", &data, WriteMode::CreateNew)
            .expect_err("there already");
        assert_eq!(failure.kind, FailureKind::Exists);
    }
    put(&mut s3, &mut curl, "/new/b", b"other", WriteMode::CreateNew).expect("written");
    let host: &mut dyn Host = &mut curl;
    let failure = s3
        .rename(host, "/new/b", "/new/a", false)
        .expect_err("there already");
    assert_eq!(failure.kind, FailureKind::Exists);
    assert_eq!(get(&mut s3, &mut curl, "/new/a", 0, None), b"first");
    let host: &mut dyn Host = &mut curl;
    s3.rename(host, "/new/b", "/new/a", true).expect("replaced");
    assert_eq!(get(&mut s3, &mut curl, "/new/a", 0, None), b"other");
}

/// Files of the same size, written one right after another: only the version tells them apart.
#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn a_call_for_a_version_does_nothing_to_another() {
    let Some((mut s3, mut curl)) = start("version") else {
        return;
    };
    let path = "/version/a";
    for size in [8, 17 * MIB] {
        let (old, new) = (vec![1; size], vec![2; size]);
        put(&mut s3, &mut curl, path, &old, WriteMode::Truncate).expect("written");
        let asked = |s3: &mut S3, curl: &mut Curl| {
            let version = s3.stat_version(curl, path).expect("asked");
            version.expect("a strong ETag")
        };
        let first = asked(&mut s3, &mut curl);
        let last = size as u64 - 4;
        curl.sink.clear();
        s3.read_version(&mut curl, (path, &first), (last, 100), OUT)
            .expect("the end");
        assert_eq!(curl.sink, [1; 4]);
        s3.read_version(&mut curl, (path, &first), (size as u64, 1), OUT)
            .expect("nothing behind it");
        // Behind the end for one that never read it, which the server is asked.
        S3::default()
            .read_version(&mut curl, (path, &first), (size as u64, 1), OUT)
            .expect("nothing behind it");

        put(&mut s3, &mut curl, path, &new, WriteMode::Truncate).expect("replaced");
        put(&mut s3, &mut curl, "/version/b", b"b", WriteMode::Truncate).expect("written");
        curl.source = vec![3; size];
        let host: &mut dyn Host = &mut curl;
        for refused in [
            s3.read_version(host, (path, &first), (0, 4), OUT),
            // One that never read it: behind the end, too, it is asked for.
            S3::default().read_version(host, (path, &first), (size as u64, 1), OUT),
            s3.write_version(host, (path, &first), SRC),
            s3.rename_version(host, "/version/b", (path, &first)),
            s3.remove_version(host, (path, &first)),
        ] {
            let failure = refused.expect_err("another version");
            assert_eq!(failure.code(), Some(VERSION_CHANGED), "{size}");
        }
        assert!(get(&mut s3, &mut curl, path, 0, None) == new);

        let now = asked(&mut s3, &mut curl);
        curl.source = vec![3; size];
        s3.write_version(&mut curl, (path, &now), SRC)
            .expect("replaced");
        assert!(get(&mut s3, &mut curl, path, 0, None) == curl.source);
        let now = asked(&mut s3, &mut curl);
        s3.rename_version(&mut curl, "/version/b", (path, &now))
            .expect("replaced");
        assert_eq!(get(&mut s3, &mut curl, path, 0, None), b"b");
        let now = asked(&mut s3, &mut curl);
        s3.remove_version(&mut curl, (path, &now)).expect("removed");
        let failure = s3.stat_version(&mut curl, path).expect_err("gone");
        assert_eq!(failure.kind, FailureKind::NotFound);
    }
    // An empty file has a version too, and no bytes.
    put(&mut s3, &mut curl, path, b"", WriteMode::Truncate).expect("written");
    let empty = s3.stat_version(&mut curl, path).expect("asked");
    curl.sink.clear();
    s3.read_version(&mut curl, (path, &empty.expect("one")), (0, 100), OUT)
        .expect("read");
    assert!(curl.sink.is_empty());
}

/// Whether the server knows a condition is not the plugin's to rely on; this prints it for the
/// README's list of servers. Whatever it does, a condition it says it kept left the file alone, one
/// that is met goes through, and the plugin's own calls are safe either way.
#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn how_the_server_treats_a_condition() {
    let Some((mut s3, mut curl)) = start("condition") else {
        return;
    };
    put(
        &mut s3,
        &mut curl,
        "/condition/a",
        b"1",
        WriteMode::Truncate,
    )
    .expect("written");
    let url = format!("/{}/condition/a", curl.bucket);
    let condition = [("If-None-Match".to_owned(), "*".to_owned())];
    let answer = curl.http("PUT", &url, &condition, b"2").expect("an answer");
    println!("If-None-Match: * on an existing object: {}", answer.status);
    let path = "/condition/a";
    let kept = |s3: &mut S3, curl: &mut Curl, status: u16, before: &[u8]| {
        let known = [200, 204, 206, 400, 412, 501].contains(&status);
        assert!(known, "neither done nor refused: {status}");
        if status >= 300 {
            assert_eq!(get(s3, curl, path, 0, None), before, "refused, not done");
        }
    };
    kept(&mut s3, &mut curl, answer.status, b"1");
    let other = [("If-Match".to_owned(), "\"other\"".to_owned())];
    for method in ["GET", "PUT", "DELETE"] {
        put(&mut s3, &mut curl, path, b"1", WriteMode::Truncate).expect("written");
        let answer = curl.http(method, &url, &other, b"").expect("an answer");
        println!("If-Match of another version, {method}: {}", answer.status);
        kept(&mut s3, &mut curl, answer.status, b"1");

        put(&mut s3, &mut curl, path, b"1", WriteMode::Truncate).expect("written");
        let version = s3.stat_version(&mut curl, path).expect("asked");
        let met = [("If-Match".to_owned(), version.expect("a strong ETag"))];
        let answer = curl.http(method, &url, &met, b"").expect("an answer");
        println!("If-Match of this version, {method}: {}", answer.status);
        assert!((200..300).contains(&answer.status) || answer.status == 501);
    }
    // The plugin's own calls, for a version that is gone.
    put(&mut s3, &mut curl, path, b"1", WriteMode::Truncate).expect("written");
    curl.source = b"2".to_vec();
    let old = "\"other\"";
    let written = s3.write_version(&mut curl, (path, old), SRC);
    let removed = s3.remove_version(&mut curl, (path, old));
    for refused in [written, removed] {
        let failure = refused.expect_err("another version");
        assert_eq!(failure.code(), Some(VERSION_CHANGED));
    }
    assert_eq!(get(&mut s3, &mut curl, path, 0, None), b"1");
}

#[test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
fn what_is_wrong_is_named() {
    let Some((mut s3, mut curl)) = start("wrong") else {
        return;
    };
    let mut bucket = Curl::new(curl.server.clone(), "wrong-bucket");
    bucket.bucket = "rc-no-such-bucket".into();
    let host: &mut dyn Host = &mut bucket;
    let failure = s3.list(host, "/", None).expect_err("no bucket");
    println!("no such bucket: {failure:?}");
    assert!(matches!(
        failure.kind,
        FailureKind::NotFound | FailureKind::AccessDenied
    ));

    let mut key = Curl::new(curl.server.clone(), "wrong-key");
    key.server.secret = "0".repeat(64);
    let host: &mut dyn Host = &mut key;
    let failure = s3.list(host, "/", None).expect_err("a wrong key");
    println!("wrong key: {failure:?}");
    assert_eq!(failure.kind, FailureKind::AccessDenied);
    assert!(!format!("{failure:?}").contains(&key.server.key));

    let mut region = Curl::new(curl.server.clone(), "wrong-region");
    region.server.region = "us-east-1".into();
    let host: &mut dyn Host = &mut region;
    let failure = s3.list(host, "/", None).expect_err("a wrong region");
    println!("wrong region: {failure:?}");
    assert_eq!(failure.code(), Some(codes::WRONG_REGION));

    // Without a bucket in the form, the buckets of the key.
    let bucket = std::mem::take(&mut curl.bucket);
    let (found, _) = names(&mut s3, &mut curl, "/");
    assert_eq!(found, [(bucket, EntryKind::Folder)]);
}
