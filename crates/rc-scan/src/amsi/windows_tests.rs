use std::{io::Write, sync::Arc};

use crate::{Amsi, Reason, Sample, Scanned, Scanner, test_pattern};

const MIB: u64 = 1024 * 1024;

fn amsi() -> Amsi {
    Amsi::new("rCommander test", 100 * MIB)
}

async fn scan(amsi: &Amsi, bytes: Vec<u8>) -> Scanned {
    amsi.scan(Sample {
        name: "rc-scan-test.txt".to_owned(),
        unit: 1,
        bytes: Arc::new(bytes),
    })
    .await
}

fn loaded() -> bool {
    winsafe::HINSTANCE::GetModuleHandle(Some("amsi.dll")).is_ok()
}

/// Counts on a process of its own, as nextest gives every test.
#[tokio::test]
async fn amsi_is_in_the_process_only_after_the_first_question() {
    assert!(!loaded(), "amsi.dll came with the program");
    let amsi = Amsi::new("rCommander test", 10);
    amsi.close().await;
    for (length, reason) in [(0, Reason::TooSmall), (11, Reason::TooLarge)] {
        assert_eq!(
            scan(&amsi, vec![b'x'; length]).await,
            Scanned::Unchecked(reason)
        );
    }
    assert!(!loaded(), "amsi.dll was loaded without a question");
    if amsi.info().await.is_ok() {
        assert!(loaded(), "a context without amsi.dll");
    }
}

/// The calls themselves in every Windows run on GitHub. A runner without a virus protection that
/// answers is no failure, but the run's summary says so. On another computer nothing is asked: its
/// protection is not the tests' business.
#[tokio::test]
async fn the_runners_protection_answers_or_the_run_says_why() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        println!("not asked: no runner of GitHub's");
        return;
    }
    let scanned = scan(&amsi(), b"A harmless text.\n".repeat(100)).await;
    let line = match &scanned {
        Scanned::Clear => "AMSI answered: no finding in a harmless text.".to_owned(),
        Scanned::Unchecked(reason) => format!(
            "**AMSI was not exercised on this runner**: a harmless text is not checked, `{}`.",
            reason.code()
        ),
        Scanned::Found { policy, .. } => {
            format!("AMSI reports a harmless text (an administrator's rule: {policy}).")
        }
    };
    println!("{line}");
    if let Some(summary) = std::env::var_os("GITHUB_STEP_SUMMARY") {
        let mut summary = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(summary)
            .expect("the run's summary");
        writeln!(summary, "{line}\n").expect("writes");
    }
}

#[tokio::test]
#[ignore = "needs a virus protection that is switched on; it reports the harmless test pattern"]
async fn the_test_pattern_is_a_finding_and_a_harmless_text_is_none() {
    let amsi = amsi();
    assert_eq!(
        scan(&amsi, test_pattern()).await,
        Scanned::Found {
            name: None,
            policy: false
        }
    );
    let harmless = b"A harmless text.\n".repeat(100);
    assert_eq!(scan(&amsi, harmless).await, Scanned::Clear);
}
