use super::*;

/// A server that answers from a table, and what it was asked.
#[derive(Default)]
struct Server {
    share: Option<String>,
    answers: Vec<(String, u16, Vec<u8>)>,
    asked: Vec<String>,
    headers: Vec<(String, String)>,
    sink: Vec<u8>,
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

    fn get(&mut self, path: &str, headers: &[(String, String)]) -> Result<HttpResponse, Failure> {
        self.asked.push(path.to_owned());
        self.headers = headers.to_vec();
        let found = self.answers.iter().find(|(known, ..)| known == path);
        let (status, body) = found.map_or((404, Vec::new()), |(_, status, body)| {
            (*status, body.clone())
        });
        Ok(HttpResponse { status, body })
    }

    fn receive(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        let mut answer = self.get(path, headers)?;
        if answer.status == 200 || answer.status == 206 {
            assert!(answer.body.len() as u64 <= length);
            self.sink = std::mem::take(&mut answer.body);
        }
        Ok(answer)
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
