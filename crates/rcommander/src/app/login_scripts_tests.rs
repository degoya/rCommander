use rc_engine::{
    Command, LoginScriptId, LoginScriptInfo, Pattern, ScriptSecretLabel, ScriptSecretRef, Step,
    login_script::TEMPLATES,
};

use super::*;

fn saved(steps: Vec<Step>) -> LoginScriptInfo {
    LoginScriptInfo {
        id: LoginScriptId(7),
        name: "sudo".into(),
        steps,
        step_timeout_ms: 15_000,
        total_timeout_ms: 120_000,
        secrets: vec![ScriptSecretLabel {
            id: 3,
            label: "root".into(),
        }],
        connections: Vec::new(),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

/// `script` as the engine lists it, chosen in the editor.
fn show(editor: &mut Editor, script: LoginScriptInfo) {
    let id = script.id;
    editor.apply(Message::Listed(Ok(vec![script])));
    editor.apply(Message::Select(id));
}

#[test]
fn an_invalid_pattern_shows_at_its_field_and_is_not_saved() {
    let mut editor = Editor::default();
    editor.apply(Message::Name("sudo".into()));
    editor.apply(Message::Add(StepKind::WaitFor));
    editor.apply(Message::Text(0, "(?i)password(".into()));
    assert_eq!(editor.draft.steps[0].error, Some(draft::PATTERN_INVALID));
    assert!(matches!(editor.apply(Message::Save), Action::None));
    assert_eq!(
        editor.error.as_deref(),
        Some("login_script_pattern_invalid")
    );

    editor.apply(Message::Text(0, "(?i)password.*:".into()));
    assert_eq!(editor.draft.steps[0].error, None);
    let Action::Save(_, Command::CreateLoginScript { script }) = editor.apply(Message::Save) else {
        panic!("a create");
    };
    assert_eq!(script.name, "sudo");
    assert_eq!(
        script.steps,
        [Step::WaitFor {
            pattern: Pattern::new("(?i)password.*:").expect("pattern"),
            timeout_ms: None
        }]
    );
}

#[test]
fn a_bad_number_is_not_saved_either() {
    let mut editor = Editor::default();
    editor.apply(Message::Name("x".into()));
    editor.apply(Message::Add(StepKind::Sleep));
    editor.apply(Message::Sleep(0, "soon".into()));
    assert!(matches!(editor.apply(Message::Save), Action::None));
    assert_eq!(
        editor.error.as_deref(),
        Some("login_script_timeout_invalid")
    );
}

#[test]
fn a_template_fills_the_form_and_saves_as_its_steps() {
    let mut editor = Editor::default();
    editor.apply(Message::Template("sudo_i"));
    assert_eq!(editor.draft.steps.len(), 4);
    assert!(!editor.draft.name.is_empty());
    let Action::Save(_, Command::CreateLoginScript { script }) = editor.apply(Message::Save) else {
        panic!("a create");
    };
    assert_eq!(script.steps, TEMPLATES[0].script().steps);
}

#[test]
fn steps_are_added_moved_and_removed() {
    let mut editor = Editor::default();
    for kind in [StepKind::SendLine, StepKind::Sleep, StepKind::SendSecret] {
        editor.apply(Message::Add(kind));
    }
    editor.apply(Message::Up(2));
    editor.apply(Message::Down(0));
    let kinds: Vec<StepKind> = editor.draft.steps.iter().map(|row| row.kind).collect();
    assert_eq!(
        kinds,
        [StepKind::SendSecret, StepKind::SendLine, StepKind::Sleep]
    );
    editor.apply(Message::Remove(1));
    editor.apply(Message::Up(0));
    editor.apply(Message::Down(1));
    editor.apply(Message::Remove(9));
    let kinds: Vec<StepKind> = editor.draft.steps.iter().map(|row| row.kind).collect();
    assert_eq!(kinds, [StepKind::SendSecret, StepKind::Sleep]);
}

#[test]
fn a_saved_script_offers_its_secrets_and_updates_on_save() {
    let mut editor = Editor::default();
    let prompt = Step::WaitFor {
        pattern: Pattern::new("(?i)password.*:").expect("pattern"),
        timeout_ms: None,
    };
    let steps = vec![
        prompt.clone(),
        Step::SendSecret {
            source: ScriptSecretRef::Stored { id: 3 },
            newline: true,
        },
    ];
    show(&mut editor, saved(steps));
    assert_eq!(editor.scripts.len(), 1);
    assert_eq!(editor.draft.steps[1].source, SourceChoice::Stored(3));
    editor.apply(Message::Source(1, SourceChoice::ConnectionPassword));
    let Action::Save(_, Command::UpdateLoginScript { id, patch }) = editor.apply(Message::Save)
    else {
        panic!("an update");
    };
    assert_eq!(id, LoginScriptId(7));
    assert_eq!(
        patch.steps,
        Some(vec![
            prompt,
            Step::SendSecret {
                source: ScriptSecretRef::ConnectionPassword,
                newline: true
            }
        ])
    );
}

#[test]
fn a_typed_secret_is_never_in_debug_and_leaves_with_the_store() {
    let mut editor = Editor::default();
    editor.apply(Message::SecretValue("hunter2-typed".into()));
    assert!(matches!(editor.apply(Message::StoreSecret), Action::None));
    assert_eq!(editor.error.as_deref(), Some("login_script_not_saved"));

    show(&mut editor, saved(Vec::new()));
    editor.apply(Message::SecretLabel("root".into()));
    let message = Message::SecretValue("hunter2-typed".into());
    assert!(!format!("{message:?}").contains("hunter2"));
    editor.apply(message);
    assert!(!format!("{editor:?}").contains("hunter2"));
    let action = editor.apply(Message::StoreSecret);
    assert!(!format!("{action:?}").contains("hunter2"));
    let Action::Dispatch(Command::SetLoginScriptSecret {
        script_id, label, ..
    }) = action
    else {
        panic!("a store");
    };
    assert_eq!((script_id, label.as_str()), (LoginScriptId(7), "root"));
    assert!(
        matches!(editor.apply(Message::StoreSecret), Action::None),
        "one at a time"
    );
    editor.apply(Message::SecretStored(Ok(saved(Vec::new()))));
    assert!(editor.secret_label.is_empty());
    assert!(rc_vault::ExposeSecret::expose_secret(&editor.secret_value).is_empty());
}

#[test]
fn the_test_run_takes_the_sample_with_its_escapes() {
    let mut editor = Editor::default();
    editor.apply(Message::Template("sudo_i"));
    editor.apply(Message::Sample(r"$ sudo -i\r\n\e[1mPassword:\e[0m ".into()));
    let Action::Rehearse(script, sample) = editor.apply(Message::Rehearse) else {
        panic!("a test run");
    };
    assert_eq!(script.steps.len(), 4);
    assert_eq!(sample, "$ sudo -i\r\n\u{1b}[1mPassword:\u{1b}[0m ");
}

#[test]
fn escapes_and_lines() {
    assert_eq!(unescape(r"a\\n\x\"), "a\\n\\x\\");
    assert_eq!(view::line_of("a\nb\nc", 0), 1);
    assert_eq!(view::line_of("a\nb\nc", 3), 2);
    assert_eq!(view::line_of("a\nb\nc", 99), 3);
}

#[test]
fn every_message_without_a_target_changes_nothing() {
    let mut editor = Editor::default();
    for message in [
        Message::Delete,
        Message::RemoveSecret(1),
        Message::Text(4, "x".into()),
        Message::Select(LoginScriptId(1)),
        Message::Template("no_such_template"),
    ] {
        assert!(matches!(editor.apply(message), Action::None));
    }
    assert_eq!(editor.draft, Draft::default());
}

/// Every template sends its secret to a password prompt: no warning (RC-050-13).
#[test]
fn the_templates_warn_nowhere() {
    for template in TEMPLATES {
        let draft = Draft::from_template(template);
        for at in 0..draft.steps.len() {
            assert_eq!(draft.secret_warning(at), None, "{} step {at}", template.id);
        }
    }
}

/// A secret after a root prompt's "Wait for" - the fifth step the owner's script had - is
/// warned about, one without a "Wait for" before it too; a password or passphrase prompt is not.
#[test]
fn a_secret_without_a_password_prompt_before_it_is_warned_about() {
    let mut draft = Draft::from_template(&TEMPLATES[0]);
    draft.steps.push(StepRow::new(StepKind::SendSecret));
    let last = draft.steps.len() - 1;
    assert_eq!(draft.secret_warning(last), Some(SecretWarning::NoPrompt));

    let mut lone = Draft::default();
    lone.steps.push(StepRow::new(StepKind::SendSecret));
    assert_eq!(lone.secret_warning(0), Some(SecretWarning::NoWait));
    lone.steps.insert(0, StepRow::new(StepKind::SendText));
    assert_eq!(lone.secret_warning(1), Some(SecretWarning::NoWait));

    for pattern in [
        "(?i)passphrase",
        "(?i)passw",
        "(?i)verification code",
        "PIN:",
    ] {
        let mut wait = StepRow::new(StepKind::WaitFor);
        wait.set_text(pattern.to_owned());
        lone.steps[0] = wait;
        assert_eq!(lone.secret_warning(1), None, "{pattern}");
    }
    assert_eq!(lone.secret_warning(0), None, "a Wait for is no secret");
}

/// The editor warns until the setting is read as off.
#[test]
fn the_setting_switches_the_warning() {
    let (mut editor, _) = Editor::open();
    assert!(editor.warn_prompt);
    editor.apply(Message::WarnPrompt(false));
    assert!(!editor.warn_prompt);
}

/// RC-130-38: a secret stored or removed below the steps brings the script back as the engine
/// keeps it; the form takes its secrets and keeps what was edited and not saved yet.
#[test]
fn a_changed_secret_keeps_the_unsaved_form() {
    let mut editor = Editor::default();
    show(&mut editor, saved(vec![Step::SendLine]));
    editor.apply(Message::Name("sudo on web".into()));
    editor.apply(Message::StepTimeout("9000".into()));
    editor.apply(Message::Add(StepKind::SendSecret));

    let mut stored = saved(vec![Step::SendLine]);
    stored.secrets.push(ScriptSecretLabel {
        id: 4,
        label: "sudo".into(),
    });
    editor.apply(Message::SecretStored(Ok(stored.clone())));
    assert_eq!(
        editor.draft.secrets.len(),
        2,
        "the new secret can be chosen"
    );
    assert_eq!(editor.draft.name, "sudo on web");
    assert_eq!(editor.draft.step_timeout, "9000");
    assert_eq!(editor.draft.steps.len(), 2, "the new step stays");
    assert_eq!(editor.scripts[0].secrets.len(), 2, "the list knows it too");

    // The answer for a script no longer in the form changes the list alone.
    editor.apply(Message::New);
    editor.apply(Message::Name("another".into()));
    stored.secrets.clear();
    editor.apply(Message::SecretRemoved(Ok(stored)));
    assert_eq!(editor.draft.name, "another");
    assert_eq!(editor.draft.id, None);
    assert!(editor.scripts[0].secrets.is_empty());
}

/// RC-130-38: a deletion takes the script's secrets with it, so it is asked first; Keep, Escape
/// or another script drops the question.
#[test]
fn deleting_a_script_asks_first() {
    let mut editor = Editor::default();
    editor.apply(Message::Delete);
    assert!(!editor.asking, "nothing to delete yet");

    show(&mut editor, saved(vec![Step::SendLine]));
    assert!(matches!(editor.apply(Message::Delete), Action::None));
    assert!(editor.question().expect("asked").contains("sudo"));
    let escape: Chord = "Escape".parse().expect("a chord");
    let keep = editor.answer(&escape).expect("Escape answers");
    assert!(matches!(editor.apply(keep), Action::None));
    assert!(editor.question().is_none());
    assert!(editor.answer(&escape).is_none(), "Escape closes again");
    // A Yes that nobody was asked for deletes nothing.
    assert!(matches!(editor.apply(Message::Confirm(true)), Action::None));

    editor.apply(Message::Delete);
    editor.apply(Message::New);
    assert!(!editor.asking, "the question went with the script");

    editor.apply(Message::Select(LoginScriptId(7)));
    editor.apply(Message::Delete);
    assert!(matches!(
        editor.apply(Message::Confirm(true)),
        Action::Dispatch(Command::DeleteLoginScript {
            id: LoginScriptId(7)
        })
    ));
}

/// RC-130-38: a vault that is not open refuses the secret; it stays typed, the master password is
/// asked for below it, and once the vault is open the secret is stored.
#[test]
fn a_secret_waits_for_the_vault() {
    let mut editor = Editor::default();
    show(&mut editor, saved(Vec::new()));
    editor.apply(Message::SecretLabel("root".into()));
    editor.apply(Message::SecretValue("hunter2-typed".into()));
    editor.apply(Message::StoreSecret);
    editor.apply(Message::SecretStored(Err("vault_locked")));
    assert!(editor.vault.is_some(), "the vault's question");
    assert_eq!(editor.error, None);
    assert_eq!(editor.secret_label, "root", "still typed");

    let enter: Chord = "Enter".parse().expect("a chord");
    let submit = editor.answer(&enter).expect("Enter is the prompt's");
    assert!(
        matches!(editor.apply(submit), Action::None),
        "nothing typed"
    );
    editor.apply(Message::Vault(VaultMsg::Master("correct horse".into())));
    assert!(!format!("{editor:?}").contains("correct horse"));
    assert!(matches!(
        editor.apply(Message::Vault(VaultMsg::Submit)),
        Action::Dispatch(Command::UnlockVault { .. })
    ));
    editor.apply(Message::Vault(VaultMsg::Opened(Err(
        "vault_wrong_password",
    ))));
    assert!(editor.vault.is_some(), "asked again");
    let Action::Dispatch(Command::SetLoginScriptSecret { label, value, .. }) =
        editor.apply(Message::Vault(VaultMsg::Opened(Ok(()))))
    else {
        panic!("stored once the vault is open");
    };
    assert_eq!(label, "root");
    assert_eq!(value, SecretParam::from("hunter2-typed"));
    assert!(editor.vault.is_none());

    // Escape drops the prompt and keeps what is typed; any other refusal is an error.
    editor.apply(Message::SecretStored(Err("vault_absent")));
    let escape: Chord = "Escape".parse().expect("a chord");
    let cancel = editor.answer(&escape).expect("Escape is the prompt's");
    editor.apply(cancel);
    assert!(editor.vault.is_none());
    assert_eq!(editor.secret_label, "root");
    editor.apply(Message::StoreSecret);
    editor.apply(Message::SecretStored(Err(
        "login_script_secret_label_empty",
    )));
    assert!(editor.vault.is_none());
    assert!(editor.error.is_some());

    // The refusal for a script no longer in the form asks nothing: the secret is not its own.
    editor.apply(Message::StoreSecret);
    editor.apply(Message::New);
    editor.apply(Message::SecretStored(Err("vault_locked")));
    assert!(editor.vault.is_none());
    assert!(editor.error.is_some());
}
