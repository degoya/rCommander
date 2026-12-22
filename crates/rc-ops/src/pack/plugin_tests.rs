use super::plausible;
use crate::pack::write::{Member, MemberKind};

#[test]
fn the_limit_leaves_room_for_headers_and_nothing_more() {
    assert_eq!(plausible(0, &[]), 1 << 20);
    let member = Member {
        path: "/a".into(),
        name: "a".to_owned(),
        kind: MemberKind::File,
        size: 64 << 20,
        modified: None,
        mode: None,
        readonly: false,
    };
    let limit = plausible(0, std::slice::from_ref(&member));
    assert!(limit > 64 << 20);
    assert!(limit < 70 << 20);
    let endless = Member {
        size: u64::MAX,
        ..member
    };
    assert_eq!(plausible(1, &[endless]), u64::MAX);
}
