//! The published cases, copied and not worked out here:
//!
//! - "Examples: Signature Calculations" of the Amazon S3 developer guide, "Signature Calculations
//!   for the Authorization Header: Transferring Payload in a Single Chunk"
//!   (`docs.aws.amazon.com/AmazonS3/latest/developerguide/sig-v4-header-based-auth.html`),
//! - AWS's signing test suite in `github.com/awslabs/aws-c-auth`,
//!   `tests/aws-signing-test-suite/v4/<case>/header-*.txt`,
//!
//! both as of 2026-12-23. Their canonical requests and signatures were checked against each other
//! with Python's `hmac` before they were written down.

use secrecy::SecretString;
use url::Url;
use zeroize::Zeroizing;

use super::{Keys, Request, canonical_request, sign};
use crate::{
    compile_cache::sha256_hex,
    http::{canonical, clock::Timestamp},
};

/// 2013-05-24T00:00:00Z, the S3 guide's moment.
const S3_TIME: Timestamp = Timestamp(1_369_353_600);
/// 2015-08-30T12:36:00Z, the test suite's moment.
const SUITE_TIME: Timestamp = Timestamp(1_440_938_160);
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

struct Case<'a> {
    name: &'a str,
    method: &'a str,
    address: &'a str,
    headers: &'a [(&'a str, &'a str)],
    payload_hash: &'a str,
    /// The hash of the published canonical request, the last line of the string to sign.
    canonical_hash: &'a str,
    signed_headers: &'a str,
    signature: &'a str,
}

struct Account<'a> {
    base: &'a str,
    key_id: &'a str,
    secret: &'a str,
    service: &'a str,
    time: Timestamp,
}

const S3: Account<'_> = Account {
    base: "https://examplebucket.s3.amazonaws.com/",
    key_id: "AKIAIOSFODNN7EXAMPLE",
    secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
    service: "s3",
    time: S3_TIME,
};

const SUITE: Account<'_> = Account {
    base: "https://example.amazonaws.com/",
    key_id: "AKIDEXAMPLE",
    secret: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
    service: "service",
    time: SUITE_TIME,
};

fn check(account: &Account<'_>, case: &Case<'_>) {
    let base = Url::parse(account.base).expect("an address");
    let url = canonical::target(&base, case.address).expect(case.name);
    let headers: Vec<(String, Zeroizing<String>)> = case
        .headers
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Zeroizing::new((*value).to_owned())))
        .collect();
    let request = Request {
        method: case.method,
        url: &url,
        headers: &headers,
        payload_hash: case.payload_hash,
    };
    let (canonical, _) = canonical_request(&request);
    assert_eq!(
        sha256_hex(canonical.as_bytes()),
        case.canonical_hash,
        "{}:\n{}",
        case.name,
        canonical.as_str()
    );
    let keys = Keys {
        key_id: SecretString::from(account.key_id),
        secret: SecretString::from(account.secret),
        token: None,
    };
    let signed = sign(&request, &keys, "us-east-1", account.service, account.time);
    assert_eq!(signed.signature, case.signature, "{}", case.name);
    assert_eq!(
        signed.authorization.as_str(),
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{}/us-east-1/{}/aws4_request, SignedHeaders={}, \
             Signature={}",
            account.key_id,
            account.time.day(),
            account.service,
            case.signed_headers,
            case.signature
        ),
        "{}",
        case.name
    );
}

#[test]
fn the_examples_of_the_s3_guide_are_signed_as_published() {
    let host = ("Host", "examplebucket.s3.amazonaws.com");
    let date = ("x-amz-date", "20130524T000000Z");
    let empty = ("x-amz-content-sha256", EMPTY);
    // "Welcome to Amazon S3."
    let welcome = "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072";
    assert_eq!(sha256_hex(b"Welcome to Amazon S3."), welcome);
    for case in [
        Case {
            name: "GET Object",
            method: "GET",
            address: "/test.txt",
            headers: &[host, ("Range", "bytes=0-9 "), empty, date],
            payload_hash: EMPTY,
            canonical_hash: "7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972",
            signed_headers: "host;range;x-amz-content-sha256;x-amz-date",
            signature: "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
        },
        Case {
            name: "PUT Object",
            method: "PUT",
            address: "/test$file.text",
            headers: &[
                host,
                ("Date", "Fri, 24 May 2013 00:00:00 GMT"),
                date,
                ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
                ("x-amz-content-sha256", welcome),
            ],
            payload_hash: welcome,
            canonical_hash: "9e0e90d9c76de8fa5b200d8c849cd5b8dc7a3be3951ddb7f6a76b4158342019d",
            signed_headers: "date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class",
            signature: "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd",
        },
        Case {
            name: "GET Bucket Lifecycle",
            method: "GET",
            address: "?lifecycle",
            headers: &[host, date, empty],
            payload_hash: EMPTY,
            canonical_hash: "9766c798316ff2757b517bc739a67f6213b4ab36dd5da2f94eaebf79c77395ca",
            signed_headers: "host;x-amz-content-sha256;x-amz-date",
            signature: "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543",
        },
        Case {
            name: "Get Bucket (List Objects)",
            method: "GET",
            address: "?max-keys=2&prefix=J",
            headers: &[host, date, empty],
            payload_hash: EMPTY,
            canonical_hash: "df57d21db20da04d7fa30298dd4488ba3a2b47ca3a489c74750e0f1e7df1b9b7",
            signed_headers: "host;x-amz-content-sha256;x-amz-date",
            signature: "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7",
        },
    ] {
        check(&S3, &case);
    }
}

