//! The decisions about FTPS certificates that wait for a person (RC-070-02), the counterpart of
//! the SSH host-key questions (`hostkeys.rs`).
//!
//! Every FTPS connection gets the certificate stored for its server and, once, the one a person
//! accepted for a single session ([`Engine::certificate_trust`]). A handshake the trust refused
//! fails the connection with `certificate_unknown`, `certificate_changed` or
//! `certificate_expired` - the fingerprint in the error - and becomes a [`CertificateQuestion`],
//! announced as [`EngineEvent::CertificateQuestion`] ([`Engine::certificate_refused`]). The GUI's
//! dialog answers it with `certificates.answer` (accept once, trust and save, cancel), and after
//! a yes the window runs its own connection again (RC-110-37); an MCP call is not repeated, the
//! agent calls again. An "accept once" is spent by the next connection.
//!
//! A changed certificate takes no yes at all: the stored one is removed first, on purpose and
//! apart (`certificates.remove`), and the next connection asks as for a new server. An expired
//! one that was trusted takes an "accept once", never a silent yes. Neither the answer nor the
//! removal has an MCP tool: an agent sees the coded error and lists the stored certificates.
//!
//! A plain FTP connection has no certificate, but its question is of the same kind: before its
//! `USER` and `PASS` cross the network unencrypted, a person allows it (RC-080-67,
//! `ftp.ask_plaintext`) - once ("accept once"), or for the server until rCommander ends ("trust
//! and save", [`Engine::plaintext_allowed`]); "cancel" sends nothing. rCommander's own rule:
//! Total Commander does not ask.

use rc_db::TrustedCertificate;
use rc_remote::{
    ftp::{
        CertificateInfo, CertificateRejection, CertificateVerdict, PinnedCertificates,
        certificate_verdict, describe_certificate, unix_now,
    },
    hostkey::normalize_host,
};
use serde::{Deserialize, Serialize};

use crate::{
    Engine, EngineError, EngineEvent,
    question_desk::{Question, QuestionDesk},
};

/// A certificate a person has to decide about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateQuestion {
    /// The id the answer names.
    pub id: u64,
    /// The host as the connection named it (lower case).
    pub host: String,
    pub port: u16,
    /// SHA-256 of the presented certificate, `AB:CD:...`.
    pub fingerprint: String,
    /// Why the system roots refused it; empty when they vouched for it (a changed certificate).
    pub reason: String,
    /// Subject, issuer and validity; `None` for a certificate that does not parse.
    pub info: Option<CertificateInfo>,
    pub kind: CertificateQuestionKind,
}

/// Why the certificate needs a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CertificateQuestionKind {
    /// Nothing is stored for this server: the first-contact dialog.
    Unknown,
    /// Another certificate is stored: a hard stop; only removing the stored one goes on.
    Changed { stored: TrustedCertificate },
    /// The stored certificate, past its validity: a warning; "accept once" or cancel.
    Expired { stored: TrustedCertificate },
    /// A plain FTP connection would send its password unencrypted: asked before it does.
    Plaintext,
}

/// The "fingerprint" of a plain FTP connection's question and of its "accept once" grant.
pub(crate) const PLAINTEXT_GRANT: &str = "plaintext";

/// The person's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificateAnswer {
    /// Accept exactly this certificate for the next session to this server, store nothing.
    AcceptOnce,
    /// Store it as the server's trusted certificate.
    TrustAndSave,
    /// Do not connect.
    Cancel,
}

