//! What a tree of files asks (RC-120-41): the question arrives cleaned, the answer goes back, and
//! no plugin asks more often, with more options or for longer than the host allows.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use rc_plugin_api::filesystem::Prompt;

use super::{
    Asker,
    tests::{nobody, open, plugin},
};
use crate::{
    failure::codes,
    testbed::filesystem::{Export, FilesystemBed, choose, confirm, type_text},
};

/// A person who answers yes, the last option and `typed`, each after `after`; keeps what was asked.
#[derive(Default)]
struct Person {
    after: Duration,
    /// The option chosen instead of the last one.
    choose: Option<u32>,
    asked: Mutex<Vec<Prompt>>,
    options: Mutex<Vec<Prompt>>,
    default: Mutex<Option<String>>,
}

impl Person {
    async fn note(&self, question: Prompt) {
        self.asked.lock().expect("the questions").push(question);
        tokio::time::sleep(self.after).await;
    }

    fn asked(&self) -> Vec<Prompt> {
        self.asked.lock().expect("the questions").clone()
    }
}

#[async_trait]
impl Asker for Person {
    async fn confirm(&self, question: Prompt) -> bool {
        self.note(question).await;
        true
    }

    async fn choice(&self, question: Prompt, options: Vec<Prompt>) -> Option<u32> {
        let last = u32::try_from(options.len()).ok()?.checked_sub(1);
        *self.options.lock().expect("the options") = options;
        self.note(question).await;
        self.choose.or(last)
    }

    async fn text(&self, question: Prompt, default: Option<String>) -> Option<String> {
        *self.default.lock().expect("the default") = default;
        self.note(question).await;
        Some("typed".to_owned())
    }
}

/// `mkdir` of a tree whose `mkdir` is `body`, asked of `person`.
async fn mkdir(
    bed: FilesystemBed,
    body: String,
    person: &Arc<Person>,
) -> Result<(), rc_plugin_types::Failure> {
    let mut session = open(&plugin(&bed.body(Export::Mkdir, body))).await;
    let asker: Arc<dyn Asker> = Arc::<Person>::clone(person);
    session.mkdir(&asker, "/a").await
}

#[tokio::test]
async fn a_question_reaches_the_person_and_the_answer_the_plugin() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.sure");
    let person = Arc::new(Person::default());
    mkdir(bed, confirm(code, Some(1), Some(true)), &person)
        .await
        .expect("yes");
    assert_eq!(
        person.asked(),
        [Prompt {
            code: "tst.sure".to_owned(),
            params: Vec::new()
        }]
    );
}

#[tokio::test]
async fn nobody_answers_no_at_once() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.sure");
    let bed = bed.body(Export::Mkdir, confirm(code, Some(1), Some(false)));
    let mut session = open(&plugin(&bed)).await;
    session.mkdir(&nobody(), "/a").await.expect("told no");
}

#[tokio::test]
async fn the_ninth_question_of_a_call_is_not_put() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.sure");
    let person = Arc::new(Person::default());
    mkdir(bed, confirm(code, Some(20), None), &person)
        .await
        .expect("answered");
    assert_eq!(person.asked().len(), 8);
}

/// The next call asks anew.
#[tokio::test]
async fn the_count_is_per_call() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.sure");
    let bed = bed.body(Export::Mkdir, confirm(code, Some(8), Some(true)));
    let mut session = open(&plugin(&bed)).await;
    let person = Arc::new(Person::default());
    let asker: Arc<dyn Asker> = Arc::<Person>::clone(&person);
    for _ in 0..2 {
        session.mkdir(&asker, "/a").await.expect("eight yes");
    }
    assert_eq!(person.asked().len(), 16);
}

#[tokio::test]
async fn a_plugin_asking_without_end_ends_at_its_deadline() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.sure");
    let person = Arc::new(Person::default());
    let started = Instant::now();
    let stopped = mkdir(bed, confirm(code, None, None), &person)
        .await
        .expect_err("stopped");
    assert!(
        matches!(
            stopped.code(),
            Some(codes::PLUGIN_TIMED_OUT | codes::PLUGIN_OUT_OF_FUEL)
        ),
        "{stopped:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(person.asked().len(), 8);
}

/// The plugin has one second, the person takes longer.
#[tokio::test]
async fn the_persons_time_is_not_the_plugins() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.sure");
    let person = Arc::new(Person {
        after: Duration::from_millis(1_600),
        ..Person::default()
    });
    mkdir(bed, confirm(code, Some(1), Some(true)), &person)
        .await
        .expect("the wait was credited");
}

#[tokio::test]
async fn sixteen_options_are_offered_and_seventeen_are_not() {
    for (count, expected) in [(16, Some(15)), (17, None), (0, None)] {
        let mut bed = FilesystemBed::new();
        let code = bed.data(b"tst.which");
        let options = bed.prompts(code, count);
        let person = Arc::new(Person::default());
        mkdir(bed, choose(code, options, expected), &person)
            .await
            .expect("the answer it expects");
        assert_eq!(person.asked().len(), usize::from(expected.is_some()));
    }
}

#[tokio::test]
async fn an_answer_beside_the_options_is_none() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.which");
    let options = bed.prompts(code, 2);
    let person = Arc::new(Person {
        choose: Some(2),
        ..Person::default()
    });
    mkdir(bed, choose(code, options, None), &person)
        .await
        .expect("none");
}

#[tokio::test]
async fn placeholders_and_a_default_are_cleaned() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.name");
    let params = bed.placeholder("file", "a\u{202e}b\n");
    let default = bed.data("x\u{202e}".repeat(600).as_bytes());
    let person = Arc::new(Person::default());
    mkdir(bed, type_text(code, params, default, Some(5)), &person)
        .await
        .expect("typed");
    let asked = person.asked();
    assert_eq!(
        asked[0].params,
        [("file".to_owned(), "a\\u{202e}b\\n".to_owned())]
    );
    let default = person.default.lock().expect("the default").clone();
    let default = default.expect("a default");
    assert!(!default.contains('\u{202e}'));
    assert!(default.ends_with('\u{2026}'), "cut");
}

/// A code outside a plugin's own namespace - text of its own, or one of rCommander's - is not
/// shown to anybody.
#[tokio::test]
async fn a_prompt_that_is_no_code_is_not_put() {
    for text in ["Your password?", "plugin_crashed", ""] {
        let mut bed = FilesystemBed::new();
        let code = bed.data(text.as_bytes());
        let person = Arc::new(Person::default());
        mkdir(bed, confirm(code, Some(1), Some(false)), &person)
            .await
            .expect("told no");
        assert!(person.asked().is_empty(), "{text:?}");
    }
}
