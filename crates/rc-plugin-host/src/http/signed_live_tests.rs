//! The host's own signature before a real S3 server (RC-130-09), which
//! `scripts/live-servers/s3/run.sh` starts in Docker. The plugin's live suite signs with curl.

use std::time::Duration;

use secrecy::SecretString;
use url::Url;

use super::{HttpGrant, signed_tests::signature};

/// The grant of a connection to the server, and its bucket.
fn server() -> Option<(HttpGrant, String)> {
    let read = |name: &str| std::env::var(format!("RC_LIVE_S3_{name}")).ok();
    let slots = vec![
        ("access_key".to_owned(), SecretString::from(read("KEY")?)),
        ("secret_key".to_owned(), SecretString::from(read("SECRET")?)),
    ];
    let address = Url::parse(&read("URL")?).expect("an address");
    let grant = HttpGrant::connection(
        &address,
        slots,
        Some((&signature(), &read("REGION")?)),
        None,
        64 * 1024,
        Duration::from_secs(10),
    )
    .expect("a grant");
    Some((grant, read("BUCKET")?))
}

/// The status and the text the server answers.
async fn ask(
    grant: &HttpGrant,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> (u16, String) {
    let answer = grant
        .request(method, url, headers, body.to_vec())
        .await
        .unwrap_or_else(|failure| panic!("{method} {url}: {failure:?}"));
    let text = String::from_utf8_lossy(&answer.body).into_owned();
    (answer.status, text)
}

/// Names a careless encoding breaks, in the path, in the query and in the source of a copy.
#[tokio::test]
#[ignore = "needs the server of scripts/live-servers/s3/run.sh"]
async fn a_real_server_takes_the_hosts_signature() {
    let Some((grant, bucket)) = server() else {
        eprintln!("skipped: no server (scripts/live-servers/s3/run.sh starts one)");
        return;
    };
    for (name, encoded) in [
        ("a b+c.txt", "a%20b%2Bc.txt"),
        ("50%.txt", "50%25.txt"),
        ("%20.txt", "%2520.txt"),
        ("x&y=z?#.txt", "x%26y%3Dz%3F%23.txt"),
        ("\u{e4}\u{20ac}.txt", "%C3%A4%E2%82%AC.txt"),
        ("a//b", "a//b"),
        ("it's (1)*!~.txt", "it%27s%20%281%29%2A%21~.txt"),
    ] {
        let url = format!("/{bucket}/host/{encoded}");
        let new = [("If-None-Match".to_owned(), "*".to_owned())];
        let put = ask(&grant, "PUT", &url, &new, name.as_bytes()).await;
        assert_eq!(put.0, 200, "{name}: {put:?}");
        let got = ask(&grant, "GET", &url, &[], b"").await;
        assert_eq!(got, (200, name.to_owned()));

        let query = encoded.replace('/', "%2F");
        let list = format!("/{bucket}?list-type=2&prefix=host%2F{query}&delimiter=%2F");
        let listed = ask(&grant, "GET", &list, &[], b"").await;
        assert_eq!(listed.0, 200, "{name}: {listed:?}");
        assert!(
            listed.1.contains("<KeyCount>1</KeyCount>"),
            "{name}: {listed:?}"
        );

        let source = [("x-amz-copy-source".to_owned(), url.clone())];
        let copy = format!("/{bucket}/copy/{encoded}");
        let copied = ask(&grant, "PUT", &copy, &source, b"").await;
        assert_eq!(copied.0, 200, "{name}: {copied:?}");
        let got = ask(&grant, "GET", &copy, &[], b"").await;
        assert_eq!(got, (200, name.to_owned()));
        for gone in [url, copy] {
            let deleted = ask(&grant, "DELETE", &gone, &[], b"").await;
            assert_eq!(deleted.0, 204, "{gone}: {deleted:?}");
        }
    }
}
