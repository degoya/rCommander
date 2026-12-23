//! The credentials of a connection masked out of whatever a server answered (RC-130-09), also when
//! the server wrote them escaped.
//!
//! An S3 server's error text repeats the key id, the signature and the request it checked, security
//! token included: as XML, inside an address, and as a row of hexadecimal bytes
//! (`<CanonicalRequestBytes>`). So a value is looked for byte by byte, each byte plain,
//! percent-encoded once or twice, as an XML or HTML entity or behind a JSON backslash - and in a
//! second form with every byte in hexadecimal.

use super::markers::MASK;

/// Shorter values are not masked: masking `ab` would blank half of every line.
const MIN_MASKED_BYTES: usize = 4;
const ENTITIES: [(&[u8], u8); 5] = [
    (b"&amp;", b'&'),
    (b"&lt;", b'<'),
    (b"&gt;", b'>'),
    (b"&quot;", b'"'),
    (b"&apos;", b'\''),
];
/// The longest number of a numeric entity: `x` and leading zeros included.
const MAX_ENTITY_DIGITS: usize = 8;

/// `text` with every value of four bytes or more replaced by [`MASK`]; `None` when there is none.
pub(super) fn masked(text: &[u8], values: &[&[u8]]) -> Option<Vec<u8>> {
    let mut first = [false; 256];
    let values: Vec<&[u8]> = values
        .iter()
        .copied()
        .filter(|value| value.len() >= MIN_MASKED_BYTES)
        .inspect(|value| first[usize::from(value[0])] = true)
        .collect();
    let mut result: Option<Vec<u8>> = None;
    let (mut at, mut copied) = (0, 0);
    while at < text.len() {
        let rest = &text[at..];
        // Most positions start no value: told apart before any value is compared.
        let possible = first[usize::from(rest[0])]
            || matches!(rest[0], b'%' | b'&' | b'\\')
            || hex_pair(rest).is_some_and(|byte| first[usize::from(byte)]);
        let found = values
            .iter()
            .filter(|_| possible)
            .filter_map(|value| {
                escaped(rest, value, false)
                    .or_else(|| escaped(rest, value, true))
                    .or_else(|| spelled(rest, value))
            })
            .max();
        let Some(length) = found else {
            at += 1;
            continue;
        };
        let result = result.get_or_insert_with(Vec::new);
        result.extend_from_slice(&text[copied..at]);
        result.extend_from_slice(MASK.as_bytes());
        at += length;
        copied = at;
    }
    result.map(|mut result| {
        result.extend_from_slice(&text[copied..]);
        result
    })
}

/// How much of `text` spells `value`, each byte plain or escaped. A value that itself holds a `%`
/// or `&` reads two ways; `plain_first` says which is tried first.
fn escaped(text: &[u8], value: &[u8], plain_first: bool) -> Option<usize> {
    let mut at = 0;
    for &wanted in value {
        let rest = text.get(at..)?;
        let plain = rest.first().filter(|byte| **byte == wanted).map(|_| 1);
        at += if plain_first {
            plain.or_else(|| escape(rest, wanted))
        } else {
            escape(rest, wanted).or(plain)
        }?;
    }
    Some(at)
}

/// The length of the escape of `wanted` that `text` starts with.
fn escape(text: &[u8], wanted: u8) -> Option<usize> {
    match text.first()? {
        b'%' => {
            if hex_pair(&text[1..]) == Some(wanted) {
                return Some(3);
            }
            (text.starts_with(b"%25") && hex_pair(&text[3..]) == Some(wanted)).then_some(5)
        }
        b'&' => entity(text, wanted),
        b'\\' => match text.get(1)? {
            b'u' => (text.get(2..4)? == b"00" && hex_pair(&text[4..]) == Some(wanted)).then_some(6),
            byte => (*byte == wanted && !byte.is_ascii_alphanumeric()).then_some(2),
        },
        _ => None,
    }
}

fn entity(text: &[u8], wanted: u8) -> Option<usize> {
    if let Some((name, _)) = ENTITIES
        .iter()
        .find(|(name, byte)| *byte == wanted && text.starts_with(name))
    {
        return Some(name.len());
    }
    let digits = text.strip_prefix(b"&#")?;
    let end = digits
        .iter()
        .take(MAX_ENTITY_DIGITS + 1)
        .position(|byte| *byte == b';')?;
    let number = std::str::from_utf8(&digits[..end]).ok()?;
    let value = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    (value.ok()? == u32::from(wanted)).then_some(end + 3)
}

/// How much of `text` is `value` in hexadecimal, the bytes run together or a space apart.
fn spelled(text: &[u8], value: &[u8]) -> Option<usize> {
    let mut at = 0;
    for (index, &wanted) in value.iter().enumerate() {
        if index > 0 && text.get(at) == Some(&b' ') {
            at += 1;
        }
        if hex_pair(text.get(at..)?) != Some(wanted) {
            return None;
        }
        at += 2;
    }
    Some(at)
}

/// The byte the two hexadecimal digits at the start of `text` stand for.
pub(super) fn hex_pair(text: &[u8]) -> Option<u8> {
    let digit = |at: usize| char::from(*text.get(at)?).to_digit(16);
    u8::try_from(digit(0)? * 16 + digit(1)?).ok()
}

#[cfg(test)]
#[path = "mask_tests.rs"]
mod tests;
