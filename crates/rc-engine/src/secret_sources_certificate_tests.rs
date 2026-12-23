//! A secret source's server with a certificate nobody trusts (RC-130-11): the person is asked,
//! an agent learns the code and never which server it is.

use rc_remote::{
    ftp::fingerprint,
    testkit::https::{HttpsServer, TlsGroup},
};

use super::test_setup::{SOURCE, Setup, TOKEN, asking_bed, drain};
use crate::{
    CertificateAnswer, CertificateError, Command, ConnectionDraft, ConnectionKind, EngineError,
    EngineEvent, Outcome, read_guard::as_mcp,
};

async fn setup(server: &HttpsServer) -> Setup {
    let setup = Setup::new(&asking_bed(), "", ConnectionKind::Ssh, 22).await;
    let address = format!("https://127.0.0.1:{}/", server.port);
    setup.save(&address, true, TOKEN).await.expect("approved");
    setup
}

fn asked(events: &[EngineEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, EngineEvent::CertificateQuestion { .. }))
}

/// Nothing `error` says, its `Debug` included, names the server.
fn names_no_server(error: &EngineError, server: &HttpsServer) {
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(!text.contains("127.0.0.1"), "{text}");
        assert!(!text.contains(&server.port.to_string()), "{text}");
        assert!(!text.contains(&fingerprint(&server.certificate)), "{text}");
        assert!(!text.contains("FTPS"), "{text}");
    }
}

#[tokio::test]
async fn an_agent_is_told_the_code_and_no_server() {
    let server = HttpsServer::start(TlsGroup::X25519).await;
    let setup = setup(&server).await;
    let mut events = setup.engine.subscribe();
    let error = as_mcp(setup.secret(false)).await.expect_err("not trusted");
    assert_eq!(error.code(), "certificate_unknown", "{error}");
    names_no_server(&error, &server);
    // Even a call that would announce asks nobody for an agent.
    let error = as_mcp(setup.secret(true)).await.expect_err("not trusted");
    names_no_server(&error, &server);
    assert!(!asked(&drain(&mut events)));
    assert!(setup.engine.certificate_questions().is_empty());
}

#[tokio::test]
async fn the_person_is_asked_about_the_server() {
    let server = HttpsServer::start(TlsGroup::X25519).await;
    let setup = setup(&server).await;
    let mut events = setup.engine.subscribe();
    let error = setup.secret(true).await.expect_err("not trusted");
    assert_eq!(error.code(), "certificate_unknown", "{error}");
    names_no_server(&error, &server);
    assert!(asked(&drain(&mut events)));
    let questions = setup.engine.certificate_questions();
    let [question] = questions.as_slice() else {
        panic!("one question, got {questions:?}");
    };
    assert_eq!(
        (question.host.as_str(), question.port),
        ("127.0.0.1", server.port)
    );
    let EngineError::Certificate(CertificateError::Source { question: id, .. }) = error else {
        panic!("a source's certificate");
    };
    assert_eq!(id, Some(question.id), "the window finds its question");

    // Trusted, an agent's list leaves it out, also after the address went.
    setup
        .engine
        .dispatch(Command::AnswerCertificate {
            question: question.id,
            answer: CertificateAnswer::TrustAndSave,
        })
        .await
        .expect("trusted");
    let list = || Command::ListCertificates { filter: None };
    let count = |outcome: Outcome| match outcome {
        Outcome::TrustedCertificates { certificates } => certificates.len(),
        other => panic!("a list, got {other:?}"),
    };
    let engine = &setup.engine;
    assert_eq!(count(engine.dispatch(list()).await.expect("list")), 1);
    assert_eq!(count(engine.dispatch_mcp(list()).await.expect("list")), 0);
    let source = SOURCE.to_owned();
    engine
        .dispatch(Command::DeleteSourceAccess { source })
        .await
        .expect("removed");
    assert_eq!(count(engine.dispatch_mcp(list()).await.expect("list")), 0);

    // A connection of the person's to the same server is read anyway.
    setup
        .db
        .create_connection(
            None,
            &ConnectionDraft {
                kind: ConnectionKind::Ftps,
                username: Some("tester".to_owned()),
                port: Some(i64::from(server.port)),
                ..ConnectionDraft::new("ftps", "127.0.0.1")
            },
        )
        .await
        .expect("create");
    assert_eq!(count(engine.dispatch_mcp(list()).await.expect("list")), 1);
}