/// Why a certificate decision failed; each with a stable code.
#[derive(Debug, thiserror::Error)]
pub enum CertificateError {
    /// The server's certificate is not trusted yet. The fingerprint is public - it is what a
    /// person compares - and only the app can trust it.
    #[error(
        "the server {host}:{port} presented a certificate that is not trusted ({fingerprint}); \
         a person has to decide about it in the rCommander window"
    )]
    Unknown {
        host: String,
        port: u16,
        fingerprint: String,
    },
    /// Another certificate is stored for the server: stopped.
    #[error(
        "the server {host}:{port} presented another certificate ({fingerprint}) than the \
         stored one ({stored_fingerprint}); the connection is stopped, only a person can remove \
         the stored certificate in the rCommander window"
    )]
    Changed {
        host: String,
        port: u16,
        fingerprint: String,
        stored_fingerprint: String,
    },
    /// The stored certificate's validity ended.
    #[error(
        "the trusted certificate of the server {host}:{port} ({fingerprint}) has expired; a \
         person has to decide about it in the rCommander window"
    )]
    Expired {
        host: String,
        port: u16,
        fingerprint: String,
    },
    /// The certificate of a secret source's server (RC-130-11), under the code of the three above:
    /// without the server's name, which only the person knows. `question` is the open one the
    /// window shows, for the person's own call.
    #[error(
        "the certificate of the secret source {name} is refused ({code}); a person has to decide \
         about it in the rCommander window"
    )]
    Source {
        name: String,
        code: &'static str,
        question: Option<u64>,
    },
    /// A plain FTP connection waits for a person to allow its password in clear.
    #[error(
        "the FTP server {host}:{port} is not encrypted; a person has to allow sending the \
         password in clear in the rCommander window"
    )]
    Plaintext { host: String, port: u16 },
    /// No open certificate question has this id.
    #[error("no open certificate question {question}")]
    QuestionNotFound { question: u64 },
    /// "Trust and save" for a certificate whose subject and validity cannot be read.
    #[error("the certificate cannot be read; it can be accepted once, not stored")]
    Unreadable,
    /// No trusted certificate has this id.
    #[error("no trusted certificate {id}")]
    NotFound { id: i64 },
}

impl CertificateError {
    /// Every code. `certificate_unknown` is also the FTP client's own.
    pub const ALL_CODES: &[&str] = &[
        "certificate_unknown",
        "certificate_changed",
        "certificate_expired",
        "ftp_plaintext_unconfirmed",
        "certificate_question_not_found",
        "certificate_unreadable",
        "trusted_certificate_not_found",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown { .. } => rc_remote::ftp::CERTIFICATE_UNKNOWN,
            Self::Changed { .. } => "certificate_changed",
            Self::Expired { .. } => "certificate_expired",
            Self::Source { code, .. } => code,
            Self::Plaintext { .. } => "ftp_plaintext_unconfirmed",
            Self::QuestionNotFound { .. } => "certificate_question_not_found",
            Self::Unreadable => "certificate_unreadable",
            Self::NotFound { .. } => "trusted_certificate_not_found",
        }
    }
}

/// The open certificate questions and the "accept once" grants not used yet.
pub(crate) type CertificateDesk = QuestionDesk<CertificateQuestion>;

impl Question for CertificateQuestion {
    fn id(&self) -> u64 {
        self.id
    }

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    /// The same server, certificate and kind; the reason and details the first one had stay.
    fn same_as(&self, other: &Self) -> bool {
        self.host == other.host
            && self.port == other.port
            && self.fingerprint == other.fingerprint
            && self.kind == other.kind
    }

    fn grant(&self) -> (&str, u16, &str) {
        (&self.host, self.port, &self.fingerprint)
    }
}

impl Engine {
    /// The trust of a new FTPS session to `host` on `port`: the certificate stored for it and the
    /// "accept once" waiting for it (spent here), and the stored row's id.
    ///
    /// # Errors
    ///
    /// The database fails.
    pub(crate) async fn certificate_trust(
        &self,
        host: &str,
        port: u16,
    ) -> Result<(PinnedCertificates, Option<i64>), EngineError> {
        let host = normalize_host(host);
        let stored = self.db()?.trusted_certificate_for(&host, port).await?;
        let id = stored.as_ref().map(|stored| stored.id);
        let once = self.inner.certificates.take_allowance_for(&host, port);
        Ok((PinnedCertificates::new(stored, once), id))
    }

    /// What a connection whose handshake refused `rejection` fails with: the coded error, after
    /// filing a [`CertificateQuestion`] for the GUI. Public so a test can file one.
    pub async fn certificate_refused(&self, rejection: CertificateRejection) -> EngineError {
        match self.certificate_question_for(&rejection).await {
            Ok(Some(question)) => question_error(&self.ask_about_certificate(question)),
            // Trusted meanwhile (another window stored it): no question, the plain refusal.
            Ok(None) => rc_remote::FtpError::CertificateUnknown(Box::new(rejection)).into(),
            Err(error) => error,
        }
    }