#[test]
fn the_cases_of_the_signing_test_suite_are_signed_as_published() {
    let host = ("Host", "example.amazonaws.com");
    let date = ("X-Amz-Date", "20150830T123600Z");
    let form = "9095672bbd1f56dfc5b65f3e153adc8731a4a654192329106275f4c7b24d0b6e";
    assert_eq!(sha256_hex(b"Param1=value1"), form);
    for case in [
        Case {
            name: "get-vanilla",
            method: "GET",
            address: "/",
            headers: &[host, date],
            payload_hash: EMPTY,
            canonical_hash: "bb579772317eb040ac9ed261061d46c1f17a8133879d6129b6e1c25292927e63",
            signed_headers: "host;x-amz-date",
            signature: "5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31",
        },
        Case {
            name: "get-vanilla-query-order-key-case",
            method: "GET",
            address: "/?Param2=value2&Param1=value1",
            headers: &[host, date],
            payload_hash: EMPTY,
            canonical_hash: "816cd5b414d056048ba4f7c5386d6e0533120fb1fcfa93762cf0fc39e2cf19e0",
            signed_headers: "host;x-amz-date",
            signature: "b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500",
        },
        Case {
            name: "get-utf8",
            method: "GET",
            address: "/\u{1234}",
            headers: &[host, date],
            payload_hash: EMPTY,
            canonical_hash: "2a0a97d02205e45ce2e994789806b19270cfbbb0921b278ccf58f5249ac42102",
            signed_headers: "host;x-amz-date",
            signature: "8318018e0b0f223aa2bbf98705b62bb787dc9c0e678f255a891fd03141be5d85",
        },
        Case {
            name: "get-space-normalized",
            method: "GET",
            address: "/example space/",
            headers: &[host, date],
            payload_hash: EMPTY,
            canonical_hash: "63ee75631ed7234ae61b5f736dfc7754cdccfedbff4b5128a915706ee9390d86",
            signed_headers: "host;x-amz-date",
            signature: "652487583200325589f1fba4c7e578f72c47cb61beeca81406b39ddec1366741",
        },
        Case {
            name: "get-header-value-trim",
            method: "GET",
            address: "/",
            headers: &[
                host,
                ("My-Header1", " value1"),
                ("My-Header2", " \"a   b   c\""),
                date,
            ],
            payload_hash: EMPTY,
            canonical_hash: "a726db9b0df21c14f559d0a978e563112acb1b9e05476f0a6a1c7d68f28605c7",
            signed_headers: "host;my-header1;my-header2;x-amz-date",
            signature: "acc3ed3afb60bb290fc8d2dd0098b9911fcaa05412b367055dee359757a9c736",
        },
        Case {
            name: "get-header-key-duplicate",
            method: "GET",
            address: "/",
            headers: &[
                host,
                ("My-Header1", "value2"),
                ("My-Header1", "value2"),
                ("My-Header1", "value1"),
                date,
            ],
            payload_hash: EMPTY,
            canonical_hash: "dc7f04a3abfde8d472b0ab1a418b741b7c67174dad1551b4117b15527fbe966c",
            signed_headers: "host;my-header1;x-amz-date",
            signature: "c9d5ea9f3f72853aea855b47ea873832890dbdd183b4468f858259531a5138ea",
        },
        Case {
            name: "post-x-www-form-urlencoded",
            method: "POST",
            address: "/",
            headers: &[
                ("Content-Type", "application/x-www-form-urlencoded"),
                host,
                ("Content-Length", "13"),
                date,
                ("x-amz-content-sha256", form),
            ],
            payload_hash: form,
            canonical_hash: "b1edd1d03544c25390e32085d55b57acc9a3961bb59415ff86c45c3d89d16cfb",
            signed_headers: "content-length;content-type;host;x-amz-content-sha256;x-amz-date",
            signature: "d3875051da38690788ef43de4db0d8f280229d82040bfac253562e56c3f20e0b",
        },
        Case {
            name: "get-vanilla-with-session-token",
            method: "GET",
            address: "/",
            headers: &[
                host,
                date,
                (
                    "X-Amz-Security-Token",
                    "6e86291e8372ff2a2260956d9b8aae1d763fbf315fa00fa31553b73ebf194267",
                ),
            ],
            payload_hash: EMPTY,
            canonical_hash: "067b36aa60031588cea4a4cde1f21215227a047690c72247f1d70b32fbbfad2b",
            signed_headers: "host;x-amz-date;x-amz-security-token",
            signature: "07ec1639c89043aa0e3e2de82b96708f198cceab042d4a97044c66dd9f74e7f8",
        },
    ] {
        check(&SUITE, &case);
    }
}
