use super::*;
use crate::test_support::{TestSource, source};

#[test]
fn looking_ahead_takes_nothing_and_crosses_windows() {
    for chunk in [1, 2, 3, 64] {
        let mut src = source("abcdef");
        let mut reader = Reader::new(&mut src, 1, chunk);
        assert_eq!(reader.look(3).expect("reads"), b"bcd", "chunk {chunk}");
        assert_eq!(reader.peek().expect("reads"), Some(b'b'));
        assert_eq!(reader.peek_at(4).expect("reads"), Some(b'f'));
        assert_eq!(reader.peek_at(5).expect("reads"), None);
        assert_eq!(reader.offset(), 1);
        reader.bump(3);
        assert_eq!(reader.offset(), 4);
        // Fewer only at the end.
        assert_eq!(reader.look(9).expect("reads"), b"ef");
        reader.bump(2);
        assert_eq!(reader.peek().expect("reads"), None);
        // Every byte was read once.
        assert_eq!(src.bytes_read, 5, "chunk {chunk}");
    }
}

#[test]
fn a_seek_inside_the_window_reads_nothing_again() {
    let mut src = source("abcdefgh");
    let mut reader = Reader::new(&mut src, 0, 4);
    assert_eq!(reader.peek().expect("reads"), Some(b'a'));
    reader.seek(3);
    assert_eq!(reader.peek().expect("reads"), Some(b'd'));
    reader.seek(6);
    assert_eq!(reader.peek().expect("reads"), Some(b'g'));
    assert_eq!(reader.offset(), 6);
    assert_eq!(src.reads, 2);
}

#[test]
fn a_stop_is_asked_before_each_window() {
    let mut src = TestSource::new(b"abcd".to_vec());
    src.stop_after = Some(1);
    let mut reader = Reader::new(&mut src, 0, 2);
    assert_eq!(reader.look(2).expect("the first window"), b"ab");
    let failure = reader.look(3).expect_err("the second is not read");
    assert_eq!(failure.kind, FailureKind::Cancelled);
}
