use super::*;

/// A server that answers from a table, and what it was asked.
#[derive(Default)]
struct Server {
    share: Option<String>,
    answers: Vec<(String, u16, Vec<u8>)>,
    asked: Vec<String>,
    headers: Vec<(String, String)>,
    /// What every answer has.
    etag: Option<String>,
    range: Option<String>,
    sink: Vec<u8>,
    /// The size of the file to write.
    size: u64,
    stop: bool,
}

impl Server {
    fn new(answers: &[(&str, u16, &str)]) -> Self {
        let answers = answers.iter();
        Self {
            answers: answers
                .map(|(path, status, body)| ((*path).to_owned(), *status, body.as_bytes().to_vec()))
                .collect(),
            ..Self::default()
        }
    }
}

impl Host for Server {
    fn field(&mut self, name: &str) -> Option<String> {
        assert_eq!(name, "share", "a slot is never asked for");
        self.share.clone()
    }

    fn request(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
    ) -> Result<HttpResponse, Failure> {
        self.asked.push(format!("{method} {path}"));
        self.headers = headers.to_vec();
        let found = self.answers.iter().find(|(known, ..)| known == path);
        let (status, body) = found.map_or((404, Vec::new()), |(_, status, body)| {
            (*status, body.clone())
        });
        let etag = self.etag.iter().map(|etag| ("ETag", etag));
        let range = self.range.iter().map(|range| ("Content-Range", range));
        let headers = etag.chain(range);
        Ok(HttpResponse {
            status,
            headers: headers
                .map(|(name, value)| (name.to_owned(), value.clone()))
                .collect(),
            body,
        })
    }

    fn receive(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        let mut answer = self.request("GET", path, headers)?;
        if answer.status == 200 || answer.status == 206 {
            assert!(answer.body.len() as u64 <= length);
            self.sink = std::mem::take(&mut answer.body);
        }
        Ok(answer)
    }

    fn size(&mut self) -> u64 {
        self.size
    }

    fn put(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        assert!(length <= MAX_SEND, "rCommander sends no more at once");
        self.request("PUT", path, headers)
    }

    fn should_stop(&mut self) -> bool {
        self.stop
    }
}

const ROOT: &str = "folder\t\t\tdocs\nfile\t5\t2025-11-19T10:00:00+00:00\ta b?.txt\n";

#[test]
fn a_folder_is_listed_with_the_token_as_a_marker() {
    let mut server = Server::new(&[("/files/", 200, ROOT)]);
    let (entries, next) = list(&mut server, "/", None).expect("listed");
    assert_eq!(next, None);
    assert_eq!(entries.len(), 2);
    assert!(entries[0].folder && entries[0].size.is_none());
    assert_eq!(entries[1].name, "a b?.txt");
    assert_eq!(entries[1].size, Some(5));
    assert_eq!(server.headers, [authorization()]);
}

#[test]
fn a_long_folder_is_answered_in_batches() {
    let lines: String = (0..BATCH + 1)
        .map(|number| format!("file\t0\t\t{number}\n"))
        .collect();
    let mut server = Server::new(&[("/files/", 200, &lines)]);
    let (first, next) = list(&mut server, "/", None).expect("the first batch");
    assert_eq!(first.len(), BATCH);
    let (rest, next) = list(&mut server, "/", next.as_deref()).expect("the rest");
    assert_eq!((rest.len(), next), (1, None));
}

#[test]
fn a_name_is_encoded_below_the_share() {
    let mut server = Server::new(&[("/files/my%20share/", 200, ROOT)]);
    server.share = Some("my share".to_owned());
    let entry = stat(&mut server, "/a b?.txt").expect("there");
    assert_eq!(entry.size, Some(5));
    let missing = stat(&mut server, "/none").expect_err("not there");
    assert_eq!(missing, Failure::of(FailureKind::NotFound));
    assert_eq!(
        address(&mut server, "/a b?.txt"),
        "/files/my%20share/a%20b%3F.txt"
    );
}

#[test]
fn a_file_is_read_whole_and_in_part() {
    let mut server = Server::new(&[
        ("/files/", 200, ROOT),
        ("/files/a%20b%3F.txt", 200, "hello"),
    ]);
    read(&mut server, "/a b?.txt", 0, None).expect("read");
    assert_eq!(server.sink, b"hello");
    server.answers[1] = ("/files/a%20b%3F.txt".to_owned(), 206, b"ell".to_vec());
    read(&mut server, "/a b?.txt", 1, Some(3)).expect("read");
    assert_eq!(server.sink, b"ell");
    let range = ("Range".to_owned(), "bytes=1-3".to_owned());
    assert!(server.headers.contains(&range));
    // A server that does not know `Range`.
    server.answers[1].1 = 200;
    read(&mut server, "/a b?.txt", 1, Some(3)).expect_err("not the bytes asked for");
}

