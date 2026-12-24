//! The calls into `amsi.dll` (RC-130-61), and all the `unsafe` of this crate. The library is loaded from
//! System32 at the first question and never named in the import table, so a program that checks
//! nothing never has it in its process; once loaded it stays until the program ends.
//!
//! Five functions of AMSI are called and no other (`source_tests.rs`). `windows-sys` gives their
//! types, not the functions: those would put the library into the import table.

#![allow(
    unsafe_code,
    reason = "AMSI has no safe wrapper, and loading it only when it is needed takes \
              LoadLibraryExW, GetProcAddress and a cast of each address to the function's \
              signature; every block says why it holds"
)]

use std::{ffi::c_void, io, mem::transmute, ptr, sync::OnceLock};

use windows_sys::{
    Win32::System::{
        Antimalware::{
            AMSI_RESULT, AMSI_RESULT_BLOCKED_BY_ADMIN_END, AMSI_RESULT_BLOCKED_BY_ADMIN_START,
            AMSI_RESULT_CLEAN, AMSI_RESULT_DETECTED, HAMSICONTEXT, HAMSISESSION,
        },
        LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HRESULT, PCWSTR},
    w,
};
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

use super::{BLOCKED_END, BLOCKED_START, Context, DETECTED, Failure, Library};

/// Where a virus protection registers itself, one key each.
const PROVIDERS: &str = r"SOFTWARE\Microsoft\AMSI\Providers";
const S_OK: HRESULT = 0;
/// `ERROR_INVALID_DATA`, for a registry error without a number.
const INVALID_DATA: i32 = 13;
/// In place of a result until AMSI writes one: no number of AMSI's is negative.
const UNANSWERED: AMSI_RESULT = -1;

// The portable half counts as Windows' header does.
const _: () = assert!(
    DETECTED == AMSI_RESULT_DETECTED
        && BLOCKED_START == AMSI_RESULT_BLOCKED_BY_ADMIN_START
        && BLOCKED_END == AMSI_RESULT_BLOCKED_BY_ADMIN_END
        && AMSI_RESULT_CLEAN == 0
);

/// `HRESULT AmsiInitialize(LPCWSTR appName, HAMSICONTEXT *amsiContext)`.
type Initialize = unsafe extern "system" fn(PCWSTR, *mut HAMSICONTEXT) -> HRESULT;
/// `HRESULT AmsiOpenSession(HAMSICONTEXT amsiContext, HAMSISESSION *amsiSession)`.
type OpenSession = unsafe extern "system" fn(HAMSICONTEXT, *mut HAMSISESSION) -> HRESULT;
/// `HRESULT AmsiScanBuffer(HAMSICONTEXT amsiContext, PVOID buffer, ULONG length,
/// LPCWSTR contentName, HAMSISESSION amsiSession, AMSI_RESULT *result)`.
type ScanBuffer = unsafe extern "system" fn(
    HAMSICONTEXT,
    *const c_void,
    u32,
    PCWSTR,
    HAMSISESSION,
    *mut AMSI_RESULT,
) -> HRESULT;
/// `void AmsiCloseSession(HAMSICONTEXT amsiContext, HAMSISESSION amsiSession)`.
type CloseSession = unsafe extern "system" fn(HAMSICONTEXT, HAMSISESSION);
/// `void AmsiUninitialize(HAMSICONTEXT amsiContext)`.
type Uninitialize = unsafe extern "system" fn(HAMSICONTEXT);

#[derive(Clone, Copy)]
struct Functions {
    initialize: Initialize,
    open_session: OpenSession,
    scan_buffer: ScanBuffer,
    close_session: CloseSession,
    uninitialize: Uninitialize,
}

/// The functions, looked up once they are found; a failure is tried anew the next time.
fn functions() -> Option<Functions> {
    static FUNCTIONS: OnceLock<Functions> = OnceLock::new();
    if let Some(functions) = FUNCTIONS.get() {
        return Some(*functions);
    }
    let functions = load()?;
    Some(*FUNCTIONS.get_or_init(|| functions))
}

