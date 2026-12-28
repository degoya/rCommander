//! A whole mail (RC-130-99): the compound storage another program hands over, copied by Windows into
//! a new compound file, which is what a `.msg` file is. Windows writes that file through
//! [`FileBytes`], so every write passes the limit and the cancel of `platform/virtual_files/mail.rs`:
//! `IStorage::CopyTo` itself knows neither, and the source may be as large as it likes.

use std::{ffi::c_void, ptr, slice, sync::Arc};

use windows::{
    Win32::{
        Foundation::{
            STG_E_INVALIDFUNCTION, STG_E_INVALIDPOINTER, STG_E_READFAULT, STG_E_WRITEFAULT,
        },
        System::Com::{
            STATSTG, STGC_DEFAULT, STGM_CREATE, STGM_READ, STGM_READWRITE, STGM_SHARE_EXCLUSIVE,
            STGTY_LOCKBYTES,
            StructuredStorage::{
                ILockBytes, ILockBytes_Impl, IStorage, StgCreateDocfileOnILockBytes,
            },
        },
    },
    core::{PCWSTR, Result as ComResult, implement, w},
};

use super::source::Medium;
use crate::platform::virtual_files::mail::{SaveError, Storage, Target};

/// The stream every mail has right in its storage ([MS-OXMSG], 2.4), and no other document.
const PROPERTIES: PCWSTR = w!("__properties_version1.0");

/// A storage a source handed over.
pub(super) struct Mail {
    storage: IStorage,
    /// After the storage: what it came in, given back last.
    _medium: Medium,
}

impl Mail {
    pub(super) fn new(storage: IStorage, medium: Medium) -> Self {
        Self {
            storage,
            _medium: medium,
        }
    }
}

impl Storage for Mail {
    fn save(&self, to: &Arc<Target>) -> Result<(), SaveError> {
        let bytes: ILockBytes = FileBytes(Arc::clone(to)).into();
        let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
        // SAFETY: a live object of ours on this thread; the storage holds a reference of its own.
        let file = unsafe { StgCreateDocfileOnILockBytes(&bytes, mode, 0) }
            .map_err(|_| SaveError::Failed)?;
        // SAFETY: two live storages on this thread, nothing excluded; what Windows writes goes
        // through `FileBytes`.
        unsafe { self.storage.CopyTo(None, None, &file) }.map_err(|_| SaveError::Failed)?;
        // SAFETY: our storage and a NUL-terminated name; the stream is closed again at once.
        let properties =
            unsafe { file.OpenStream(PROPERTIES, None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0) };
        if properties.is_err() {
            return Err(SaveError::NoMail);
        }
        drop(properties);
        // SAFETY: our storage; writes out what it still holds.
        unsafe { file.Commit(STGC_DEFAULT.0.cast_unsigned()) }.map_err(|_| SaveError::Failed)
    }
}

/// The new file as Windows' compound files want one: bytes at any place.
#[implement(ILockBytes)]
struct FileBytes(Arc<Target>);

#[allow(
    non_snake_case,
    reason = "the methods have the names of the COM interface"
)]
impl ILockBytes_Impl for FileBytes_Impl {
    fn ReadAt(&self, at: u64, into: *mut c_void, count: u32, got: *mut u32) -> ComResult<()> {
        let bytes = self.0.read_at(at, count).map_err(|_| STG_E_READFAULT)?;
        if into.is_null() && !bytes.is_empty() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        if !bytes.is_empty() {
            // SAFETY: the caller's buffer has room for `count` bytes, and `read_at` returns no more;
            // `bytes` is ours and lies elsewhere.
            unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), into.cast::<u8>(), bytes.len()) };
        }
        tell(got, bytes.len());
        Ok(())
    }

    fn WriteAt(&self, at: u64, from: *const c_void, count: u32, put: *mut u32) -> ComResult<()> {
        tell(put, 0);
        if count == 0 {
            return Ok(());
        }
        if from.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        // SAFETY: the caller's buffer holds `count` bytes for the call.
        let bytes = unsafe { slice::from_raw_parts(from.cast::<u8>(), count as usize) };
        self.0.write_at(at, bytes).map_err(|_| STG_E_WRITEFAULT)?;
        tell(put, bytes.len());
        Ok(())
    }

    fn Flush(&self) -> ComResult<()> {
        Ok(())
    }

    fn SetSize(&self, to: u64) -> ComResult<()> {
        Ok(self.0.set_len(to).map_err(|_| STG_E_WRITEFAULT)?)
    }

    fn LockRegion(&self, _: u64, _: u64, _: u32) -> ComResult<()> {
        // Nobody else has the file: no region is ever locked, which an implementation may say so.
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> ComResult<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Stat(&self, stat: *mut STATSTG, _: u32) -> ComResult<()> {
        if stat.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        let own = STATSTG {
            r#type: STGTY_LOCKBYTES.0.cast_unsigned(),
            cbSize: self.0.len(),
            ..STATSTG::default()
        };
        // SAFETY: the caller's place for one `STATSTG`, which has no name to free.
        unsafe { stat.write(own) };
        Ok(())
    }
}

/// Tells the caller how many bytes went over, if it wants to know.
fn tell(place: *mut u32, count: usize) {
    // SAFETY: the caller's place for the count, valid for the call, or none.
    if let Some(place) = unsafe { place.as_mut() } {
        *place = u32::try_from(count).unwrap_or(u32::MAX);
    }
}
