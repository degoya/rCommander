//! Following a file through the Lister's `update()` (RC-130-86): the looks are made one by one,
//! the pages read as the window reads them, on files that grow, shrink, go and come back.

use std::{io::Write as _, sync::Arc};

use iced::widget::text_editor::Action;
use rc_engine::{PanelId, viewer::TextEncoding};
use rc_vfs::ArchiveFormat;
use tempfile::TempDir;

use super::*;
use crate::app::harness::{FakeSource, Harness, headless_engine};
use crate::app::viewer::{
    copy::whole_text,
    document::Document,
    follow_view,
    keys::{ListerKey, Scroll},
    load,
};

/// A lister on a file, and what the window has beside it.
struct Bench {
    root: TempDir,
    engine: Engine,
    lister: Lister,
}

impl Bench {
    /// A lister of five rows on `name` holding `bytes`, its first page in.
    async fn open(name: &str, bytes: &[u8]) -> Self {
        let root = tempfile::tempdir().expect("tempdir");
        let path = VfsPath::local(root.path().join(name));
        std::fs::write(&path.path, bytes).expect("write");
        let engine = headless_engine(root.path()).await;
        let opened = load::open(engine.clone(), path.clone(), None)
            .await
            .expect("opens");
        let mut lister = Lister::new(1, PanelId::Left, path);
        lister.rows = 5;
        let requests = lister.opened(opened);
        let mut bench = Self {
            root,
            engine,
            lister,
        };
        bench.deliver(requests).await;
        bench
    }

    /// One followed from its first look on.
    async fn followed(name: &str, bytes: &[u8]) -> Self {
        let mut bench = Self::open(name, bytes).await;
        let requests = bench.lister.key(ListerKey::Follow);
        assert!(matches!(requests.as_slice(), [Request::Follow]));
        assert!(bench.look().await);
        bench
    }

    /// The pages among `requests` read and answered until none is left; whether the next look
    /// was asked for.
    async fn deliver(&mut self, mut requests: Vec<Request>) -> bool {
        let mut looks = false;
        while let Some(request) = requests.pop() {
            match request {
                Request::Page {
                    generation,
                    seek,
                    mark,
                } => {
                    let opened = self.lister.file.as_ref().expect("open");
                    let file = (opened.file.clone(), opened.last_page.clone());
                    let page =
                        load::page(file, self.lister.layout(), self.lister.top, seek, mark).await;
                    requests.extend(self.lister.paged(generation, page));
                }
                Request::Follow => looks = true,
                _ => {}
            }
        }
        looks
    }

    /// What the next look finds, and the turn it is made under.
    async fn news(&self) -> (u64, News) {
        let following = self.lister.follow.on.as_ref().expect("followed");
        let news = step(
            &self.engine,
            None,
            &self.lister.path,
            following.seen.clone(),
        )
        .await
        .unwrap_or_else(|error| News::Failed(Trouble::of(&error), said::shown(&error)));
        (following.turn, news)
    }

    /// One look with its pages; whether another one was asked for.
    async fn look(&mut self) -> bool {
        let (turn, news) = self.news().await;
        let requests = self.lister.followed(turn, news);
        self.deliver(requests).await
    }

    async fn press(&mut self, key: ListerKey) {
        let requests = self.lister.key(key);
        self.deliver(requests).await;
    }

    fn append(&self, text: &str) {
        self.append_bytes(text.as_bytes());
    }

    fn append_bytes(&self, bytes: &[u8]) {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&self.lister.path.path)
            .expect("open")
            .write_all(bytes)
            .expect("append");
    }

    fn text(&self) -> String {
        self.lister.content.text().trim_end().to_owned()
    }
}

fn numbered(from: usize, to: usize) -> String {
    (from..=to).map(|n| format!("line {n}\n")).collect()
}

#[tokio::test]
async fn a_file_opens_unfollowed_and_shift_f_runs_along_at_its_end() {
    let mut bench = Bench::open("app.txt", numbered(1, 20).as_bytes()).await;
    assert!(!bench.lister.follow.is_on());
    assert!(bench.text().starts_with("line 1\n"));

    let requests = bench.lister.key(ListerKey::Follow);
    assert!(bench.deliver(requests).await);
    assert!(bench.look().await, "the next look follows the answer");
    assert!(bench.text().ends_with("line 20"), "on goes to the end");

    bench.append(&numbered(21, 23));
    assert!(bench.look().await);
    assert_eq!(bench.text(), numbered(19, 23).trim_end());
    let (_, same) = bench.news().await;
    assert!(matches!(same, News::Same));

    // Off again: the answer of the look under way counts for nothing.
    bench.append("unseen\n");
    let (turn, news) = bench.news().await;
    bench.press(ListerKey::Follow).await;
    assert!(!bench.lister.follow.is_on());
    assert!(bench.lister.followed(turn, news).is_empty());
    assert!(bench.text().ends_with("line 23"));
}

