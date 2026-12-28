//! What the drop target reads a source with: a data object's media, the object itself on the
//! thread that reads it, and the clipboard as one. The parent module says what may be asked for.

use std::{
    io::{self, Read},
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, DV_E_TYMED, S_OK},
        System::{
            Com::{
                FORMATETC, IBindCtx, IDataObject, IStream, STATFLAG_NONAME, STATSTG, STGMEDIUM,
                STREAM_SEEK_SET, StructuredStorage::IStorage, TYMED_HGLOBAL, TYMED_ISTORAGE,
                TYMED_ISTREAM,
            },
            Ole::{
                DROPEFFECT_COPY, DROPEFFECT_NONE, OleGetClipboard, OleInitialize, OleUninitialize,
                ReleaseStgMedium,
            },
        },
        UI::Shell::IDataObjectAsyncCapability,
    },
    core::{AgileReference, HRESULT, Interface, Result as ComResult},
};
use windows_sys::Win32::{
    Foundation::{E_ABORT, HGLOBAL},
    System::Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};

use super::{CONTENTS, LIST, ZONE, format, mail::Mail, request};
use crate::platform::virtual_files::{
    self, Contents, Extent, Handout, Item, ListError, Listing, Offer, OpenError, Source,
};

/// The most bytes of a list: more than [`virtual_files::MAX_ITEMS`] entries take.
const MAX_LIST: usize = 64 * 1024 * 1024;

/// What a data object handed out for one request; given back when dropped.
pub(super) struct Medium(STGMEDIUM);

impl Medium {
    pub(super) fn of(data: &IDataObject, wanted: &FORMATETC) -> ComResult<Self> {
        // SAFETY: a live data object; the request is read for the call, the medium is ours.
        unsafe { data.GetData(wanted) }.map(Self)
    }

    pub(super) fn memory(&self) -> Option<HGLOBAL> {
        if self.0.tymed != TYMED_HGLOBAL.0.cast_unsigned() {
            return None;
        }
        // SAFETY: the field `tymed` names.
        let memory = unsafe { self.0.u.hGlobal }.0;
        (!memory.is_null()).then_some(memory)
    }

    fn stream(&self) -> Option<IStream> {
        if self.0.tymed != TYMED_ISTREAM.0.cast_unsigned() {
            return None;
        }
        // SAFETY: the field `tymed` names; the clone holds a reference of its own.
        unsafe { &self.0.u.pstm }.as_ref().cloned()
    }

    fn storage(&self) -> Option<IStorage> {
        if self.0.tymed != TYMED_ISTORAGE.0.cast_unsigned() {
            return None;
        }
        // SAFETY: the field `tymed` names; the clone holds a reference of its own.
        unsafe { &self.0.u.pstg }.as_ref().cloned()
    }
}

impl Drop for Medium {
    fn drop(&mut self) {
        // SAFETY: the medium `GetData` filled in, released once, here.
        unsafe { ReleaseStgMedium(&raw mut self.0) };
    }
}

fn size_of_block(memory: HGLOBAL) -> usize {
    // SAFETY: a live block of global memory; its size in bytes, 0 when it is none.
    unsafe { GlobalSize(memory) }
}

/// The bytes of the global memory `memory` from `from` on, copied into `into`; how many.
fn copy_out(memory: HGLOBAL, from: usize, into: &mut [u8]) -> usize {
    let size = size_of_block(memory);
    // SAFETY: as above; locked for reading until the unlock below.
    let at = unsafe { GlobalLock(memory) };
    if at.is_null() {
        return 0;
    }
    // SAFETY: the locked block holds `size` readable bytes until the unlock.
    let bytes = unsafe { slice::from_raw_parts(at.cast::<u8>(), size) };
    let rest = bytes.get(from..).unwrap_or_default();
    let count = rest.len().min(into.len());
    into[..count].copy_from_slice(&rest[..count]);
    // SAFETY: pairs the lock above; the result says only whether other locks remain.
    let _ = unsafe { GlobalUnlock(memory) };
    count
}

/// OLE on this thread for as long as the guard lives.
pub(super) struct Ole;

impl Ole {
    pub(super) fn init() -> Option<Self> {
        // SAFETY: no pointers; a success is balanced in `drop`, on the same thread.
        unsafe { OleInitialize(None) }.ok().map(|()| Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: balances `init` on this thread; what needs OLE is dropped before the guard.
        unsafe { OleUninitialize() };
    }
}

/// A dropped data object with virtual files.
pub(super) struct Handed {
    data: AgileReference<IDataObject>,
    /// The source was told that its files are read in the background, and waits for the end.
    waits: AtomicBool,
}

impl Handed {
    pub(super) fn take(data: &IDataObject) -> Option<Self> {
        let agile = AgileReference::new(data).ok()?;
        let waits = data
            .cast::<IDataObjectAsyncCapability>()
            .is_ok_and(|source| {
                // SAFETY: a live interface of the source, asked and told on the drop's thread, as
                // its contract wants it.
                unsafe {
                    source.GetAsyncMode().is_ok_and(|on| on.as_bool())
                        && source.StartOperation(None::<&IBindCtx>).is_ok()
                }
            });
        Some(Self {
            data: agile,
            waits: AtomicBool::new(waits),
        })
    }