#[test]
fn a_file_is_sent_whole_or_not_at_all() {
    let mut server = Server::new(&[("/files/new.txt", 201, ""), ("/files/taken", 412, "")]);
    server.size = 5;
    write(&mut server, "/new.txt", true).expect("sent");
    assert_eq!(server.asked, ["PUT /files/new.txt"]);
    assert_eq!(server.headers, [authorization(), only_new()]);
    write(&mut server, "/new.txt", false).expect("replaced");
    assert_eq!(server.headers, [authorization()]);
    let taken = write(&mut server, "/taken", true).expect_err("taken");
    assert_eq!(taken, Failure::of(FailureKind::Exists));

    server.asked.clear();
    server.stop = true;
    let stopped = write(&mut server, "/new.txt", true).expect_err("stopped");
    assert_eq!(stopped, Failure::of(FailureKind::Cancelled));
    server.size = MAX_SEND + 1;
    let large = write(&mut server, "/new.txt", true).expect_err("too large");
    assert_eq!(large.code.as_deref(), Some(TOO_LARGE));
    assert!(server.asked.is_empty(), "nothing was sent");
}

#[test]
fn folders_are_made_and_entries_removed() {
    let mut server = Server::new(&[("/files/a", 204, ""), ("/files/docs/", 204, "")]);
    mkdir(&mut server, "/docs").expect("made");
    remove_file(&mut server, "/a").expect("removed");
    remove_dir(&mut server, "/docs").expect("removed");
    assert_eq!(
        server.asked,
        ["PUT /files/docs/", "DELETE /files/a", "DELETE /files/docs/"]
    );
    let gone = remove_file(&mut server, "/gone").expect_err("not there");
    assert_eq!(gone, Failure::of(FailureKind::NotFound));
}

#[test]
fn refusals_have_their_kind() {
    for (status, kind) in [
        (401, FailureKind::AccessDenied),
        (404, FailureKind::NotFound),
        (500, FailureKind::Io),
    ] {
        let mut server = Server::new(&[("/files/", status, "")]);
        let failure = list(&mut server, "/", None).expect_err("refused");
        assert_eq!(failure, Failure::of(kind), "{status}");
    }
    let mut server = Server::new(&[("/files/", 200, "<html>Welcome</html>")]);
    let failure = list(&mut server, "/", None).expect_err("no listing");
    assert_eq!(failure, bad_listing());
}

#[test]
fn a_version_is_a_strong_etag() {
    let mut server = Server::new(&[("/files/a", 200, "")]);
    assert_eq!(stat_version(&mut server, "/a"), Ok(None));
    for (etag, version) in [
        ("\"v1\"", Some("\"v1\"")),
        ("W/\"v1\"", None),
        ("", None),
        ("\"\u{e4}\"", None),
    ] {
        server.etag = Some(etag.to_owned());
        let answer = stat_version(&mut server, "/a").expect("asked");
        assert_eq!(answer.as_deref(), version, "{etag}");
    }
    assert_eq!(server.asked[0], "HEAD /files/a");
}

#[test]
fn a_call_for_a_version_says_so_and_ends_when_another_is_there() {
    let mut server = Server::new(&[("/files/a", 206, "ell")]);
    server.etag = Some("\"v1\"".to_owned());
    // Fewer bytes than asked for are the end only when the server says so.
    for (range, whole) in [
        (None, false),
        (Some("bytes 1-2/9"), false),
        (Some("bytes 0-3/9"), false),
        (Some("bytes 1-3/4"), true),
    ] {
        server.range = range.map(str::to_owned);
        let read = read_version(&mut server, "/a", "\"v1\"", (1, 9));
        assert_eq!(read.is_ok(), whole, "{range:?}");
    }
    read_version(&mut server, "/a", "\"v1\"", (1, 3)).expect("read");
    assert_eq!(server.sink, b"ell");
    let range = ("Range".to_owned(), "bytes=1-3".to_owned());
    assert_eq!(server.headers, [authorization(), range, only_if("\"v1\"")]);
    // A server that does not know the condition still says what it sent.
    let other = read_version(&mut server, "/a", "\"v0\"", (1, 3));
    assert_eq!(other, Err(version_changed()));
    server.answers[0].1 = 416;
    read_version(&mut server, "/a", "\"v1\"", (5, 1)).expect_err("the look is refused too");

    server.answers[0].1 = 412;
    let read = read_version(&mut server, "/a", "\"v1\"", (1, 3));
    let written = write_version(&mut server, "/a", "\"v1\"");
    let removed = remove_version(&mut server, "/a", "\"v1\"");
    for refused in [read, written, removed] {
        assert_eq!(refused, Err(version_changed()));
    }
    assert_eq!(server.headers, [authorization(), only_if("\"v1\"")]);
    server.answers[0].1 = 204;
    write_version(&mut server, "/a", "\"v1\"").expect("replaced");
    remove_version(&mut server, "/a", "\"v1\"").expect("removed");
}
