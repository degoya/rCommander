use rc_engine::{ConnectionKind, RootFiles};

use super::super::{Edit, Field, Form};

fn form() -> Form {
    let mut form = Form::new(None);
    form.name = "web".to_owned();
    form.host = "example.org".to_owned();
    form
}

fn on(path: Option<&str>) -> RootFiles {
    RootFiles {
        enabled: true,
        server_path: path.map(str::to_owned),
    }
}

#[test]
fn the_option_is_off_and_its_path_shows_with_it() {
    let mut form = form();
    assert!(form.all_fields().contains(&Field::RootFiles));
    assert!(!form.all_fields().contains(&Field::RootServer));
    assert_eq!(form.root_change(), None);
    form.toggle(Field::RootFiles);
    assert!(form.dirty);
    assert!(form.all_fields().contains(&Field::RootServer));
    assert_eq!(form.root_change(), Some(on(None)));
    form.edit(Edit::RootServer(" /opt/sftp-server ".to_owned()));
    assert_eq!(form.root_change(), Some(on(Some("/opt/sftp-server"))));

    form.set_kind(ConnectionKind::Ftp);
    assert!(!form.all_fields().contains(&Field::RootFiles));
    assert_eq!(form.root_change(), None, "SSH only");
}

/// The password `sudo` may ask for has its field beside a key.
#[test]
fn a_key_login_shows_the_password_for_sudo() {
    let mut form = form();
    form.set_auth(rc_engine::AuthMethod::Key);
    assert!(!form.uses_script_password());
    form.toggle(Field::RootFiles);
    assert!(form.uses_script_password());
}

#[test]
fn a_path_that_is_none_stops_the_save_at_its_field() {
    let mut form = form();
    form.toggle(Field::RootFiles);
    form.edit(Edit::RootServer("/bin/sh -c id".to_owned()));
    let refused = form.plan().expect_err("refused");
    assert_eq!(refused, [(Field::RootServer, "root_server_path_invalid")]);
    form.toggle(Field::RootFiles);
    assert!(form.plan().is_ok(), "hidden, it holds nothing up");
    assert_eq!(form.root_change(), None);
}

#[test]
fn what_is_stored_never_replaces_what_was_typed() {
    let mut form = form();
    form.root.take_stored(&on(Some("/a")));
    assert!(form.root.enabled);
    assert_eq!(form.root_change(), None);
    form.edit(Edit::RootServer("/b".to_owned()));
    form.root.take_stored(&on(Some("/a")));
    assert_eq!(form.root_change(), Some(on(Some("/b"))));
    form.saved();
    assert_eq!(form.root_change(), None);
}
