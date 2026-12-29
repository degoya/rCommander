//! Windows: the generic credentials of the signed-in person through `advapi32.dll` (RC-100-37).
//!
//! `unsafe` is allowed in this module, and only here: `windows-sys` offers `CredEnumerateW`,
//! `CredReadW`, `CredWriteW`, `CredDeleteW` and `CredFree` as bare `extern` functions and `winsafe` has none of them. Every
//! buffer Windows hands out is copied while it is valid and released with `CredFree` exactly
//! once; the blob is overwritten before it is released, so the secret stays only in the
//! `Zeroizing` copy. Every block has its `SAFETY:` note.
#![allow(
    unsafe_code,
    reason = "the credential functions of advapi32.dll are bare extern fns, winsafe has none; \
              every block has its SAFETY note"
)]

use std::{
    ffi::{OsStr, c_void},
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
};

use rc_plugin_types::{Failure, FailureKind};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_NOT_FOUND, GetLastError},
        Security::Credentials::{
            CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
            CredEnumerateW, CredFree, CredReadW, CredWriteW,
        },
    },
    core::PWSTR,
};
use zeroize::Zeroizing;

use super::Credential;

/// Every generic credential of the signed-in person, without blobs.
pub(super) fn credentials() -> Result<Vec<Credential>, Failure> {
    let mut count = 0u32;
    let mut list: *mut *mut CREDENTIALW = null_mut();
    // SAFETY: a null filter enumerates every credential; `count` and `list` are valid out
    // pointers. On success Windows allocates `list`, released below with `CredFree`.
    if unsafe { CredEnumerateW(null(), 0, &mut count, &mut list) } == 0 {
        // SAFETY: reads the calling thread's last error, set by the call above.
        let error = unsafe { GetLastError() };
        return if error == ERROR_NOT_FOUND {
            Ok(Vec::new())
        } else {
            Err(failed(error))
        };
    }
    let mut found = Vec::new();
    for index in 0..count as usize {
        // SAFETY: `list` holds `count` valid pointers to `CREDENTIALW`, alive until `CredFree`.
        let credential = unsafe { &**list.add(index) };
        if credential.Type != CRED_TYPE_GENERIC {
            continue;
        }
        // SAFETY: the strings of a listed credential are NUL-terminated or null, alive until
        // `CredFree`.
        let (target, user, comment) = unsafe {
            (
                text(credential.TargetName),
                text(credential.UserName),
                text(credential.Comment),
            )
        };
        if let Some(target) = target {
            found.push(Credential {
                target,
                user,
                comment,
            });
        }
    }
    // SAFETY: `list` came from `CredEnumerateW` and is released once; nothing points into it.
    unsafe { CredFree(list as *const c_void) };
    Ok(found)
}

/// The blob of the generic credential `target`.
pub(super) fn read(target: &str) -> Result<Zeroizing<Vec<u8>>, Failure> {
    let name: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    let mut credential: *mut CREDENTIALW = null_mut();
    // SAFETY: `name` is a NUL-terminated UTF-16 buffer alive for the call; `credential` is a
    // valid out pointer. On success Windows allocates it, released below with `CredFree`.
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
        // SAFETY: reads the calling thread's last error, set by the call above.
        let error = unsafe { GetLastError() };
        return Err(if error == ERROR_NOT_FOUND {
            Failure::new(FailureKind::NotFound)
        } else {
            failed(error)
        });
    }
    // SAFETY: `credential` points to a valid `CREDENTIALW` until `CredFree`.
    let (blob, size) = unsafe {
        (
            (*credential).CredentialBlob,
            (*credential).CredentialBlobSize,
        )
    };
    let mut copy = Zeroizing::new(Vec::new());
    if !blob.is_null() && size > 0 {
        // SAFETY: `blob` holds `size` bytes, owned by the credential until `CredFree`; the
        // slice is dropped before the bytes are overwritten.
        copy.extend_from_slice(unsafe { std::slice::from_raw_parts(blob, size as usize) });
        // SAFETY: the same `size` bytes, writable until `CredFree`: the secret leaves no copy.
        unsafe { std::ptr::write_bytes(blob, 0, size as usize) };
    }
    // SAFETY: `credential` came from `CredReadW` and is released once; nothing points into it.
    unsafe { CredFree(credential as *const c_void) };
    Ok(copy)
}

/// Stores `blob` as the generic credential `target`, for this person on this machine only: it does
/// not roam with the account (RC-130-104).
pub(super) fn write(target: &str, blob: &[u8]) -> Result<(), Failure> {
    let mut name: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    let mut copy = Zeroizing::new(blob.to_vec());
    let size = u32::try_from(copy.len()).map_err(|_| Failure::new(FailureKind::BadData))?;
    // SAFETY: `CREDENTIALW` is plain data - integers and pointers - for which all zeroes is a valid
    // value: no flags, null strings, no attributes.
    let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
    credential.Type = CRED_TYPE_GENERIC;
    credential.TargetName = name.as_mut_ptr();
    credential.CredentialBlob = copy.as_mut_ptr();
    credential.CredentialBlobSize = size;
    credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
    // SAFETY: `credential` names a NUL-terminated UTF-16 buffer and `size` readable bytes, both alive
    // for the call, which only reads them.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        // SAFETY: reads the calling thread's last error, set by the call above.
        return Err(failed(unsafe { GetLastError() }));
    }
    Ok(())
}

/// Deletes the generic credential `target` (RC-130-104).
pub(super) fn delete(target: &str) -> Result<(), Failure> {
    let name: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    // SAFETY: `name` is a NUL-terminated UTF-16 buffer alive for the call.
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        // SAFETY: reads the calling thread's last error, set by the call above.
        let error = unsafe { GetLastError() };
        return Err(if error == ERROR_NOT_FOUND {
            Failure::new(FailureKind::NotFound)
        } else {
            failed(error)
        });
    }
    Ok(())
}

/// The text at `pointer`, `None` for null, empty or not UTF-16 (a target read back lossily
/// would name another credential).
///
/// # Safety
/// `pointer` is null or a NUL-terminated UTF-16 string alive for the call.
unsafe fn text(pointer: PWSTR) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    let mut length = 0;
    // SAFETY: the string is NUL-terminated (the caller's promise), so every unit up to the
    // NUL is readable.
    while unsafe { *pointer.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` units from `pointer` were just read.
    let units = unsafe { std::slice::from_raw_parts(pointer, length) };
    String::from_utf16(units)
        .ok()
        .filter(|text| !text.is_empty())
}

/// A call that failed with Windows' `error`.
fn failed(error: u32) -> Failure {
    Failure::coded(FailureKind::Io, "wincred_failed").with_param("error", error)
}