fn load() -> Option<Functions> {
    // SAFETY: the name is a NUL-terminated constant, and the reserved file handle is null as
    // documented. Only System32 is searched, so no other library of that name is loaded. The handle
    // is never freed: the functions stay valid for the process's life.
    let library = unsafe {
        LoadLibraryExW(
            w!("amsi.dll"),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if library.is_null() {
        return None;
    }
    // SAFETY: a live module handle and NUL-terminated names.
    let (initialize, open_session, scan_buffer, close_session, uninitialize) = unsafe {
        (
            GetProcAddress(library, c"AmsiInitialize".as_ptr().cast())?,
            GetProcAddress(library, c"AmsiOpenSession".as_ptr().cast())?,
            GetProcAddress(library, c"AmsiScanBuffer".as_ptr().cast())?,
            GetProcAddress(library, c"AmsiCloseSession".as_ptr().cast())?,
            GetProcAddress(library, c"AmsiUninitialize".as_ptr().cast())?,
        )
    };
    // SAFETY: each address is the export of that name in Windows' own amsi.dll, whose signature in
    // amsi.h is the type it becomes; a function pointer to a function pointer of the same size.
    Some(unsafe {
        Functions {
            initialize: transmute::<unsafe extern "system" fn() -> isize, Initialize>(initialize),
            open_session: transmute::<unsafe extern "system" fn() -> isize, OpenSession>(
                open_session,
            ),
            scan_buffer: transmute::<unsafe extern "system" fn() -> isize, ScanBuffer>(scan_buffer),
            close_session: transmute::<unsafe extern "system" fn() -> isize, CloseSession>(
                close_session,
            ),
            uninitialize: transmute::<unsafe extern "system" fn() -> isize, Uninitialize>(
                uninitialize,
            ),
        }
    })
}

/// Windows' own `amsi.dll`.
pub(super) struct Dll;

impl Library for Dll {
    fn has_provider(&self) -> Result<bool, Failure> {
        let failed =
            |error: io::Error| Failure::Registry(error.raw_os_error().unwrap_or(INVALID_DATA));
        let providers = match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(PROVIDERS) {
            Ok(providers) => providers,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(failed(error)),
        };
        match providers.enum_keys().next() {
            None => Ok(false),
            Some(Ok(_)) => Ok(true),
            Some(Err(error)) => Err(failed(error)),
        }
    }

    fn open(&self, app: &str) -> Result<Box<dyn Context>, Failure> {
        let functions = functions().ok_or(Failure::NoLibrary)?;
        Ok(Box::new(Open::new(functions, app)?))
    }
}

/// An initialized context with the session open in it, if any. The two handles are made and closed
/// only here, so they are valid while they are not null; being raw pointers, they keep the whole on
/// one thread.
struct Open {
    functions: Functions,
    context: HAMSICONTEXT,
    /// Null when no session is open.
    session: HAMSISESSION,
}

impl Open {
    fn new(functions: Functions, app: &str) -> Result<Self, Failure> {
        let app = wide(app);
        let mut context: HAMSICONTEXT = ptr::null_mut();
        // SAFETY: `app` is NUL-terminated and `context` a place for the handle; both live through
        // the call.
        let code = unsafe { (functions.initialize)(app.as_ptr(), &raw mut context) };
        if code != S_OK || context.is_null() {
            return Err(Failure::Call {
                call: "AmsiInitialize",
                code,
            });
        }
        Ok(Self {
            functions,
            context,
            session: ptr::null_mut(),
        })
    }
}

impl Context for Open {
    fn open_session(&mut self) -> Result<(), Failure> {
        self.close_session();
        let mut session: HAMSISESSION = ptr::null_mut();
        // SAFETY: the context is open until `self` is dropped; `session` is a place for the handle
        // and lives through the call.
        let code = unsafe { (self.functions.open_session)(self.context, &raw mut session) };
        if code != S_OK || session.is_null() {
            return Err(Failure::Call {
                call: "AmsiOpenSession",
                code,
            });
        }
        self.session = session;
        Ok(())
    }

    fn close_session(&mut self) {
        if !self.session.is_null() {
            // SAFETY: context and session are open; the session is forgotten right after.
            unsafe { (self.functions.close_session)(self.context, self.session) };
            self.session = ptr::null_mut();
        }
    }

    fn scan(&mut self, name: &str, bytes: &[u8]) -> Result<i32, Failure> {
        let length = u32::try_from(bytes.len()).map_err(|_| Failure::TooLarge)?;
        let name = wide(name);
        let mut result = UNANSWERED;
        // SAFETY: the context is open, and the session is an open one of this context or null,
        // which AMSI takes for none. `bytes` has `length` bytes, which are only read, `name` is
        // NUL-terminated and `result` a place for the number; all three live through the call,
        // which returns only when the content was looked at.
        let code = unsafe {
            (self.functions.scan_buffer)(
                self.context,
                bytes.as_ptr().cast(),
                length,
                name.as_ptr(),
                self.session,
                &raw mut result,
            )
        };
        if code != S_OK {
            return Err(Failure::Call {
                call: "AmsiScanBuffer",
                code,
            });
        }
        Ok(result)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.close_session();
        // SAFETY: the context is open, no session is left in it, and nothing uses it afterwards.
        unsafe { (self.functions.uninitialize)(self.context) };
    }
}

/// `text` for Windows, NUL-terminated.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod measure;
#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