    /// Tells a source that waits that its files were `taken`, or not.
    fn end(&self, taken: bool) {
        if !self.waits.swap(false, Ordering::Relaxed) {
            return;
        }
        let Some(_ole) = Ole::init() else {
            return;
        };
        let source = self.data.resolve().and_then(|data| data.cast());
        let Ok(source): ComResult<IDataObjectAsyncCapability> = source else {
            return;
        };
        let (result, effect) = if taken {
            (S_OK, DROPEFFECT_COPY)
        } else {
            (HRESULT(E_ABORT), DROPEFFECT_NONE)
        };
        // SAFETY: a live interface of the source; ends the operation `take` started, once.
        let _ = unsafe { source.EndOperation(result, None::<&IBindCtx>, effect.0) };
    }
}

impl Drop for Handed {
    fn drop(&mut self) {
        // Refused before it was opened, or its thread died: the source must not wait for ever.
        self.end(false);
    }
}

impl Offer for Arc<Handed> {
    fn open(&self) -> Option<Box<dyn Source>> {
        let ole = Ole::init()?;
        Some(Box::new(Open {
            data: self.data.resolve().ok()?,
            handed: Some(Self::clone(self)),
            _ole: ole,
        }))
    }
}

/// The clipboard as an offer.
pub(super) struct OnClipboard;

impl Offer for OnClipboard {
    fn open(&self) -> Option<Box<dyn Source>> {
        let ole = Ole::init()?;
        Some(Box::new(Open {
            // SAFETY: OLE runs on this thread until `ole` drops, after the data object.
            data: unsafe { OleGetClipboard() }.ok()?,
            handed: None,
            _ole: ole,
        }))
    }
}

/// A data object on the thread that reads it.
struct Open {
    data: IDataObject,
    handed: Option<Arc<Handed>>,
    /// Last: the data object goes before OLE does.
    _ole: Ole,
}

impl Source for Open {
    fn listing(&self) -> Result<Listing, ListError> {
        let list = format(LIST).ok_or(ListError::Unreadable)?;
        let wanted = request(list, -1, TYMED_HGLOBAL.0);
        let medium = Medium::of(&self.data, &wanted).map_err(|_| ListError::Unreadable)?;
        let memory = medium.memory().ok_or(ListError::Unreadable)?;
        let size = size_of_block(memory);
        if size > MAX_LIST {
            return Err(ListError::TooMany);
        }
        let mut bytes = vec![0; size];
        let count = copy_out(memory, 0, &mut bytes);
        virtual_files::decode(&bytes[..count])
    }

    fn open(&self, item: &Item) -> Result<Handout<'_>, OpenError> {
        let index = i32::try_from(item.index).map_err(|_| OpenError::Failed)?;
        let contents = format(CONTENTS).ok_or(OpenError::Failed)?;
        let bytes = request(contents, index, TYMED_ISTREAM.0 | TYMED_HGLOBAL.0);
        let medium = Medium::of(&self.data, &bytes).or_else(|error| {
            // A whole mail is a storage only. Asked for on its own: Outlook is said to refuse a
            // request that names it beside others.
            let whole = request(contents, index, TYMED_ISTORAGE.0);
            Medium::of(&self.data, &whole).map_err(|_| {
                if [DV_E_TYMED, DV_E_FORMATETC].contains(&error.code()) {
                    OpenError::OtherForm
                } else {
                    OpenError::Failed
                }
            })
        })?;
        if let Some(storage) = medium.storage() {
            return Ok(Handout::Storage(Box::new(Mail::new(storage, medium))));
        }
        if let Some(stream) = medium.stream() {
            // SAFETY: a live stream. One that was read before stands at its end; one that cannot
            // go back stands at its start.
            let _ = unsafe { stream.Seek(0, STREAM_SEEK_SET, None) };
            let mut stat = STATSTG::default();
            // SAFETY: as above; `stat` is ours, and without the name nothing in it is to be freed.
            let own = unsafe { stream.Stat(&raw mut stat, STATFLAG_NONAME) };
            return Ok(Handout::File(Contents {
                extent: Extent::Stream(own.is_ok().then_some(stat.cbSize)),
                reader: Box::new(Stream(stream)),
            }));
        }
        let memory = medium.memory().ok_or(OpenError::OtherForm)?;
        Ok(Handout::File(Contents {
            extent: Extent::Block(size_of_block(memory) as u64),
            reader: Box::new(Block { medium, at: 0 }),
        }))
    }

    fn zone(&self) -> Option<u32> {
        // One number for all files of the source.
        let wanted = request(format(ZONE)?, -1, TYMED_HGLOBAL.0);
        let medium = Medium::of(&self.data, &wanted).ok()?;
        let mut number = [0; 4];
        let count = copy_out(medium.memory()?, 0, &mut number);
        (count == number.len()).then(|| u32::from_le_bytes(number))
    }

    fn finish(&self, taken: bool) {
        if let Some(handed) = &self.handed {
            handed.end(taken);
        }
    }
}

/// A file's bytes as a stream.
struct Stream(IStream);

impl Read for Stream {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let want = u32::try_from(into.len()).unwrap_or(u32::MAX);
        let mut got = 0;
        // SAFETY: a live stream; `into` has room for the `want` bytes asked for, `got` is ours.
        let result = unsafe {
            self.0
                .Read(into.as_mut_ptr().cast(), want, Some(&raw mut got))
        };
        // The end is a success with fewer bytes, down to none.
        result.ok().map_err(io::Error::other)?;
        Ok((got as usize).min(into.len()))
    }
}

/// A file's bytes in global memory.
struct Block {
    medium: Medium,
    at: usize,
}

impl Read for Block {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self
            .medium
            .memory()
            .map_or(0, |memory| copy_out(memory, self.at, into));
        self.at += count;
        Ok(count)
    }
}
