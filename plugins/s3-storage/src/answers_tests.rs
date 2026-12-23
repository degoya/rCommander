use super::*;
use crate::test_support::{element, error_body};

#[test]
fn a_page_holds_keys_folders_and_the_token() {
    let body = element(
        "ListBucketResult",
        "<Name>box</Name><IsTruncated>true</IsTruncated>\
         <Contents><Key>a+b%2Bc</Key><LastModified>t</LastModified><ETag>\"1\"</ETag><Size>7</Size>\
         <Owner><ID>x</ID></Owner></Contents>\
         <Contents><Key>%FF</Key><Size>1</Size></Contents>\
         <CommonPrefixes><Prefix>d%2F</Prefix></CommonPrefixes>\
         <NextContinuationToken>tok/+=</NextContinuationToken><EncodingType>url</EncodingType>",
    );
    let page = page(body.as_bytes()).expect("a page");
    let object = Object {
        key: "a b+c".into(),
        size: Some(7),
        modified: "t".into(),
    };
    assert_eq!(page.objects, [object]);
    assert_eq!(page.folders, ["d/"]);
    assert_eq!(page.unreadable, 1);
    assert_eq!(page.next.as_deref(), Some("tok/+="));
}

#[test]
fn keys_are_decoded_only_when_the_server_encoded_them() {
    let body = element("ListBucketResult", "<Contents><Key>a+b%20</Key></Contents>");
    let page = page(body.as_bytes()).expect("a page");
    assert_eq!(page.objects[0].key, "a+b%20");
    assert_eq!(page.objects[0].size, None);
}

#[test]
fn a_page_that_cannot_be_trusted_is_refused() {
    let many = "<Contents><Key>a</Key></Contents>".repeat(MAX_PAGE + 1);
    let long = "x".repeat(MAX_TOKEN + 1);
    for body in [
        element("Other", ""),
        element("ListBucketResult", "<IsTruncated>true</IsTruncated>"),
        element("ListBucketResult", &many),
        element(
            "ListBucketResult",
            &format!("<NextContinuationToken>{long}</NextContinuationToken>"),
        ),
        "<html><body>Welcome</body></html>".to_owned(),
    ] {
        assert_eq!(page(body.as_bytes()), Err(bad_answer()));
    }
}

#[test]
fn a_bucket_with_an_impossible_name_is_counted() {
    let body = element(
        "ListAllMyBucketsResult",
        "<Owner><ID>o</ID></Owner><Buckets>\
         <Bucket><Name>one</Name><CreationDate>t</CreationDate></Bucket>\
         <Bucket><Name>../two</Name></Bucket></Buckets><ContinuationToken>n</ContinuationToken>",
    );
    let answer = buckets(body.as_bytes()).expect("buckets");
    assert_eq!(answer.buckets, [("one".to_owned(), "t".to_owned())]);
    assert_eq!(answer.skipped, 1);
    assert_eq!(answer.next.as_deref(), Some("n"));
}

#[test]
fn an_upload_id_and_an_etag_are_one_line() {
    let begun = |id: &str| {
        let id = format!("<UploadId>{id}</UploadId>");
        upload_id(element("InitiateMultipartUploadResult", &id).as_bytes())
    };
    assert_eq!(begun("a+b").as_deref(), Ok("a+b"));
    assert_eq!(begun(""), Err(bad_answer()));
    assert_eq!(begun("a&#13;&#10;b"), Err(bad_answer()));
    let copy = element("CopyObjectResult", "<ETag>&quot;1&quot;</ETag>");
    assert_eq!(
        copied(copy.as_bytes(), "CopyObjectResult").as_deref(),
        Ok("\"1\"")
    );
    assert_eq!(copied(copy.as_bytes(), "CopyPartResult"), Err(bad_answer()));
}

#[test]
fn an_error_is_told_from_an_answer() {
    assert_eq!(
        error(error_body("SlowDown").as_bytes()),
        Some(("SlowDown".to_owned(), None))
    );
    let region = "<Error><Code>X</Code><Region>eu-west-1</Region></Error>";
    assert_eq!(
        error(region.as_bytes()),
        Some(("X".to_owned(), Some("eu-west-1".to_owned())))
    );
    assert_eq!(error(b""), None);
    assert_eq!(error(element("ListBucketResult", "").as_bytes()), None);
}
