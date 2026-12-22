//! The headers of the five formats, read by hand: each says its size within the first bytes, only
//! a JPEG has to be stepped through. Every field is read with a bounds check, and no number of the
//! file decides how much is read.

use crate::BAD_HEADER;
use crate::types::{Failure, FailureKind, Source};

/// The first bytes read: enough for every header but a JPEG's.
const HEAD_BYTES: u32 = 32;
/// What is read at each segment of a JPEG: marker, length and a frame header's fixed part.
const SEGMENT_BYTES: u32 = 16;
/// The most segments of a JPEG stepped over. A colour profile fills at most 255, and metadata a
/// few more.
const MAX_SEGMENTS: usize = 1024;

/// What a picture's header says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Bits per pixel over all channels; `None` when the header does not say.
    pub depth: Option<u32>,
}

/// The picture `src` holds; `None` when it starts as none of the formats.
///
/// # Errors
///
/// The header is cut off or impossible ([`BAD_HEADER`]), or reading failed.
pub fn read<S: Source>(src: &mut S) -> Result<Option<Picture>, Failure> {
    let head = src.read_at(0, HEAD_BYTES)?;
    let picture = if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(&head)
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        return jpeg(src).map(Some);
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        gif(&head)
    } else if head.starts_with(b"BM") {
        bmp(&head)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP".as_slice()) {
        webp(&head)
    } else {
        return Ok(None);
    };
    picture.ok_or_else(bad).map(Some)
}

fn bad() -> Failure {
    Failure::bad(BAD_HEADER)
}

/// A picture with a size; one without a row or a column is no picture.
fn picture(width: u32, height: u32, depth: Option<u32>) -> Option<Picture> {
    (width > 0 && height > 0).then_some(Picture {
        width,
        height,
        depth,
    })
}

/// `N` bytes at `at`.
fn bytes<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..)?.first_chunk().copied()
}

fn u16_le(data: &[u8], at: usize) -> Option<u32> {
    bytes(data, at).map(|raw| u32::from(u16::from_le_bytes(raw)))
}

fn u16_be(data: &[u8], at: usize) -> Option<u32> {
    bytes(data, at).map(|raw| u32::from(u16::from_be_bytes(raw)))
}

fn u24_le(data: &[u8], at: usize) -> Option<u32> {
    bytes(data, at).map(|[a, b, c]| u32::from_le_bytes([a, b, c, 0]))
}

fn u32_le(data: &[u8], at: usize) -> Option<u32> {
    bytes(data, at).map(u32::from_le_bytes)
}

fn u32_be(data: &[u8], at: usize) -> Option<u32> {
    bytes(data, at).map(u32::from_be_bytes)
}

/// `IHDR`, which has to come first: width, height, bits per sample, colour type.
fn png(head: &[u8]) -> Option<Picture> {
    if u32_be(head, 8)? != 13 || head.get(12..16)? != b"IHDR" {
        return None;
    }
    let bits = u32::from(*head.get(24)?);
    let channels = match (*head.get(25)?, bits) {
        // Grey, or an index into the palette.
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return None,
    };
    // The format's own limit: 2^31 - 1.
    let side = |at| u32_be(head, at).filter(|side| i32::try_from(*side).is_ok());
    picture(side(16)?, side(20)?, Some(bits * channels))
}

/// The logical screen descriptor. The packed byte's low bits are the size of the global palette,
/// when its highest says there is one.
fn gif(head: &[u8]) -> Option<Picture> {
    let packed = u32::from(*head.get(10)?);
    let depth = (packed & 0x80 != 0).then_some((packed & 7) + 1);
    picture(u16_le(head, 6)?, u16_le(head, 8)?, depth)
}

