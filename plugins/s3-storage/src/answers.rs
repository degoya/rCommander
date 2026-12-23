//! What the server's XML says, one reader per answer.

use crate::errors::bad_answer;
use crate::path::{decode, opaque, valid_bucket};
use crate::types::Failure;
use crate::xml::{root, walk};

/// The most keys and folders one page may hold; the server is asked for 1000.
const MAX_PAGE: usize = crate::types::MAX_ENTRIES;
/// rCommander's limit for a cursor, which the token is.
const MAX_TOKEN: usize = crate::types::MAX_CURSOR_BYTES;
const MAX_UPLOAD_ID: usize = 2048;
pub(crate) const MAX_ETAG: usize = 256;

/// One object of a listing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Object {
    pub(crate) key: String,
    pub(crate) size: Option<u64>,
    /// As the server writes it.
    pub(crate) modified: String,
}

/// One page of `ListObjectsV2`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Page {
    pub(crate) objects: Vec<Object>,
    /// The keys' beginnings up to the delimiter, with it.
    pub(crate) folders: Vec<String>,
    /// More follows; `next` is then there.
    pub(crate) truncated: bool,
    pub(crate) next: Option<String>,
    /// Keys that are no text.
    pub(crate) unreadable: u64,
}

/// `ListBucketResult`.
pub(crate) fn page(body: &[u8]) -> Result<Page, Failure> {
    expect_root(body, "ListBucketResult")?;
    let mut page = Page::default();
    let mut encoded = false;
    let mut object = Object::default();
    let mut found = 0_usize;
    walk(body, |path, text| {
        let names: Vec<&str> = path.iter().skip(1).map(String::as_str).collect();
        match names.as_slice() {
            ["EncodingType"] => encoded = text.trim() == "url",
            ["IsTruncated"] => page.truncated = text.trim() == "true",
            ["NextContinuationToken"] => page.next = Some(opaque(text.trim(), MAX_TOKEN)?),
            ["Contents", "Key"] => object.key = text.to_owned(),
            ["Contents", "Size"] => object.size = text.trim().parse().ok(),
            ["Contents", "LastModified"] => object.modified = text.trim().to_owned(),
            ["Contents"] => {
                found += 1;
                page.objects.push(std::mem::take(&mut object));
            }
            ["CommonPrefixes", "Prefix"] => {
                found += 1;
                page.folders.push(text.to_owned());
            }
            _ => {}
        }
        if found > MAX_PAGE {
            return Err(bad_answer());
        }
        Ok(())
    })?;
    if page.truncated && page.next.is_none() {
        return Err(bad_answer());
    }
    // `EncodingType` may follow the keys it is about.
    if encoded {
        let before = page.objects.len() + page.folders.len();
        page.objects.retain_mut(|object| match decode(&object.key) {
            Some(key) => {
                object.key = key;
                true
            }
            None => false,
        });
        page.folders = page.folders.iter().filter_map(|key| decode(key)).collect();
        page.unreadable = (before - page.objects.len() - page.folders.len()) as u64;
    }
    Ok(page)
}

/// One page of `ListBuckets`: names and creation times; what is no bucket name is counted.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Buckets {
    pub(crate) buckets: Vec<(String, String)>,
    pub(crate) next: Option<String>,
    pub(crate) skipped: u64,
}

/// `ListAllMyBucketsResult`.
pub(crate) fn buckets(body: &[u8]) -> Result<Buckets, Failure> {
    expect_root(body, "ListAllMyBucketsResult")?;
    let mut answer = Buckets::default();
    let mut bucket = (String::new(), String::new());
    walk(body, |path, text| {
        let names: Vec<&str> = path.iter().skip(1).map(String::as_str).collect();
        match names.as_slice() {
            ["Buckets", "Bucket", "Name"] => bucket.0 = text.trim().to_owned(),
            ["Buckets", "Bucket", "CreationDate"] => bucket.1 = text.trim().to_owned(),
            ["Buckets", "Bucket"] => {
                let bucket = std::mem::take(&mut bucket);
                if valid_bucket(&bucket.0) {
                    answer.buckets.push(bucket);
                } else {
                    answer.skipped += 1;
                }
            }
            ["ContinuationToken"] if !text.trim().is_empty() => {
                answer.next = Some(opaque(text.trim(), MAX_TOKEN)?);
            }
            _ => {}
        }
        if answer.buckets.len() > MAX_PAGE {
            return Err(bad_answer());
        }
        Ok(())
    })?;
    Ok(answer)
}

/// The id of a new multipart upload.
pub(crate) fn upload_id(body: &[u8]) -> Result<String, Failure> {
    let id = field(body, "InitiateMultipartUploadResult", "UploadId")?;
    opaque(&id, MAX_UPLOAD_ID)
}

/// The copy's `ETag`: `CopyObjectResult` of a whole object, `CopyPartResult` of a part.
pub(crate) fn copied(body: &[u8], root: &str) -> Result<String, Failure> {
    opaque(&field(body, root, "ETag")?, MAX_ETAG)
}

/// The server put the parts together.
pub(crate) fn completed(body: &[u8]) -> Result<(), Failure> {
    expect_root(body, "CompleteMultipartUploadResult")?;
    walk(body, |_, _| Ok(()))
}

/// The server's code and the region it names, when `body` is an `Error`.
pub(crate) fn error(body: &[u8]) -> Option<(String, Option<String>)> {
    if root(body)? != "Error" {
        return None;
    }
    let mut code = String::new();
    let mut region = None;
    // What was read before the XML broke still says what happened.
    let _ = walk(body, |path, text| {
        match path.get(1).map(String::as_str) {
            Some("Code") if path.len() == 2 => code = text.trim().to_owned(),
            Some("Region") if path.len() == 2 => region = Some(text.trim().to_owned()),
            _ => {}
        }
        Ok(())
    });
    Some((code, region))
}

fn field(body: &[u8], root: &str, name: &str) -> Result<String, Failure> {
    expect_root(body, root)?;
    let mut found = String::new();
    walk(body, |path, text| {
        if path.len() == 2 && path[1] == name {
            found = text.trim().to_owned();
        }
        Ok(())
    })?;
    Ok(found)
}

fn expect_root(body: &[u8], name: &str) -> Result<(), Failure> {
    if root(body).as_deref() == Some(name) {
        Ok(())
    } else {
        Err(bad_answer())
    }
}

#[cfg(test)]
#[path = "answers_tests.rs"]
mod tests;