    /// As [`Engine::certificate_refused`] for the server of the secret source `name`: the error
    /// does not say which server it is, and a question is filed only when `ask` is set.
    pub(crate) async fn source_certificate_error(
        &self,
        name: String,
        rejection: CertificateRejection,
        ask: bool,
    ) -> EngineError {
        let question = match self.certificate_question_for(&rejection).await {
            Ok(question) => question,
            Err(error) => return error,
        };
        let code = match question.as_ref().map(|question| &question.kind) {
            Some(CertificateQuestionKind::Changed { .. }) => "certificate_changed",
            Some(CertificateQuestionKind::Expired { .. }) => "certificate_expired",
            _ => rc_remote::ftp::CERTIFICATE_UNKNOWN,
        };
        let question = question
            .filter(|_| ask)
            .map(|question| self.ask_about_certificate(question).id);
        EngineError::Certificate(CertificateError::Source {
            name,
            code,
            question,
        })
    }

    /// The question for `rejection`, not filed yet; `None` when it is trusted meanwhile.
    async fn certificate_question_for(
        &self,
        rejection: &CertificateRejection,
    ) -> Result<Option<CertificateQuestion>, EngineError> {
        let host = normalize_host(&rejection.host);
        let stored = self
            .db()?
            .trusted_certificate_for(&host, rejection.port)
            .await?;
        let kind = match certificate_verdict(stored.as_ref(), rejection, unix_now()) {
            CertificateVerdict::Unknown => CertificateQuestionKind::Unknown,
            CertificateVerdict::Changed { stored } => CertificateQuestionKind::Changed { stored },
            CertificateVerdict::Expired { stored } => CertificateQuestionKind::Expired { stored },
            CertificateVerdict::Trusted => return Ok(None),
        };
        Ok(Some(CertificateQuestion {
            id: 0,
            host,
            port: rejection.port,
            info: describe_certificate(&rejection.end_entity),
            fingerprint: rejection.fingerprint.clone(),
            reason: rejection.reason.clone(),
            kind,
        }))
    }

    /// Files `question` for the GUI, or finds the same one open already.
    fn ask_about_certificate(&self, question: CertificateQuestion) -> CertificateQuestion {
        let question = self.inner.certificates.ask(question);
        self.publish(EngineEvent::CertificateQuestion {
            question: Box::new(question.clone()),
        });
        question
    }

    /// Whether a plain FTP connection to `host` on `port` may send its password: allowed for the
    /// server until rCommander ends, or once (that grant spent here).
    pub(crate) fn plaintext_allowed(&self, host: &str, port: u16) -> bool {
        let host = normalize_host(host);
        self.inner.remotes.plaintext_allowed(&host, port)
            || self
                .inner
                .certificates
                .take_allowance(&host, port, PLAINTEXT_GRANT)
    }

    /// What a plain FTP connection to `host` on `port` fails with before its login: the coded
    /// error, after filing its question for the GUI. Public so a test can file one.
    pub fn plaintext_refused(&self, host: &str, port: u16) -> EngineError {
        let question = self.inner.certificates.ask(CertificateQuestion {
            id: 0,
            host: normalize_host(host),
            port,
            fingerprint: PLAINTEXT_GRANT.to_owned(),
            reason: String::new(),
            info: None,
            kind: CertificateQuestionKind::Plaintext,
        });
        let error = question_error(&question);
        self.publish(EngineEvent::CertificateQuestion {
            question: Box::new(question),
        });
        error
    }

    /// The certificate questions no one has answered yet, oldest first.
    #[must_use]
    pub fn certificate_questions(&self) -> Vec<CertificateQuestion> {
        self.inner.certificates.open()
    }
}

/// The error a connection fails with for `question`.
pub(crate) fn question_error(question: &CertificateQuestion) -> EngineError {
    let (host, port, fingerprint) = (
        question.host.clone(),
        question.port,
        question.fingerprint.clone(),
    );
    EngineError::Certificate(match &question.kind {
        CertificateQuestionKind::Unknown => CertificateError::Unknown {
            host,
            port,
            fingerprint,
        },
        CertificateQuestionKind::Changed { stored } => CertificateError::Changed {
            host,
            port,
            fingerprint,
            stored_fingerprint: stored.fingerprint_sha256.clone(),
        },
        CertificateQuestionKind::Expired { .. } => CertificateError::Expired {
            host,
            port,
            fingerprint,
        },
        CertificateQuestionKind::Plaintext => CertificateError::Plaintext { host, port },
    })
}

#[cfg(test)]
#[path = "certs_tests.rs"]
pub(crate) mod tests;