/// The header behind the 14 bytes of the file header: 12 bytes in old files, else 16 or more, all
/// starting alike. A negative height is a picture stored from the top.
fn bmp(head: &[u8]) -> Option<Picture> {
    let (width, height, bits) = match u32_le(head, 14)? {
        12 => (u16_le(head, 18)?, u16_le(head, 20)?, u16_le(head, 24)?),
        16..=1024 => {
            let side = |at| bytes(head, at).map(i32::from_le_bytes);
            let width = u32::try_from(side(18)?).ok()?;
            (width, side(22)?.unsigned_abs(), u16_le(head, 28)?)
        }
        _ => return None,
    };
    let depth = match bits {
        // A PNG or JPEG in a BMP's clothes: its own header has the depth.
        0 => None,
        1 | 2 | 4 | 8 | 16 | 24 | 32 => Some(bits),
        _ => return None,
    };
    picture(width, height, depth)
}

/// The first chunk behind `RIFF`, the size and `WEBP`; its data starts at 20.
fn webp(head: &[u8]) -> Option<Picture> {
    let depth = |alpha: bool| Some(if alpha { 32 } else { 24 });
    match head.get(12..16)? {
        // The extended header: flags, the canvas less one.
        b"VP8X" => {
            let alpha = head.get(20)? & 0x10 != 0;
            picture(u24_le(head, 24)? + 1, u24_le(head, 27)? + 1, depth(alpha))
        }
        // Lossless: a signature byte, 14 bits of width less one, 14 of height, one of alpha.
        b"VP8L" => {
            if *head.get(20)? != 0x2f {
                return None;
            }
            let bits = u32_le(head, 21)?;
            picture(
                (bits & 0x3fff) + 1,
                ((bits >> 14) & 0x3fff) + 1,
                depth(bits & (1 << 28) != 0),
            )
        }
        // Lossy: a key frame's tag, its start code, 14 bits each (the upper two are a scale).
        b"VP8 " => {
            if head.get(20)? & 1 != 0 || head.get(23..26)? != [0x9d, 0x01, 0x2a] {
                return None;
            }
            picture(
                u16_le(head, 26)? & 0x3fff,
                u16_le(head, 28)? & 0x3fff,
                depth(false),
            )
        }
        _ => None,
    }
}

/// Steps over the segments to the frame header: precision, height, width, components. A
/// thumbnail's own frame header lies inside a segment and is stepped over with it.
fn jpeg<S: Source>(src: &mut S) -> Result<Picture, Failure> {
    let mut at = 2_u64;
    for _ in 0..MAX_SEGMENTS {
        if src.should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        if at >= src.size() {
            break;
        }
        let segment = src.read_at(at, SEGMENT_BYTES)?;
        // A marker may have any number of 0xff in front of it.
        let fill = segment.iter().take_while(|byte| **byte == 0xff).count();
        if fill == 0 {
            break;
        }
        let Some(marker) = segment.get(fill).copied() else {
            at += segment.len() as u64;
            // The last 0xff may be the marker's own.
            at -= 1;
            if segment.len() < SEGMENT_BYTES as usize {
                break;
            }
            continue;
        };
        let start = at + fill as u64 + 1;
        match marker {
            // Without a length: TEM and the restart markers.
            0x01 | 0xd0..=0xd7 => at = start,
            // A stuffed zero, a second start, the end or the picture's data: no frame header.
            0x00 | 0xd8 | 0xd9 | 0xda => break,
            // SOF0 to SOF15, without the three markers of other tables among them.
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                return frame(&src.read_at(start, SEGMENT_BYTES)?).ok_or_else(bad);
            }
            _ => {
                let length = u16_be(&segment, fill + 1);
                let length = match length {
                    Some(length) => length,
                    // Fill bytes pushed it out of what was read.
                    None => u16_be(&src.read_at(start.min(src.size()), 2)?, 0).ok_or_else(bad)?,
                };
                // The length counts its own two bytes.
                if length < 2 {
                    break;
                }
                at = start + u64::from(length);
            }
        }
    }
    Err(bad())
}

/// A frame header from its length on.
fn frame(data: &[u8]) -> Option<Picture> {
    let bits = u32::from(*data.get(2)?);
    let components = u32::from(*data.get(7)?);
    if !(2..=16).contains(&bits) || !(1..=4).contains(&components) {
        return None;
    }
    picture(u16_be(data, 5)?, u16_be(data, 3)?, Some(bits * components))
}

#[cfg(test)]
#[path = "header_tests.rs"]
mod tests;