#[tokio::test]
async fn scrolled_up_the_view_stays_and_at_the_end_it_runs_again() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    bench.press(ListerKey::Scroll(Scroll::PageUp)).await;
    let (top, text) = (bench.lister.top, bench.text());
    for n in 21..30 {
        bench.append(&numbered(n, n));
        assert!(bench.look().await);
    }
    assert_eq!((bench.lister.top, bench.text()), (top, text));
    assert_eq!(
        bench.lister.size(),
        numbered(1, 29).len() as u64,
        "the file goes on underneath"
    );

    bench.press(ListerKey::Scroll(Scroll::End)).await;
    assert!(bench.text().ends_with("line 29"));
    bench.append(&numbered(30, 30));
    bench.look().await;
    assert!(bench.text().ends_with("line 30"));
}

#[tokio::test]
async fn home_in_a_short_file_shows_the_growth_and_stays_at_the_start() {
    let mut bench = Bench::followed("app.txt", numbered(1, 2).as_bytes()).await;
    bench.press(ListerKey::Scroll(Scroll::Start)).await;
    bench.append(&numbered(3, 9));
    bench.look().await;
    assert_eq!(bench.text(), numbered(1, 5).trim_end());
    bench.append(&numbered(10, 10));
    bench.look().await;
    assert_eq!(bench.lister.top, 0);
}

#[tokio::test]
async fn another_layout_keeps_the_end_in_view() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    let requests = bench.lister.set_rows(3);
    bench.deliver(requests).await;
    assert_eq!(bench.text(), numbered(18, 20).trim_end());
    bench.press(ListerKey::Mode(ViewMode::Hex)).await;
    assert_eq!(bench.lister.end, bench.lister.size());
    bench.append("more\n");
    bench.look().await;
    assert_eq!(bench.lister.end, bench.lister.size(), "the hex view too");
}

#[tokio::test]
async fn a_selection_holds_the_view_and_the_whole_text_is_the_grown_one() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    bench.lister.editor(Action::SelectLine);
    let selected = bench.lister.content.selection().expect("selected");
    bench.append(&numbered(21, 21));
    bench.look().await;
    assert_eq!(bench.lister.content.selection(), Some(selected));
    assert!(bench.text().ends_with("line 20"));
    bench.press(ListerKey::Scroll(Scroll::End)).await;
    assert!(bench.text().ends_with("line 21"));

    // Ctrl+A is the whole text, whatever page shows; it runs along and copies the growth.
    bench.press(ListerKey::SelectAll).await;
    bench.append(&numbered(22, 22));
    bench.look().await;
    assert!(bench.lister.whole_selected());
    assert!(bench.text().ends_with("line 22"));
    let file = Arc::clone(&bench.lister.file.as_ref().expect("open").file);
    let copied = whole_text(file, bench.lister.detected).await;
    assert_eq!(copied, Ok(numbered(1, 22)));
}

#[tokio::test]
async fn a_page_on_its_way_is_not_asked_for_twice() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    bench.append(&numbered(21, 21));
    let (turn, news) = bench.news().await;
    let asked = bench.lister.followed(turn, news);
    assert_eq!(asked.len(), 2, "a page and the next look: {asked:?}");
    // The page is slow, the file is not.
    for n in 22..30 {
        bench.append(&numbered(n, n));
        let (turn, news) = bench.news().await;
        let requests = bench.lister.followed(turn, news);
        assert!(
            matches!(requests.as_slice(), [Request::Follow]),
            "{requests:?}"
        );
    }
    bench.deliver(asked).await;
    assert!(
        bench.text().ends_with("line 29"),
        "it catches up at once: {}",
        bench.text()
    );
}

#[tokio::test]
async fn a_replaced_file_shows_from_its_end_with_a_word_on_it() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    bench.press(ListerKey::Scroll(Scroll::PageUp)).await;
    std::fs::write(&bench.lister.path.path, "new 1\nnew 2\n").expect("write");
    assert!(bench.look().await);
    assert_eq!(bench.text(), "new 1\nnew 2");
    assert_eq!(bench.lister.note.as_deref(), Some(t!("viewer.follow_anew")));
    bench.append("new 3\n");
    bench.look().await;
    assert_eq!(bench.lister.note, None, "said once");
    assert!(bench.text().ends_with("new 3"));
}

