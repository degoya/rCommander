use super::{Cue, read, shown};

#[test]
fn a_file_is_read_cue_by_cue() {
    let srt = read(
        "1\n00:00:01,000 --> 00:00:03,500\nThe tide is late\nthis morning.\n\n\
         2\n01:02:03,004 --> 01:02:05,000 X1:10 X2:20\nSo is the ferry.\n",
    );
    assert!(srt.unreadable.is_empty());
    assert_eq!(
        srt.cues,
        [
            Cue {
                start: 1_000,
                end: 3_500,
                text: "The tide is late\nthis morning.".to_owned(),
                line: 2,
            },
            Cue {
                start: 3_723_004,
                end: 3_725_000,
                text: "So is the ferry.".to_owned(),
                line: 7,
            },
        ]
    );
}

/// What programs make of the format: a byte-order mark, Windows line ends, spare empty lines, no
/// numbers, a full stop in the time, no empty line at the end, a cue without a text.
#[test]
fn the_usual_deviations_are_read() {
    let srt = read(
        "\u{feff}\r\n1\r\n00:00:01.000 --> 00:00:02.000\r\n  Fog. \r\n\r\n\r\n\
         00:00:05,000 --> 00:00:06,000\r\n\r\n00:00:07,000 --> 00:00:08,000\r\nLand!",
    );
    assert!(srt.unreadable.is_empty());
    let read: Vec<(u64, &str, u32)> = srt
        .cues
        .iter()
        .map(|cue| (cue.start, cue.text.as_str(), cue.line))
        .collect();
    assert_eq!(
        read,
        [(1_000, "Fog.", 3), (5_000, "", 7), (7_000, "Land!", 9)]
    );
}

#[test]
fn a_block_without_times_is_named_by_its_first_line() {
    let srt = read(
        "1\n00:00:01,000 --> 00:00:02,000\nOne\n\nA line that lost its cue\n\n\
         3\n00:00:xx,000 --> 00:00:09,000\nThree\n",
    );
    assert_eq!(srt.cues.len(), 1);
    assert_eq!(srt.unreadable, [5, 7]);
}

#[test]
fn only_a_time_is_a_time() {
    for line in [
        "00:00:01,000",
        "00:01,000 --> 00:02,000",
        "00:60:00,000 --> 01:00:01,000",
        "00:00:01,00 --> 00:00:02,000",
        "+1:00:01,000 --> 00:00:02,000",
        "00:00:00:01,000 --> 00:00:02,000",
        "1000:00:00,000 --> 00:00:02,000",
        "::,000 --> 00:00:02,000",
        " --> ",
    ] {
        let srt = read(line);
        assert!(srt.cues.is_empty(), "{line}");
        assert_eq!(srt.unreadable, [1], "{line}");
    }
    assert_eq!(read(""), read("\n\n"));
}

#[test]
fn a_time_is_shown_as_it_is_written() {
    for time in ["00:00:00,000", "01:02:03,004", "100:59:59,999"] {
        let srt = read(&format!("{time} --> {time}"));
        assert_eq!(shown(srt.cues[0].start), time);
    }
}
