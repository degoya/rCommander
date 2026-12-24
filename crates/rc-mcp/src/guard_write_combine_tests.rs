//! RC-130-32: a file put together from its parts is judged by the name it really gets, right
//! before it is written, as a job's is.

use std::fs;

use rc_engine::{
    Command, PanelId,
    plugins::tree_testing::{FULL, FakeTree},
};
use serde_json::json;

use crate::test_support::{Fixture, call, call_confirmed};

/// The one part `hello`, whose CRC32 the `.crc` files below name.
const PART: &[u8] = b"hello";

/// A valid `.crc` file that names `name`, with a line that is not UTF-8.
fn crc(name: &str) -> Vec<u8> {
    let mut text = b"note=\xff\r\n".to_vec();
    text.extend(format!("filename={name}\r\nsize=5\r\ncrc32=3610A686\r\n").bytes());
    text
}

#[tokio::test]
async fn a_combined_file_is_judged_by_the_name_in_its_crc_file() {
    let fixture = Fixture::new();
    let at = |rel: &str| fixture.root().join(rel);
    fs::create_dir(at("out")).expect("mkdir");
    for (stem, name) in [("a", ".bashrc"), ("b", "notes.txt")] {
        fs::write(at(&format!("{stem}.001")), PART).expect("part");
        fs::write(at(&format!("{stem}.crc")), crc(name)).expect("crc");
    }
    let built = fixture.build().await;
    let client = built.client().await;
    let out = built.root.path().join("out");
    for path in ["a.001", "a.crc"] {
        let combine = json!({ "path": path, "target_dir": "out" });
        let refused = call(&client, "files_combine", combine).await;
        assert_eq!(refused["code"], "protected_target", "{path}: {refused}");
    }
    assert_eq!(fs::read_dir(&out).expect("out").count(), 0);

    let combine = json!({ "path": "b.001", "target_dir": "out" });
    let made = call(&client, "files_combine", combine).await;
    assert!(made.get("code").is_none(), "{made}");
    assert_eq!(fs::read(out.join("notes.txt")).expect("made"), PART);
}

/// The `.crc` file is read where the parts lie, and the file goes beside them.
#[tokio::test]
async fn parts_on_another_backend_are_judged_the_same() {
    let built = Fixture::new().with_codes().build().await;
    let fake = FakeTree::planted(&built.engine, FULL);
    fake.dir("/p")
        .file("/p/a.001", PART)
        .file("/p/a.crc", &crc(".bashrc"))
        .file("/p/b.001", PART)
        .file("/p/b.crc", &crc("notes.txt"));
    let shown = Command::Navigate {
        panel: Some(PanelId::Left),
        path: "mem:///p".to_owned(),
    };
    built.engine.dispatch(shown).await.expect("the tree");
    let client = built.client().await;
    let combine = json!({ "panel": "left", "path": "a.001" });
    let refused = call_confirmed(&client, "files_combine", combine).await;
    assert_eq!(refused["code"], "protected_target", "{refused}");
    assert!(!fake.has("/p/.bashrc"));

    let combine = json!({ "panel": "left", "path": "b.001" });
    let made = call_confirmed(&client, "files_combine", combine).await;
    assert!(made.get("code").is_none(), "{made}");
    assert_eq!(fake.bytes("/p/notes.txt").as_deref(), Some(PART));
}
