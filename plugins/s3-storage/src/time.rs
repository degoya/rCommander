//! The server's times as the contract's: RFC 3339 in UTC with a numeric offset. A time that cannot
//! be read is no time, not an error.

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A listing's time: `2009-10-12T17:50:30.000Z`, or with `+00:00`.
pub(crate) fn from_listing(text: &str) -> Option<String> {
    let text = text.trim();
    let utc = text
        .strip_suffix('Z')
        .or_else(|| text.strip_suffix("+00:00"))?;
    let (seconds, fraction) = utc.split_once('.').unwrap_or((utc, ""));
    let shape = b"0000-00-00T00:00:00";
    let fits = seconds.len() == shape.len()
        && seconds.bytes().zip(shape).all(|(byte, form)| match form {
            b'0' => byte.is_ascii_digit(),
            other => byte == *other,
        });
    if !fits || fraction.len() > 9 || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        Some(format!("{seconds}+00:00"))
    } else {
        Some(format!("{seconds}.{fraction}+00:00"))
    }
}

/// The time of a `Last-Modified` header: `Mon, 12 Oct 2009 17:50:30 GMT`.
pub(crate) fn from_header(text: &str) -> Option<String> {
    let mut words = text.split_ascii_whitespace().skip(1);
    let day: u8 = words.next()?.parse().ok()?;
    let name = words.next()?;
    let month = MONTHS.iter().position(|month| *month == name)? + 1;
    let year: u16 = words.next()?.parse().ok()?;
    let clock = words.next()?;
    if words.next()? != "GMT" {
        return None;
    }
    from_listing(&format!("{year:04}-{month:02}-{day:02}T{clock}Z"))
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod tests;