#[tokio::test]
async fn a_file_away_leaves_its_text_and_is_shown_when_it_is_back() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    let text = bench.text();
    std::fs::remove_file(&bench.lister.path.path).expect("remove");
    assert!(bench.look().await, "the looks go on");
    assert_eq!(bench.text(), text);
    assert_eq!(
        follow_view::trouble(&bench.lister),
        Some(t!("viewer.follow_missing"))
    );
    std::fs::write(&bench.lister.path.path, "again\n").expect("write");
    assert!(bench.look().await);
    assert_eq!(follow_view::trouble(&bench.lister), None);
    assert_eq!(bench.text(), "again");
}

#[tokio::test]
async fn a_lost_server_is_asked_less_and_less_and_goes_on_by_itself() {
    let mut bench = Bench::followed("app.txt", numbered(1, 20).as_bytes()).await;
    let text = bench.text();
    let turn = bench.lister.follow.on.as_ref().expect("on").turn;
    let mut pauses = Vec::new();
    for _ in 0..7 {
        let lost = News::Failed(Trouble::Lost, "connection_lost");
        let requests = bench.lister.followed(turn, lost);
        assert!(matches!(requests.as_slice(), [Request::Follow]));
        let following = bench.lister.follow.on.as_ref().expect("still on");
        pauses.push(following.pause(&bench.lister.path.backend).as_secs());
    }
    assert_eq!(pauses, [2, 4, 8, 16, 30, 30, 30]);
    assert_eq!(bench.text(), text, "nothing shown is lost");
    assert_eq!(
        follow_view::trouble(&bench.lister),
        Some(t!("viewer.follow_lost"))
    );
    bench.append(&numbered(21, 21));
    assert!(bench.look().await);
    assert!(bench.text().ends_with("line 21"));
    let following = bench.lister.follow.on.as_ref().expect("on");
    assert_eq!(following.pause(&BackendId::Local), LOCAL_PAUSE);
    assert_eq!(following.pause(&BackendId::sftp(1)), SERVER_PAUSE);
}

#[tokio::test]
async fn a_refused_login_ends_it_with_the_reason() {
    let mut bench = Bench::followed("app.txt", b"line\n").await;
    let turn = bench.lister.follow.on.as_ref().expect("on").turn;
    let refused = News::Failed(Trouble::Final, "ftp_login_failed");
    assert!(bench.lister.followed(turn, refused).is_empty());
    assert!(!bench.lister.follow.is_on());
    let note = bench.lister.note.clone().expect("a word on it");
    assert!(
        note.contains(&i18n::error_text("ftp_login_failed")),
        "{note}"
    );
    assert_eq!(bench.text(), "line");
}

#[tokio::test]
async fn a_server_nobody_is_logged_in_to_is_waited_for() {
    let root = tempfile::tempdir().expect("tempdir");
    let engine = headless_engine(root.path()).await;
    let path = VfsPath {
        backend: BackendId::Ftp { connection_id: 7 },
        path: "/app.txt".into(),
    };
    let error = step(&engine, None, &path, None).await.expect_err("closed");
    assert_eq!(Trouble::of(&error), Trouble::Lost);
}

#[tokio::test]
async fn the_look_under_way_ends_with_the_viewer_the_file_and_the_switch() {
    type End = fn(&mut Option<Lister>);
    let ends: [(&str, End); 3] = [
        ("closed", |lister| *lister = None),
        ("another file", |lister| {
            *lister = Some(Lister::new(1, PanelId::Left, VfsPath::local("/other")));
        }),
        ("switched off", |lister| {
            lister.as_mut().expect("open").key(ListerKey::Follow);
        }),
    ];
    for (what, end) in ends {
        let bench = Bench::followed("app.txt", b"line\n").await;
        let following = bench.lister.follow.on.as_ref().expect("on");
        let looking = look(
            (bench.engine.clone(), None),
            bench.lister.path.clone(),
            following.seen.clone(),
            Duration::from_secs(3600),
            following.running.subscribe(),
        );
        let mut lister = Some(bench.lister);
        end(&mut lister);
        let answer = tokio::time::timeout(Duration::from_secs(10), looking).await;
        assert!(matches!(answer, Ok(None)), "{what}");
    }
}

