use super::*;

/// A source that only knows its bytes, as most bundled viewers' are: name and progress default.
struct Bytes(Vec<u8>, Vec<(u64, Option<u64>)>);

impl Source for Bytes {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        let start = usize::try_from(offset).map_err(|_| Failure::of(FailureKind::BadData))?;
        let bytes = self
            .0
            .get(start..)
            .ok_or_else(|| Failure::bad("test.past_end"))?;
        Ok(bytes.iter().take(length as usize).copied().collect())
    }

    fn progress(&mut self, done: u64, total: Option<u64>) {
        self.1.push((done, total));
    }
}

/// What `probe` does with a source it is lent.
fn first_byte<S: Source>(mut src: S) -> Option<u8> {
    src.read_at(0, 1).ok()?.first().copied()
}

#[test]
fn failures_carry_their_kind_and_code() {
    assert_eq!(
        Failure::of(FailureKind::Cancelled),
        Failure {
            kind: FailureKind::Cancelled,
            code: None,
            params: Vec::new(),
        }
    );
    let coded = Failure::coded(FailureKind::Io, "demo.read");
    assert_eq!(coded.kind, FailureKind::Io);
    assert_eq!(coded.code.as_deref(), Some("demo.read"));
    assert_eq!(
        Failure::bad("demo.broken"),
        Failure::coded(FailureKind::BadData, "demo.broken")
    );
}

#[test]
fn a_source_without_a_name_or_progress_answers_the_defaults() {
    let mut src = Bytes(b"abc".to_vec(), Vec::new());
    assert_eq!(src.name(), "");
    assert!(!src.should_stop());
    assert_eq!(src.read_at(1, 8), Ok(b"bc".to_vec()));
    assert_eq!(
        src.read_at(9, 1).map_err(|failure| failure.code),
        Err(Some("test.past_end".to_owned()))
    );
}

#[test]
fn a_borrowed_source_reads_and_reports_through_its_owner() {
    let mut src = Bytes(b"xyz".to_vec(), Vec::new());
    assert_eq!(first_byte(&mut src), Some(b'x'));
    let mut lent = &mut src;
    assert_eq!(Source::size(&lent), 3);
    assert_eq!(Source::name(&lent), "");
    Source::progress(&mut lent, 2, Some(3));
    assert_eq!(src.1, vec![(2, Some(3))]);
}
