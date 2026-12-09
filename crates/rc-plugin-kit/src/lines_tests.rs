use super::*;

/// A lexer state as a plugin keeps one: here the line's number, so a test sees which line's
/// state a checkpoint carries.
type State = u64;

#[test]
fn a_checkpoint_every_64_lines_or_after_a_long_line() {
    let mut index = LineIndex::<State>::new(0);
    for line in 1..200u64 {
        // Line 100 is 100 KiB long: the line after it gets a checkpoint of its own.
        let offset = line * 10 + if line > 100 { 100 * 1024 } else { 0 };
        index.line_start(line, offset, line);
    }
    index.finish(200);
    assert_eq!(index.lines(), 200);
    assert_eq!(index.at_or_before(63).line, 0);
    assert_eq!(index.at_or_before(64).line, 64);
    assert_eq!(index.at_or_before(100).line, 64);
    assert_eq!(index.at_or_before(150).line, 101);
    assert_eq!(index.at_or_before(102).line, 101);
    assert_eq!(index.exact(101).map(|point| point.line), Some(101));
    assert_eq!(index.exact(102), None);
}

#[test]
fn a_checkpoint_keeps_the_state_its_line_starts_in() {
    let mut index = LineIndex::<State>::new(7);
    assert_eq!(
        index.at_or_before(0),
        Checkpoint {
            line: 0,
            offset: 7,
            state: 0
        }
    );
    index.line_start(64, 700, 64);
    assert_eq!(index.at_or_before(70).state, 64);
    assert_eq!(index.at_or_before(63).state, 0);
}

#[test]
fn the_index_thins_itself_and_stays_bounded() {
    let mut index = LineIndex::<State>::new(3);
    let lines = 64 * MAX_CHECKPOINTS as u64 * 5;
    for line in 1..lines {
        index.line_start(line, 3 + line * 40, line);
    }
    index.finish(lines);
    assert!(index.points.len() < MAX_CHECKPOINTS);
    assert!(index.memory_bytes() <= MAX_CHECKPOINTS * size_of::<Checkpoint<State>>());
    assert_eq!(index.at_or_before(0).offset, 3);
    // Every checkpoint left is still where its line starts, in the state of that line.
    assert!(
        index
            .points
            .iter()
            .all(|point| point.offset == 3 + point.line * 40 && point.state == point.line)
    );
    let last = index.at_or_before(lines - 1);
    assert!(lines - 1 - last.line < index.every_lines);
}
