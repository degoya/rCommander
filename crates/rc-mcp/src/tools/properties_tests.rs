//! The properties tools against a real engine on a temporary folder.

use serde_json::json;
use tempfile::TempDir;

use super::{parse_mode, parse_time};
use crate::McpContext;
use crate::test_support::{Fixture, call, connect};

/// `root/` with `dir/inner.txt` (3 bytes), `top.txt` (5 bytes) and `.ssh/id_ed25519`.
async fn setup() -> (TempDir, McpContext) {
    let fixture = Fixture::new();
    let root = fixture.root();
    std::fs::create_dir(root.join("dir")).expect("dir");
    std::fs::write(root.join("dir").join("inner.txt"), b"abc").expect("inner");
    std::fs::write(root.join("top.txt"), b"hello").expect("top");
    std::fs::create_dir(root.join(".ssh")).expect(".ssh");
    std::fs::write(root.join(".ssh").join("id_ed25519"), b"key").expect("key");
    let built = fixture.build().await;
    (built.root, built.context)
}

#[tokio::test]
async fn files_properties_and_files_dir_size_read_metadata() {
    let (_root, context) = setup().await;
    let client = connect(&context).await;
    let stat = call(
        &client,
        "files_properties",
        json!({ "paths": ["dir", "top.txt"], "count": true }),
    )
    .await;
    assert_eq!(stat["kind"], "properties", "{stat}");
    assert_eq!(stat["items"][0]["usage"]["bytes"], 3, "{stat}");
    assert_eq!(stat["items"][1]["entry"]["size"], 5, "{stat}");
    assert_eq!(stat["total"]["bytes"], 8, "{stat}");
    assert_eq!(stat["capabilities"]["links"]["hardlink"], true, "{stat}");

    let sizes = call(&client, "files_dir_size", json!({ "paths": ["dir"] })).await;
    assert_eq!(sizes["kind"], "dir_sizes", "{sizes}");
    assert_eq!(sizes["total"]["files"], 1, "{sizes}");
}

#[tokio::test]
async fn files_set_attributes_takes_rfc3339_and_refuses_keys() {
    let (root, context) = setup().await;
    let client = connect(&context).await;
    let answer = call(
        &client,
        "files_set_attributes",
        json!({ "paths": ["top.txt"], "modified": "2020-01-02T03:04:05Z", "readonly": true }),
    )
    .await;
    assert_eq!(answer["kind"], "attributes_set", "{answer}");
    assert_eq!(answer["changed"], 1, "{answer}");
    let meta = std::fs::metadata(root.path().join("top.txt")).expect("meta");
    assert!(meta.permissions().readonly());
    let bad = call(
        &client,
        "files_set_attributes",
        json!({ "paths": ["top.txt"], "modified": "yesterday" }),
    )
    .await;
    assert_eq!(bad["code"], "property_invalid", "{bad}");
    let key = call(
        &client,
        "files_set_attributes",
        json!({ "paths": [".ssh/id_ed25519"], "readonly": false }),
    )
    .await;
    assert_eq!(key["code"], "sensitive_path", "{key}");
    let tree = call(
        &client,
        "files_set_attributes",
        json!({ "paths": [".ssh"], "recursive": true, "readonly": false }),
    )
    .await;
    assert_eq!(tree["code"], "sensitive_path", "{tree}");
}

