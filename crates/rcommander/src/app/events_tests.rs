use super::plain_ftp_note;
use crate::i18n::t;

/// The warning that a password crossed in clear and the account it was lent for are both said:
/// the second event takes no line from the first (RC-130-11).
#[test]
fn a_plain_ftp_warning_keeps_the_lent_account() {
    let lent = t!("source_access.lent", name = "db01", account = "lent-admin");
    let warning = t!("ftp.plain_warning", name = "db01");
    let both = plain_ftp_note(Some(lent.clone()), "db01");
    assert!(both.contains(&lent) && both.contains(&warning), "{both}");
    assert_eq!(
        plain_ftp_note(Some(lent), "web"),
        t!("ftp.plain_warning", name = "web")
    );
    assert_eq!(plain_ftp_note(None, "db01"), warning);
}
