//! The memory the vault's key lies in: a page of its own that the system is asked to keep out of
//! its swap space or page file (RC-130-85).
//!
//! A lock holds for whole pages and is not counted: two keys on one page would lose it both when
//! the first is freed. So every key maps a page for itself, locks it before a byte of the key is
//! written, and frees it after [`crate::kdf::VaultKey`] has wiped it. Where the system refuses
//! the lock or the page, the key lies in ordinary memory as it did before; the log says so once.
//!
//! The only `unsafe` code of the crate.
#![allow(
    unsafe_code,
    reason = "mapping and locking a page has no safe wrapper (owner, 2026-12-26)"
)]

use std::{io, ptr::NonNull, sync::Once};

use crate::kdf::KEY_LEN;

/// The key's bytes, all zero at first. Wiping them is the owner's part, before this is dropped.
pub(crate) struct KeyMemory(Place);

enum Place {
    Page(Page),
    /// No page was to be had. Boxed, so moving it copies no key bytes.
    Heap(Box<[u8; KEY_LEN]>),
}

impl KeyMemory {
    pub(crate) fn new() -> Self {
        let (memory, refused) = Self::from_steps(Page::map, Page::lock);
        if let Some(error) = refused {
            static NOTED: Once = Once::new();
            NOTED.call_once(|| {
                tracing::warn!(
                    %error,
                    "the system does not keep the vault's key out of its swap space; the vault opens all the same"
                );
            });
        }
        memory
    }

    /// Memory from `map` locked with `lock`, and why it is not locked, if it is not.
    fn from_steps(
        map: impl FnOnce() -> io::Result<Page>,
        lock: impl FnOnce(&mut Page) -> io::Result<()>,
    ) -> (Self, Option<io::Error>) {
        match map() {
            Ok(mut page) => {
                let refused = lock(&mut page).err();
                (Self(Place::Page(page)), refused)
            }
            Err(error) => (Self(Place::Heap(Box::new([0; KEY_LEN]))), Some(error)),
        }
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        match &self.0 {
            Place::Page(page) => page.bytes(),
            Place::Heap(bytes) => bytes.as_slice(),
        }
    }

    pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
        match &mut self.0 {
            Place::Page(page) => page.bytes_mut(),
            Place::Heap(bytes) => bytes.as_mut_slice(),
        }
    }
}

/// A mapping of its own, one page long: the system rounds [`KEY_LEN`] up to its page size, here
/// and in every call below.
struct Page {
    start: NonNull<u8>,
    locked: bool,
}

// SAFETY: `Page` alone owns its mapping, which belongs to the process and to no thread; reading
// takes `&self` and writing `&mut self`, as with a `Box`.
unsafe impl Send for Page {}
// SAFETY: as above; `&Page` only reads.
unsafe impl Sync for Page {}

impl Page {
    fn map() -> io::Result<Self> {
        Ok(Self {
            start: system::map()?,
            locked: false,
        })
    }

    fn lock(&mut self) -> io::Result<()> {
        // SAFETY: `start` is the live mapping this value owns.
        unsafe { system::lock(self.start) }?;
        self.locked = true;
        Ok(())
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping is readable, at least `KEY_LEN` bytes long, zeroed by the system and
        // lives as long as `self`; nobody writes to it while `self` is borrowed.
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), KEY_LEN) }
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `bytes`, writable as well; `&mut self` makes this the only reference.
        unsafe { std::slice::from_raw_parts_mut(self.start.as_ptr(), KEY_LEN) }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // SAFETY: the mapping is this value's own and still there; nothing refers to it any more,
        // and it is not used after `unmap`.
        unsafe {
            if self.locked {
                system::unlock(self.start);
            }
            system::unmap(self.start);
        }
    }
}

/// `mmap` and `mlock`. A failed `munlock` or `munmap` has no remedy, and unmapping ends the lock.
#[cfg(unix)]
mod system {
    use std::{ffi::c_void, io, num::NonZeroUsize, ptr::NonNull};

    use nix::sys::mman::{MapFlags, ProtFlags, mlock, mmap_anonymous, munlock, munmap};

    use crate::kdf::KEY_LEN;

    const LENGTH: NonZeroUsize = NonZeroUsize::new(KEY_LEN).expect("a key has bytes");

    pub(super) fn map() -> io::Result<NonNull<u8>> {
        // SAFETY: a new private mapping at an address the system picks touches no other memory.
        let start = unsafe {
            mmap_anonymous(
                None,
                LENGTH,
                ProtFlags::PROT_READ | ProtFlags::PROT_WRITE,
                MapFlags::MAP_PRIVATE,
            )
        }?;
        Ok(start.cast())
    }

    /// # Safety
    ///
    /// `start` is from [`map`] and not unmapped.
    pub(super) unsafe fn lock(start: NonNull<u8>) -> io::Result<()> {
        // SAFETY: the caller's promise; the call changes no contents.
        unsafe { mlock(start.cast::<c_void>(), KEY_LEN) }?;
        Ok(())
    }

    /// # Safety
    ///
    /// As for [`lock`].
    pub(super) unsafe fn unlock(start: NonNull<u8>) {
        // SAFETY: the caller's promise; the call changes no contents.
        let _ = unsafe { munlock(start.cast::<c_void>(), KEY_LEN) };
    }

    /// # Safety
    ///
    /// As for [`lock`]; nothing uses the memory afterwards.
    pub(super) unsafe fn unmap(start: NonNull<u8>) {
        // SAFETY: the caller's promise; the length is the one mapped.
        let _ = unsafe { munmap(start.cast::<c_void>(), KEY_LEN) };
    }
}

/// `VirtualAlloc` and `VirtualLock`. A failed `VirtualUnlock` or `VirtualFree` has no remedy, and
/// freeing ends the lock.
#[cfg(windows)]
mod system {
    use std::{ffi::c_void, io, ptr, ptr::NonNull};

    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        VirtualLock, VirtualUnlock,
    };

    use crate::kdf::KEY_LEN;

    pub(super) fn map() -> io::Result<NonNull<u8>> {
        // SAFETY: a new region at an address the system picks touches no other memory.
        let start = unsafe {
            VirtualAlloc(
                ptr::null(),
                KEY_LEN,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        NonNull::new(start.cast()).ok_or_else(io::Error::last_os_error)
    }

    /// # Safety
    ///
    /// `start` is from [`map`] and not freed.
    pub(super) unsafe fn lock(start: NonNull<u8>) -> io::Result<()> {
        // SAFETY: the caller's promise; the call changes no contents.
        if unsafe { VirtualLock(start.as_ptr().cast::<c_void>(), KEY_LEN) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// # Safety
    ///
    /// As for [`lock`].
    pub(super) unsafe fn unlock(start: NonNull<u8>) {
        // SAFETY: the caller's promise; the call changes no contents.
        unsafe { VirtualUnlock(start.as_ptr().cast::<c_void>(), KEY_LEN) };
    }

    /// # Safety
    ///
    /// As for [`lock`]; nothing uses the memory afterwards.
    pub(super) unsafe fn unmap(start: NonNull<u8>) {
        // SAFETY: the caller's promise; `MEM_RELEASE` takes the region's start and no length.
        unsafe { VirtualFree(start.as_ptr().cast::<c_void>(), 0, MEM_RELEASE) };
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
