//! What the WPD calls answer, read without Windows: the error codes, the dates and the device ids
//! that are no MTP device. Portable, so the tests run everywhere; only `windows.rs` calls it.

#![cfg_attr(
    not(windows),
    allow(dead_code, reason = "only the WPD session reads these")
)]

use std::io;

use jiff::{
    SignedDuration,
    civil::{DateTime, date},
};

use super::{DeviceError, DeviceResult};

/// The `HRESULT`s of a device that is gone, hangs or keeps its files to itself: Win32's
/// `ERROR_DEVICE_NOT_CONNECTED`, `ERROR_NO_SUCH_DEVICE`, `ERROR_NOT_READY`, `ERROR_GEN_FAILURE`
/// (what an unplugged phone answers), `ERROR_BUSY`, `ERROR_SEM_TIMEOUT`, and WPD's
/// `E_WPD_DEVICE_NOT_OPEN` and `E_WPD_DEVICE_IS_HUNG`.
const UNAVAILABLE: &[u32] = &[
    0x8007_048F,
    0x8007_01B1,
    0x8007_0015,
    0x8007_001F,
    0x8007_00AA,
    0x8007_0079,
    0x802A_0002,
    0x802A_0006,
];

/// `ERROR_FILE_NOT_FOUND`, `ERROR_PATH_NOT_FOUND`, `ERROR_NOT_FOUND`, and what WPD hands on of
/// an MTP device whose object is gone (response 0x2009, "Invalid ObjectHandle", RC-130-44).
const NOT_FOUND: &[u32] = &[0x8007_0002, 0x8007_0003, 0x8007_0490, 0x8004_2009];

/// `ERROR_FILE_EXISTS`, `ERROR_ALREADY_EXISTS`.
const EXISTS: &[u32] = &[0x8007_0050, 0x8007_00B7];

/// `E_ACCESSDENIED`.
const DENIED: u32 = 0x8007_0005;

/// `E_NOTIMPL`, `ERROR_NOT_SUPPORTED`.
const UNSUPPORTED: &[u32] = &[0x8000_4001, 0x8007_0032];

/// `ERROR_CANCELLED`.
const CANCELLED: u32 = 0x8007_04C7;

/// The failure a WPD call's `HRESULT` names.
pub(crate) fn failure(code: u32) -> DeviceError {
    if UNAVAILABLE.contains(&code) {
        DeviceError::Unavailable
    } else if NOT_FOUND.contains(&code) {
        DeviceError::NotFound
    } else if EXISTS.contains(&code) {
        DeviceError::Exists
    } else if code == DENIED {
        DeviceError::Denied
    } else if UNSUPPORTED.contains(&code) {
        DeviceError::Unsupported("this operation on the device")
    } else if code == CANCELLED {
        DeviceError::Cancelled
    } else {
        DeviceError::Io(io::Error::other(format!(
            "the device answered 0x{code:08X}"
        )))
    }
}

/// The objects of a folder out of what reading each one answered: one that went away since the
/// folder was enumerated is left out, any other failure is the folder's (RC-130-44). When every
/// one is gone, the folder says so rather than look empty.
pub(crate) fn still_there<T>(
    read: impl IntoIterator<Item = DeviceResult<T>>,
) -> DeviceResult<Vec<T>> {
    let mut there = Vec::new();
    let mut gone = false;
    for object in read {
        match object {
            Ok(object) => there.push(object),
            Err(DeviceError::NotFound) => gone = true,
            Err(error) => return Err(error),
        }
    }
    if gone && there.is_empty() {
        return Err(DeviceError::NotFound);
    }
    Ok(there)
}

/// An OLE automation date (`VT_DATE`: days since 1899-12-30, the fraction the time of day) as
/// a date and time without a zone; `None` for one out of range.
pub(crate) fn ole_date(days: f64) -> Option<DateTime> {
    if !days.is_finite() {
        return None;
    }
    let epoch = date(1899, 12, 30).at(0, 0, 0, 0);
    // Whole milliseconds are more than a device keeps; the cast saturates outside i64.
    let millis = (days * 86_400_000.0).round() as i64;
    epoch.checked_add(SignedDuration::from_millis(millis)).ok()
}

/// Whether the WPD device `id` is a drive Windows mounts with a letter of its own (a USB stick,
/// a card reader): WPD lists those too, the drive bar has them already.
pub(crate) fn is_mass_storage(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.contains("wpdbusenum") || id.contains("usbstor")
}

#[cfg(test)]
#[path = "codes_tests.rs"]
mod tests;
