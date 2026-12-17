use super::*;

fn switches_of(args: &[&str]) -> Vec<OsString> {
    switches(args.iter().map(OsString::from))
}

/// A restart after an update or a lost graphics device brings the tabs back: the paths of the
/// first start would cover them.
#[test]
fn a_restart_keeps_the_switches_and_drops_the_paths() {
    assert!(switches_of(&[]).is_empty());
    assert!(switches_of(&["/data", "C:\\Left", ""]).is_empty());
    assert!(switches_of(&["--", "-draft", "mcp"]).is_empty());
    assert_eq!(
        switches_of(&["/data", "--one=a b", "/more", "-v"]),
        ["--one=a b", "-v"]
    );
}
