//! A host whose server is a small S3 in memory, for the tests: it keeps buckets, objects and
//! unfinished uploads, writes down every request, and fails where a test tells it to.

use std::collections::BTreeMap;

use crate::request::Headers;
use crate::types::{Failure, FailureKind, Host, HttpResponse, Sink, Source};

#[path = "test_host.rs"]
mod host;
#[path = "test_wire.rs"]
mod wire;

pub(crate) use wire::{answer, element, error_body};
use wire::{bounds, cut, error, escape, unescape};

/// The one source and the one sink of a test.
pub(crate) const SRC: Source = 1;
pub(crate) const OUT: Sink = 2;

#[derive(Clone, Debug, Default)]
pub(crate) struct Stored {
    pub(crate) data: Vec<u8>,
    /// More than `data` holds for a pretended large object.
    pub(crate) size: u64,
    pub(crate) etag: String,
    pub(crate) headers: Headers,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Begun {
    bucket: String,
    key: String,
    pub(crate) parts: BTreeMap<u64, Stored>,
}

/// What happens to a request instead of, or after, what it asks for.
#[derive(Clone, Debug)]
pub(crate) enum Fault {
    /// The connection breaks before the server gets the request.
    Lost,
    /// The server does it, and the connection breaks before its answer.
    LostAnswer,
    /// This answer, and nothing is done.
    Answer(u16, String),
}

/// How the server treats `If-None-Match` and `If-Match`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Conditions {
    #[default]
    Kept,
    Ignored,
    /// `501 NotImplemented`.
    Refused,
}

#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) fields: BTreeMap<String, String>,
    pub(crate) buckets: BTreeMap<String, BTreeMap<String, Stored>>,
    pub(crate) uploads: BTreeMap<String, Begun>,
    pub(crate) conditions: Conditions,
    /// A proxy takes the `ETag` off what a `GET` answers.
    pub(crate) strips: bool,
    /// The keys of one page at most.
    pub(crate) page: Option<usize>,
    /// Each hits the first request whose `METHOD url` contains the text, once.
    pub(crate) faults: Vec<(String, Fault)>,
    /// An object another program writes once a request, as
    /// `#number METHOD url`, contains the text: text, bucket, key, data.
    pub(crate) meanwhile: Option<(String, String, String, Vec<u8>)>,
    /// The person stops the job once this many requests are sent.
    pub(crate) stop_after: Option<usize>,
    /// Every request as `METHOD url`, and its headers.
    pub(crate) requests: Vec<String>,
    pub(crate) headers: Vec<Headers>,
    pub(crate) source: Vec<u8>,
    pub(crate) sink: Vec<u8>,
    pub(crate) logged: Vec<String>,
    counter: u64,
}

impl Fake {
    /// A server with the bucket `box`, which the form names.
    pub(crate) fn new() -> Self {
        let mut fake = Self::default();
        fake.fields.insert("bucket".into(), "box".into());
        fake.buckets.insert("box".into(), BTreeMap::new());
        fake
    }

    pub(crate) fn with(mut self, key: &str, data: &[u8]) -> Self {
        self.put("box", key, data);
        self
    }

    pub(crate) fn put(&mut self, bucket: &str, key: &str, data: &[u8]) {
        let stored = Stored {
            data: data.to_vec(),
            size: data.len() as u64,
            etag: self.etag(),
            headers: Headers::new(),
        };
        self.buckets
            .entry(bucket.to_owned())
            .or_default()
            .insert(key.to_owned(), stored);
    }

    pub(crate) fn fail(&mut self, request: &str, fault: Fault) {
        self.faults.push((request.to_owned(), fault));
    }

    /// The object `key` of the bucket `box`.
    pub(crate) fn object(&self, key: &str) -> Option<&Stored> {
        self.buckets.get("box")?.get(key)
    }

    pub(crate) fn data(&self, key: &str) -> Option<&[u8]> {
        self.object(key).map(|stored| stored.data.as_slice())
    }

    /// How many requests contain `text`.
    pub(crate) fn count(&self, text: &str) -> usize {
        self.requests
            .iter()
            .filter(|line| line.contains(text))
            .count()
    }

    fn etag(&mut self) -> String {
        self.counter += 1;
        format!("\"v{}\"", self.counter)
    }