/// RC-080-66: a mode writable by the group asks as a destructive call does; one that is not
/// runs without a question.
#[tokio::test]
async fn files_set_attributes_with_g_w_asks() {
    let built = Fixture::new().with_codes().build().await;
    std::fs::write(built.root.path().join("top.txt"), b"hello").expect("top");
    let client = connect(&built.context).await;
    let shared = json!({ "paths": ["top.txt"], "mode": "664" });
    let asked = call(&client, "files_set_attributes", shared.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    assert_eq!(asked["class"], "destructive", "{asked}");
    let mut confirmed = shared;
    confirmed["confirmation"] = asked["confirmation"].clone();
    let ran = call(&client, "files_set_attributes", confirmed).await;
    assert!(ran.get("confirmation_required").is_none(), "{ran}");

    let own = call(
        &client,
        "files_set_attributes",
        json!({ "paths": ["top.txt"], "mode": "644" }),
    )
    .await;
    assert!(own.get("confirmation_required").is_none(), "{own}");
}

/// RC-120-24: without paths the call takes the panel's selection, and the guards judge it as
/// they judge named entries.
#[tokio::test]
async fn files_set_attributes_judges_the_selection_it_takes() {
    let fixture = Fixture::new();
    std::fs::write(fixture.root().join("server.pem"), b"key").expect("key");
    let built = fixture.build().await;
    let client = connect(&built.context).await;
    let selected = call(
        &client,
        "toggle_selection",
        json!({ "names": ["server.pem"] }),
    )
    .await;
    assert!(selected.get("code").is_none(), "{selected}");
    let taken = call(
        &client,
        "files_set_attributes",
        json!({ "paths": [], "readonly": true }),
    )
    .await;
    assert_eq!(taken["code"], "sensitive_path", "{taken}");
    let meta = std::fs::metadata(built.root.path().join("server.pem")).expect("meta");
    assert!(!meta.permissions().readonly(), "unchanged");
}

#[tokio::test]
async fn files_create_link_makes_a_hard_link_but_never_to_a_key() {
    let (root, context) = setup().await;
    let client = connect(&context).await;
    let answer = call(
        &client,
        "files_create_link",
        json!({ "target": "top.txt", "link": "again.txt", "kind": "hardlink" }),
    )
    .await;
    assert_eq!(answer["kind"], "link_created", "{answer}");
    assert_eq!(
        std::fs::read(root.path().join("again.txt")).expect("read"),
        b"hello"
    );
    let taken = call(
        &client,
        "files_create_link",
        json!({ "target": "top.txt", "link": "again.txt", "kind": "hardlink" }),
    )
    .await;
    assert_eq!(taken["code"], "already_exists", "{taken}");
    for (target, link) in [(".ssh/id_ed25519", "copy"), ("top.txt", ".ssh/planted")] {
        let refused = call(
            &client,
            "files_create_link",
            json!({ "target": target, "link": link, "kind": "hardlink" }),
        )
        .await;
        assert_eq!(refused["code"], "sensitive_path", "{refused}");
    }
    assert!(!root.path().join("copy").exists());
}

#[tokio::test]
async fn files_set_comment_writes_descript_ion() {
    let (root, context) = setup().await;
    let client = connect(&context).await;
    let answer = call(
        &client,
        "files_set_comment",
        json!({ "path": "top.txt", "comment": "greeting" }),
    )
    .await;
    assert_eq!(answer["comment"], "greeting", "{answer}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("descript.ion")).expect("read"),
        "top.txt greeting\r\n"
    );
    let stat = call(&client, "files_properties", json!({ "paths": ["top.txt"] })).await;
    assert_eq!(stat["items"][0]["comment"], "greeting", "{stat}");
}

#[test]
fn times_and_modes_parse() {
    assert!(parse_time("now").is_some());
    assert_eq!(
        parse_time("1970-01-01T00:00:10Z"),
        Some(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10))
    );
    assert_eq!(parse_time("2026-13-01"), None);
    assert_eq!(parse_mode("644"), Some(0o644));
    assert_eq!(parse_mode("0755"), Some(0o755));
    assert_eq!(parse_mode("8"), None);
    assert_eq!(parse_mode("17777"), None);
    // Through MCP: no set-uid, set-gid or sticky bit, and nothing everyone may write.
    assert_eq!(parse_mode("4755"), None);
    assert_eq!(parse_mode("2755"), None);
    assert_eq!(parse_mode("1777"), None);
    assert_eq!(parse_mode("777"), None);
    assert_eq!(parse_mode("666"), None);
    assert_eq!(parse_mode("775"), Some(0o775));
    // Writable by the group is taken; the gate asks (RC-080-66).
    assert_eq!(parse_mode("664"), Some(0o664));
}

/// A JPEG whose EXIF block names its camera: IFD0 with `Make` = "Canon".
fn photo() -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x010Fu16.to_le_bytes());
    tiff.extend(2u16.to_le_bytes());
    tiff.extend(6u32.to_le_bytes());
    // The value after the header (8), the count (2), one entry (12) and the next IFD (4).
    tiff.extend(26u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(b"Canon\0");
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg.extend(u16::try_from(tiff.len() + 8).expect("small").to_be_bytes());
    jpeg.extend(b"Exif\0\0");
    jpeg.extend(&tiff);
    jpeg.extend([0xFF, 0xD9]);
    jpeg
}

/// `files_properties` names a photo's EXIF fields (RC-100-99); a text file has none.
#[tokio::test]
async fn files_properties_names_a_photos_exif() {
    let (root, context) = setup().await;
    std::fs::write(root.path().join("photo.jpg"), photo()).expect("photo");
    let client = connect(&context).await;
    let stat = call(
        &client,
        "files_properties",
        json!({ "paths": ["photo.jpg", "top.txt"] }),
    )
    .await;
    assert_eq!(stat["items"][0]["exif"]["camera"], "Canon", "{stat}");
    assert!(stat["items"][1].get("exif").is_none(), "{stat}");
}
