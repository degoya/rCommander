//! A SubRip file read into its cues. A cue is a block of lines up to an empty one:
//!
//! ```text
//! 12
//! 00:01:02,500 --> 00:01:05,000
//! The tide is late
//! this morning.
//! ```
//!
//! The number is not kept: players ignore it, and one new cue renumbers all that follow. A block
//! without a readable time is no cue; its line is kept, so the person can be told.

/// One subtitle: its times in milliseconds, its text, and the line its times are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    pub start: u64,
    pub end: u64,
    /// The lines of the text, the space around each left out, joined by a line feed.
    pub text: String,
    pub line: u32,
}

/// What a file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Srt {
    pub cues: Vec<Cue>,
    /// The first line of every block that is no cue.
    pub unreadable: Vec<u32>,
}

/// Reads `text`.
#[must_use]
pub fn read(text: &str) -> Srt {
    let mut srt = Srt::default();
    let mut block: Vec<(u32, &str)> = Vec::new();
    // Some programs write a byte-order mark. The empty line at the end closes the last block.
    let lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    for (number, line) in (1_u32..).zip(lines.chain([""])) {
        let line = line.trim();
        if !line.is_empty() {
            block.push((number, line));
        } else if let Some((first, _)) = block.first() {
            match cue(&block) {
                Some(cue) => srt.cues.push(cue),
                None => srt.unreadable.push(*first),
            }
            block.clear();
        }
    }
    srt
}

/// A block as a cue: its times on the first line, or on the second after the number.
fn cue(block: &[(u32, &str)]) -> Option<Cue> {
    let (at, (start, end)) = block
        .iter()
        .take(2)
        .enumerate()
        .find_map(|(at, (_, line))| Some((at, times(line)?)))?;
    let text: Vec<&str> = block[at + 1..].iter().map(|(_, line)| *line).collect();
    Some(Cue {
        start,
        end,
        text: text.join("\n"),
        line: block[at].0,
    })
}

/// `00:01:02,500 --> 00:01:05,000`; a position some programs write behind it is passed over.
fn times(line: &str) -> Option<(u64, u64)> {
    let (start, end) = line.split_once("-->")?;
    Some((clock(start.trim())?, clock(end.split_whitespace().next()?)?))
}

/// `hh:mm:ss,mmm` in milliseconds; a full stop in place of the comma is common enough to take.
fn clock(text: &str) -> Option<u64> {
    let (whole, thousandths) = text.split_once([',', '.'])?;
    let mut parts = whole.split(':').map(number);
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || minutes > 59 || seconds > 59 || thousandths.len() != 3 {
        return None;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * 1000 + number(thousandths)?)
}

/// One to three digits and nothing else: `parse` alone would take a sign.
fn number(text: &str) -> Option<u64> {
    if text.len() > 3 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Milliseconds as the format writes them.
#[must_use]
pub fn shown(time: u64) -> String {
    let seconds = time / 1000;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        time % 1000
    )
}

#[cfg(test)]
#[path = "srt_tests.rs"]
mod tests;