    fn answer(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure> {
        let line = format!("{method} {url}");
        self.requests.push(line.clone());
        self.headers.push(headers.to_vec());
        if self
            .meanwhile
            .as_ref()
            .is_some_and(|(text, ..)| format!("#{} {line}", self.requests.len()).contains(text))
            && let Some((_, bucket, key, data)) = self.meanwhile.take()
        {
            self.put(&bucket, &key, &data);
        }
        let broken = || Err(Failure::coded(FailureKind::Io, "plugin_http_failed"));
        let hit = self.faults.iter().position(|(text, _)| line.contains(text));
        match hit.map(|at| self.faults.remove(at).1) {
            Some(Fault::Lost) => broken(),
            Some(Fault::LostAnswer) => {
                self.serve(method, url, headers, body);
                broken()
            }
            Some(Fault::Answer(status, body)) => Ok(answer(status, &body)),
            None => Ok(self.serve(method, url, headers, body)),
        }
    }

    fn serve(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> HttpResponse {
        assert!(url.starts_with('/'), "a relative address: {url}");
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let query: BTreeMap<String, String> = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_owned(), unescape(value)))
            .collect();
        let (bucket, key) = path[1..].split_once('/').unwrap_or((&path[1..], ""));
        let key = unescape(key);
        if bucket.is_empty() {
            return self.list_buckets(&query);
        }
        if !self.buckets.contains_key(bucket) {
            return error(404, "NoSuchBucket");
        }
        let given = |name: &str| {
            let found = headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name));
            found.map(|(_, value)| value.clone())
        };
        let taken = self.buckets[bucket].contains_key(&key);
        if given("if-none-match").is_some() {
            match self.conditions {
                Conditions::Kept if taken => return error(412, "PreconditionFailed"),
                Conditions::Refused => return error(501, "NotImplemented"),
                _ => {}
            }
        }
        if let Some(etag) = given("if-match") {
            let now = self.buckets[bucket].get(&key).map(|stored| &stored.etag);
            match self.conditions {
                Conditions::Kept if now.is_none() => return error(404, "NoSuchKey"),
                Conditions::Kept if now != Some(&etag) => return error(412, "PreconditionFailed"),
                Conditions::Refused => return error(501, "NotImplemented"),
                _ => {}
            }
        }
        if let Some(id) = query.get("uploadId") {
            return self.upload(method, id, query.get("partNumber"), body);
        }
        match method {
            "GET" if key.is_empty() => self.list(bucket, &query),
            "GET" | "HEAD" => self.get(method, bucket, &key, &given),
            "POST" => {
                self.counter += 1;
                let id = format!("up+{}", self.counter);
                let begun = Begun {
                    bucket: bucket.to_owned(),
                    key,
                    parts: BTreeMap::new(),
                };
                self.uploads.insert(id.clone(), begun);
                let id = format!("<UploadId>{id}</UploadId>");
                answer(200, &element("InitiateMultipartUploadResult", &id))
            }
            "PUT" => {
                let made = match given("x-amz-copy-source") {
                    Some(source) => self.copied(&source, &given),
                    None => Ok(Stored {
                        data: body.to_vec(),
                        size: body.len() as u64,
                        ..Stored::default()
                    }),
                };
                let mut stored = match made {
                    Ok(stored) => stored,
                    Err(refused) => return refused,
                };
                stored.etag = self.etag();
                let copy = given("x-amz-copy-source").is_some();
                let result = format!("<ETag>{}</ETag>", stored.etag);
                self.insert(bucket, key, stored);
                if copy {
                    answer(200, &element("CopyObjectResult", &result))
                } else {
                    answer(200, "")
                }
            }
            "DELETE" => {
                if let Some(objects) = self.buckets.get_mut(bucket) {
                    objects.remove(&key);
                }
                answer(204, "")
            }
            _ => error(405, "MethodNotAllowed"),
        }
    }

    fn insert(&mut self, bucket: &str, key: String, stored: Stored) {
        self.buckets
            .entry(bucket.to_owned())
            .or_default()
            .insert(key, stored);
    }

    /// The object a copy names.
    fn copied(
        &self,
        source: &str,
        given: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Stored, HttpResponse> {
        let (bucket, key) = source[1..].split_once('/').expect("bucket and key");
        let found = self
            .buckets
            .get(bucket)
            .and_then(|all| all.get(&unescape(key)));
        let stored = found.cloned().ok_or_else(|| error(404, "NoSuchKey"))?;
        if given("x-amz-copy-source-if-match").is_some_and(|etag| etag != stored.etag) {
            return Err(error(412, "PreconditionFailed"));
        }
        Ok(stored)
    }

    fn upload(
        &mut self,
        method: &str,
        id: &str,
        number: Option<&String>,
        body: &[u8],
    ) -> HttpResponse {
        if !self.uploads.contains_key(id) {
            return error(404, "NoSuchUpload");
        }
        match (method, number) {
            ("PUT", Some(number)) => {
                let etag = self.etag();
                let part = Stored {
                    data: body.to_vec(),
                    size: body.len() as u64,
                    etag: etag.clone(),
                    ..Stored::default()
                };
                let number = number.parse().expect("a part number");
                if let Some(upload) = self.uploads.get_mut(id) {
                    upload.parts.insert(number, part);
                }
                HttpResponse {
                    headers: vec![("ETag".into(), etag)],
                    ..answer(200, "")
                }
            }
            ("POST", None) => {
                let upload = self.uploads.remove(id).expect("checked above");
                let body = String::from_utf8_lossy(body);
                let mut whole = Stored {
                    etag: self.etag(),
                    ..Stored::default()
                };
                for (number, part) in upload.parts {
                    let listed = format!(
                        "<PartNumber>{number}</PartNumber><ETag>{}</ETag>",
                        part.etag
                    );
                    assert!(body.contains(&listed), "part {number} is listed: {body}");
                    whole.data.extend_from_slice(&part.data);
                    whole.size += part.size;
                }
                self.insert(&upload.bucket, upload.key, whole);
                // As a server that kept the connection open with blanks.
                let result = element("CompleteMultipartUploadResult", "<ETag>x</ETag>");
                answer(200, &format!("\n \n{result}"))
            }
            ("DELETE", None) => {
                self.uploads.remove(id);
                answer(204, "")
            }
            _ => error(405, "MethodNotAllowed"),
        }
    }

    fn get(
        &self,
        method: &str,
        bucket: &str,
        key: &str,
        given: &dyn Fn(&str) -> Option<String>,
    ) -> HttpResponse {
        let Some(stored) = self.buckets[bucket].get(key) else {
            // A `HEAD` has no body, whatever happens.
            return if method == "HEAD" {
                answer(404, "")
            } else {
                error(404, "NoSuchKey")
            };
        };
        let mut headers = stored.headers.clone();
        if !(self.strips && method == "GET") {
            headers.push(("ETag".into(), stored.etag.clone()));
        }
        headers.push((
            "Last-Modified".into(),
            "Mon, 12 Oct 2009 17:50:30 GMT".into(),
        ));
        let (status, length, body) = match given("range") {
            Some(range) => {
                let (first, last) = bounds(&range);
                if first >= stored.size {
                    return error(416, "InvalidRange");
                }
                let last = last.min(stored.size - 1);
                let range = format!("bytes {first}-{last}/{}", stored.size);
                headers.push(("Content-Range".into(), range));
                (206, last - first + 1, cut(&stored.data, first, last))
            }
            None => (200, stored.size, stored.data.clone()),
        };
        headers.push(("Content-Length".into(), length.to_string()));
        HttpResponse {
            status,
            headers,
            body: if method == "HEAD" { Vec::new() } else { body },
        }
    }

    fn list_buckets(&self, query: &BTreeMap<String, String>) -> HttpResponse {
        let after = query.get("continuation-token").cloned().unwrap_or_default();
        let most = self.page.unwrap_or(1000);
        let mut names = self.buckets.keys().filter(|name| **name > after);
        let page: Vec<&String> = names.by_ref().take(most).collect();
        let mut body = String::from("<Buckets>");
        for name in &page {
            body.push_str(&format!(
                "<Bucket><Name>{name}</Name><CreationDate>2020-01-02T03:04:05.000Z</CreationDate></Bucket>"
            ));
        }
        body.push_str("</Buckets>");
        if names.next().is_some()
            && let Some(last) = page.last()
        {
            body.push_str(&format!("<ContinuationToken>{last}</ContinuationToken>"));
        }
        answer(200, &element("ListAllMyBucketsResult", &body))
    }

    fn list(&self, bucket: &str, query: &BTreeMap<String, String>) -> HttpResponse {
        let text = |name: &str| query.get(name).cloned().unwrap_or_default();
        assert_eq!(text("encoding-type"), "url");
        let (prefix, after) = (text("prefix"), text("continuation-token"));
        let most: usize = text("max-keys").parse().expect("max-keys");
        let most = self.page.map_or(most, |page| page.min(most));
        let mut found: Vec<(String, Option<&Stored>)> = Vec::new();
        for (key, stored) in &self.buckets[bucket] {
            let Some(rest) = key.strip_prefix(&prefix) else {
                continue;
            };
            match rest.find('/').filter(|_| query.contains_key("delimiter")) {
                Some(at) => {
                    let folder = format!("{prefix}{}", &rest[..=at]);
                    if found.last().is_none_or(|(last, _)| *last != folder) {
                        found.push((folder, None));
                    }
                }
                None => found.push((key.clone(), Some(stored))),
            }
        }
        found.retain(|(key, _)| *key > after);
        let truncated = found.len() > most;
        found.truncate(most);
        let mut body = format!("<IsTruncated>{truncated}</IsTruncated>");
        for (key, stored) in &found {
            let key = escape(key);
            body.push_str(&match stored {
                Some(stored) => format!(
                    "<Contents><Key>{key}</Key><LastModified>2009-10-12T17:50:30.000Z</LastModified><Size>{}</Size></Contents>",
                    stored.size
                ),
                None => format!("<CommonPrefixes><Prefix>{key}</Prefix></CommonPrefixes>"),
            });
        }
        if truncated && let Some((last, _)) = found.last() {
            body.push_str(&format!(
                "<NextContinuationToken>{last}</NextContinuationToken>"
            ));
        }
        body.push_str("<EncodingType>url</EncodingType>");
        answer(200, &element("ListBucketResult", &body))
    }
}
