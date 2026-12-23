use super::types::{Failure, FailureKind, Host, HttpResponse, Protocol};
use super::{AUTHORIZATION, HOSTS, NO_LIST, list};

/// A server that answers `/hosts.tsv` with `status` and `body`, and remembers the headers it got
/// and what was logged.
struct Server {
    status: u16,
    body: &'static str,
    headers: Vec<(String, String)>,
    logged: Vec<String>,
}

impl Server {
    fn answering(status: u16, body: &'static str) -> Self {
        Self {
            status,
            body,
            headers: Vec::new(),
            logged: Vec::new(),
        }
    }
}

impl Host for Server {
    fn get(&mut self, path: &str, headers: &[(String, String)]) -> Result<HttpResponse, Failure> {
        if path != HOSTS {
            return Err(Failure::of(FailureKind::Io));
        }
        self.headers = headers.to_vec();
        Ok(HttpResponse {
            status: self.status,
            body: self.body.as_bytes().to_vec(),
        })
    }

    fn log(&mut self, level: &str, message: &str) {
        self.logged.push(format!("{level}: {message}"));
    }
}

#[test]
fn hosts_are_read_one_per_line() {
    let mut server = Server::answering(
        200,
        "17\tweb-01\tweb-01.example.net\t22\tssh\tdeploy\tdc1/web\tprod,web\n\
         18\tfiles\t10.0.0.8\t2222\tsftp\t\t\t\n\
         not a host\n",
    );
    let hosts = list(&mut server).expect("hosts");
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0].external_id, "17");
    assert_eq!(hosts[0].protocol, Protocol::Ssh);
    assert_eq!(hosts[0].tags, ["prod", "web"]);
    assert_eq!(hosts[1].user, None);
    assert_eq!(hosts[1].folder, "");
    assert_eq!(server.logged, ["warn: lines that are no host: 1"]);
}

/// The token goes as a marker, never as a value: the plugin has none.
#[test]
fn the_token_is_a_marker() {
    let mut server = Server::answering(200, "");
    list(&mut server).expect("no hosts");
    assert_eq!(
        server.headers,
        [(AUTHORIZATION.0.to_owned(), AUTHORIZATION.1.to_owned())]
    );
    assert!(AUTHORIZATION.1.contains("{{secret:api_token}}"));
}

/// An empty inventory is an answer; a page that is no list is none.
#[test]
fn an_answer_without_any_host_is_no_list() {
    assert!(
        list(&mut Server::answering(200, ""))
            .expect("empty")
            .is_empty()
    );
    let page = "<html>\n<p>Please log in</p>\n</html>\n";
    let failure = list(&mut Server::answering(200, page)).expect_err("no list");
    assert_eq!(failure.kind, FailureKind::BadData);
    assert_eq!(failure.code.as_deref(), Some(NO_LIST));
}

#[test]
fn a_refused_token_is_access_denied() {
    let failure = list(&mut Server::answering(403, "")).expect_err("refused");
    assert_eq!(failure.kind, FailureKind::AccessDenied);
}