#[tokio::test]
async fn half_a_character_and_half_a_break_are_told_right_later() {
    // An empty file has no encoding yet; its first bytes give it one.
    let mut bench = Bench::followed("app.txt", b"").await;
    let bytes: Vec<u8> = "\u{e4}b\r\nc\r\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    bench.append_bytes(&[0xFF, 0xFE]);
    bench.append_bytes(&bytes[..5]);
    bench.look().await;
    assert_eq!(bench.lister.detected.encoding, TextEncoding::Utf16Le);
    bench.append_bytes(&bytes[5..]);
    bench.look().await;
    assert_eq!(bench.text(), "\u{e4}b\nc");

    let mut bench = Bench::followed("app.txt", b"5 \xE2\x82").await;
    assert_eq!(bench.lister.detected.encoding, TextEncoding::Utf8);
    bench.append_bytes(b"\xAC\r");
    bench.look().await;
    assert_eq!(bench.text(), "5 \u{20ac}");
    bench.append_bytes(b"\nend");
    bench.look().await;
    assert_eq!(bench.text(), "5 \u{20ac}\nend");
    assert_eq!(
        bench.lister.file.as_ref().expect("open").ending,
        Some(viewer::LineEnding::CrLf)
    );
}

#[tokio::test]
async fn an_encoding_chosen_by_hand_stays() {
    let mut bench = Bench::followed("app.txt", b"plain\n").await;
    bench.press(ListerKey::Encoding(TextEncoding::Cp437)).await;
    bench.append_bytes(b"Gr\x81n\n");
    bench.look().await;
    assert_eq!(bench.lister.detected.encoding, TextEncoding::Cp437);
    assert!(bench.text().ends_with("Gr\u{fc}n"));
}

#[tokio::test]
async fn a_log_in_a_plugins_colours_is_followed_as_the_file_itself() {
    let mut bench = Bench::open("app.log", numbered(1, 20).as_bytes()).await;
    let colours = Document::new(vec![DocView::Highlighted], Arc::new(FakeSource)).expect("a view");
    let requests = bench.lister.set_document(colours);
    bench.deliver(requests).await;
    assert!(bench.lister.follow_offered());
    bench.press(ListerKey::Follow).await;
    assert!(bench.lister.document.is_some(), "until the first answer");
    bench.append(&numbered(21, 21));
    assert!(bench.look().await);
    assert!(bench.lister.document.is_none());
    assert!(bench.text().ends_with("line 21"));
}

#[tokio::test]
async fn it_is_offered_for_growing_text_alone() {
    let mut bench = Bench::open("app.txt", b"line\n").await;
    assert!(bench.lister.follow_offered());

    // A certificate's report, an office file's text, a picture beside its text.
    for views in [
        vec![DocView::Text, DocView::Tree],
        vec![DocView::Image, DocView::Highlighted],
        vec![DocView::Tree],
    ] {
        let document = Document::new(views.clone(), Arc::new(FakeSource)).expect("a view");
        bench.lister.set_document(document);
        assert!(!bench.lister.follow_offered(), "{views:?}");
    }
    bench.lister.document = None;
    bench.lister.mode = ViewMode::Text;

    let outer = bench.lister.path.clone();
    let member = VfsPath::archive(outer.clone(), ArchiveFormat::Zip, "app.txt");
    bench.lister.path = member;
    assert!(!bench.lister.follow_offered(), "a member of an archive");
    bench.press(ListerKey::Follow).await;
    assert!(!bench.lister.follow.is_on());
    assert_eq!(
        bench.lister.note.as_deref(),
        Some(t!("viewer.follow_not_here"))
    );
    bench.lister.path = outer;
    assert!(bench.lister.follow_offered());

    let picture = Bench::open("a.png", b"\x89PNG\r\n\x1a\n\0\0").await;
    assert!(!picture.lister.follow_offered());
    drop(picture.root);
}

#[tokio::test]
async fn the_setting_takes_it_away_and_ends_it() {
    let (_root, mut harness) = Harness::temp().await;
    let bench = Bench::open("app.txt", b"line\n").await;
    harness.app.viewers.open.push(bench.lister);
    let shift_f = || wrap(ViewerMessage::Key(1, ListerKey::Follow));
    harness.send(shift_f()).await;
    assert!(harness.app.viewers.open[0].follow.is_on());

    let allowed = |on| wrap(ViewerMessage::FollowAllowed(on));
    harness.send(allowed(false)).await;
    let lister = &harness.app.viewers.open[0];
    assert!(!lister.follow.is_on() && !lister.follow_offered());
    harness.send(shift_f()).await;
    assert!(!harness.app.viewers.open[0].follow.is_on());
    harness.send(allowed(true)).await;
    harness.send(shift_f()).await;
    assert!(harness.app.viewers.open[0].follow.is_on());
    assert!(concerns(FOLLOW_KEY));
}
