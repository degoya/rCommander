use super::*;

/// Every element's path and text.
fn read(body: &str) -> Result<Vec<(String, String)>, Failure> {
    let mut found = Vec::new();
    walk(body.as_bytes(), |path, text| {
        found.push((path.join("/"), text.to_owned()));
        Ok(())
    })?;
    Ok(found)
}

#[test]
fn elements_come_with_their_path_and_text() {
    let found = read("\n <?xml version=\"1.0\"?><x:a xmlns:x=\"u\"><b>1 &amp; &#50;<![CDATA[<3>]]></b><c/></x:a>")
        .expect("well-formed");
    let wanted = [("a/b", "1 & 2<3>"), ("a/c", ""), ("a", "")];
    let wanted: Vec<_> = wanted
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect();
    assert_eq!(found, wanted);
}

#[test]
fn a_doctype_and_its_entities_are_refused() {
    let bomb = "<!DOCTYPE a [<!ENTITY x \"yy\">]><a>&x;</a>";
    assert_eq!(read(bomb), Err(bad_answer()));
    assert_eq!(root(bomb.as_bytes()), None);
    assert_eq!(read("<a>&x;</a>"), Err(bad_answer()));
}

#[test]
fn depth_text_and_count_have_limits() {
    let deep = |levels: usize| format!("{}{}", "<a>".repeat(levels), "</a>".repeat(levels));
    assert!(read(&deep(MAX_DEPTH)).is_ok());
    assert_eq!(read(&deep(MAX_DEPTH + 1)), Err(bad_answer()));
    let long = |length: usize| format!("<a>{}</a>", "x".repeat(length));
    assert!(read(&long(MAX_TEXT)).is_ok());
    assert_eq!(read(&long(MAX_TEXT + 1)), Err(bad_answer()));
    let many = |count: usize| format!("<a>{}</a>", "<b/>".repeat(count));
    assert!(read(&many(MAX_ELEMENTS - 1)).is_ok());
    assert_eq!(read(&many(MAX_ELEMENTS)), Err(bad_answer()));
}

#[test]
fn what_is_cut_off_or_no_xml_is_refused() {
    for body in ["", "   ", "hello", "<a><b>1</b>", "<a></b>", "{\"a\":1}"] {
        assert_eq!(read(body), Err(bad_answer()), "{body}");
    }
    assert_eq!(walk(b"<a>\xff</a>", |_, _| Ok(())), Err(bad_answer()));
}

#[test]
fn text_is_escaped() {
    assert_eq!(escaped("<\"a\" & b>"), "&lt;\"a\" &amp; b&gt;");
}
