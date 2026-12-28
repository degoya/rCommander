//! The main window's drop target (RC-130-97), in place of winit's: winit's takes files with paths
//! (`CF_HDROP`) and nothing else, and it cannot be wrapped - it is out of reach once registered and
//! its `QueryInterface` aborts. This one takes the same files the same way, and virtual files too
//! ("FileGroupDescriptorW", "FileContents"): out of a ZIP the Explorer shows, a mail's attachments.
//! winit's window procedure revokes whatever target is registered when the window goes.
//!
//! `Drop` only takes a reference and returns, so neither window waits for the bytes: they are read
//! on a thread of their own (`app/drag/receive.rs`) through an agile reference, and a source that
//! knows `IDataObjectAsyncCapability` is told when that starts and ends. The list and the bytes are
//! hostile input; `platform/virtual_files.rs` and its `store.rs` check them.

#![allow(
    unsafe_code,
    reason = "a drop target and a data object's formats exist only as COM interfaces and calls on \
              global memory, unsafe fns of the windows crates; every block says why it holds \
              (owner, 2026-12-27: a drop target and these formats, nothing more)"
)]

use std::{
    ffi::OsString,
    io::{self, Read},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr, slice,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use iced::{
    Task,
    futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender},
    window,
};
use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, DV_E_TYMED, HWND, POINTL, S_OK},
        System::{
            Com::{
                DVASPECT_CONTENT, FORMATETC, IBindCtx, IDataObject, IStream, STATFLAG_NONAME,
                STATSTG, STGMEDIUM, STREAM_SEEK_SET, TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
                OleGetClipboard, OleInitialize, OleUninitialize, RegisterDragDrop,
                ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::IDataObjectAsyncCapability,
    },
    core::{AgileReference, HRESULT, Interface, Ref, Result as ComResult, implement},
};
use windows_sys::Win32::{
    Foundation::{E_ABORT, HGLOBAL},
    System::{
        DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_HDROP,
    },
    UI::Shell::DragQueryFileW,
};

use super::context_menu::wide;
use crate::{
    native_window,
    platform::virtual_files::{
        self, Contents, Dropped, Extent, Item, ListError, Listing, Offer, Offered, OpenError,
        Source,
    },
};

/// `CFSTR_FILEDESCRIPTORW` and `CFSTR_FILECONTENTS`.
const LIST: &str = "FileGroupDescriptorW";
const CONTENTS: &str = "FileContents";
/// The most bytes of a list: more than [`virtual_files::MAX_ITEMS`] entries take.
const MAX_LIST: usize = 64 * 1024 * 1024;

/// Takes the main window's drops over from winit; every drop from then on.
pub fn install() -> Task<Dropped> {
    native_window::on_window(register, || None)
        .then(|drops| drops.map_or_else(Task::none, |drops| Task::run(drops, |dropped| dropped)))
}

/// The virtual files on the clipboard, if it holds any; read when the offer is opened.
pub fn on_clipboard() -> Option<Offered> {
    let list = format(LIST)?;
    // SAFETY: no pointers; asks what the clipboard holds without opening it.
    let there = unsafe { IsClipboardFormatAvailable(u32::from(list)) } != 0;
    there.then(|| Offered::new(OnClipboard))
}

fn register(window: &dyn window::Window) -> Option<UnboundedReceiver<Dropped>> {
    let hwnd = HWND(native_window::raw_hwnd(native_window::hwnd_of(window)?));
    let (out, drops) = mpsc::unbounded();
    let target: IDropTarget = DropTarget::new(out).into();
    // SAFETY: the live window of this thread, on which winit started OLE and registered its own
    // target; OLE lets go of that one, winit keeps its own reference to it.
    let _ = unsafe { RevokeDragDrop(hwnd) };
    // SAFETY: as above; OLE takes a reference of its own to the target, released by the revoke in
    // winit's window procedure when the window is destroyed.
    if let Err(error) = unsafe { RegisterDragDrop(hwnd, &target) } {
        tracing::error!(%error, "the window takes no dropped files");
        return None;
    }
    Some(drops)
}

/// The id of the registered clipboard format `name`.
fn format(name: &str) -> Option<u16> {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and outlives the call.
    let id = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    u16::try_from(id).ok().filter(|&id| id != 0)
}

/// The request for `format`, the entry `index` of it (-1: all), as `tymed`.
fn request(format: u16, index: i32, tymed: i32) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed: tymed.cast_unsigned(),
    }
}

#[implement(IDropTarget)]
struct DropTarget {
    out: UnboundedSender<Dropped>,
    /// What the pointer shows for the drag over the window (`DROPEFFECT`).
    effect: AtomicU32,
}

impl DropTarget {
    fn new(out: UnboundedSender<Dropped>) -> Self {
        Self {
            out,
            effect: AtomicU32::new(DROPEFFECT_NONE.0),
        }
    }
}

#[allow(
    non_snake_case,
    reason = "the methods have the names of the COM interface"
)]
impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ComResult<()> {
        let allowed = get(effect);
        let taken = data.ok().is_ok_and(|data| {
            // Files with paths are always taken, as winit does; virtual ones only as a copy.
            files(data).is_some() || (allowed.0 & DROPEFFECT_COPY.0 != 0 && has_list(data))
        });
        let shown = DROPEFFECT(if taken { DROPEFFECT_COPY.0 } else { 0 });
        self.effect.store(shown.0, Ordering::Relaxed);
        set(effect, shown);
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        _at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ComResult<()> {
        set(effect, DROPEFFECT(self.effect.load(Ordering::Relaxed)));
        Ok(())
    }

    fn DragLeave(&self) -> ComResult<()> {
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ComResult<()> {
        let data = data.ok()?;
        let dropped = if let Some(paths) = files(data) {
            // The effect stays as the source gave it, as winit leaves it.
            Dropped::Files(paths)
        } else if let Some(handed) = has_list(data).then(|| Handed::take(data)).flatten() {
            set(effect, DROPEFFECT_COPY);
            Dropped::Virtual(Offered::new(Arc::new(handed)))
        } else {
            set(effect, DROPEFFECT_NONE);
            return Ok(());
        };
        // The window is closing when nobody listens any more.
        let _ = self.out.unbounded_send(dropped);
        Ok(())
    }
}

fn get(effect: *mut DROPEFFECT) -> DROPEFFECT {
    // SAFETY: OLE passes a pointer to an effect that is valid for the call, or none.
    unsafe { effect.as_ref() }.copied().unwrap_or_default()
}

fn set(effect: *mut DROPEFFECT, to: DROPEFFECT) {
    // SAFETY: OLE passes a pointer to an effect that is valid and ours for the call, or none.
    if let Some(effect) = unsafe { effect.as_mut() } {
        *effect = to;
    }
}

/// The paths of the files in `data`; `None` when it has none (`CF_HDROP`).
fn files(data: &IDataObject) -> Option<Vec<PathBuf>> {
    let medium = Medium::of(data, &request(CF_HDROP, -1, TYMED_HGLOBAL.0)).ok()?;
    let drop = medium.memory()?;
    // SAFETY: `drop` is the medium's HDROP, alive until `medium` drops; without a buffer the call
    // only counts.
    let count = unsafe { DragQueryFileW(drop, u32::MAX, ptr::null_mut(), 0) };
    let path = |index: u32| {
        // SAFETY: as above; the length of one path without its NUL.
        let len = unsafe { DragQueryFileW(drop, index, ptr::null_mut(), 0) };
        let mut units = vec![0_u16; len as usize + 1];
        // SAFETY: as above; `units` has room for the `len + 1` units it is said to have.
        let got = unsafe { DragQueryFileW(drop, index, units.as_mut_ptr(), len + 1) };
        units.truncate(got as usize);
        PathBuf::from(OsString::from_wide(&units))
    };
    Some((0..count).map(path).collect())
}

/// Whether `data` offers a list of virtual files.
fn has_list(data: &IDataObject) -> bool {
    format(LIST).is_some_and(|list| {
        let wanted = request(list, -1, TYMED_HGLOBAL.0);
        // SAFETY: a live data object; the request is read for the call.
        unsafe { data.QueryGetData(&raw const wanted) == S_OK }
    })
}

/// What a data object handed out for one request; given back when dropped.
struct Medium(STGMEDIUM);

impl Medium {
    fn of(data: &IDataObject, wanted: &FORMATETC) -> ComResult<Self> {
        // SAFETY: a live data object; the request is read for the call, the medium is ours.
        unsafe { data.GetData(wanted) }.map(Self)
    }

    fn memory(&self) -> Option<HGLOBAL> {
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
struct Ole;

impl Ole {
    fn init() -> Option<Self> {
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
struct Handed {
    data: AgileReference<IDataObject>,
    /// The source was told that its files are read in the background, and waits for the end.
    waits: AtomicBool,
}

impl Handed {
    fn take(data: &IDataObject) -> Option<Self> {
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
struct OnClipboard;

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

    fn open(&self, item: &Item) -> Result<Contents<'_>, OpenError> {
        let index = i32::try_from(item.index).map_err(|_| OpenError::Failed)?;
        let contents = format(CONTENTS).ok_or(OpenError::Failed)?;
        let wanted = request(contents, index, TYMED_ISTREAM.0 | TYMED_HGLOBAL.0);
        let medium = Medium::of(&self.data, &wanted).map_err(|error| {
            // A whole mail is a compound storage, no file's bytes.
            if [DV_E_TYMED, DV_E_FORMATETC].contains(&error.code()) {
                OpenError::OtherForm
            } else {
                OpenError::Failed
            }
        })?;
        if let Some(stream) = medium.stream() {
            // SAFETY: a live stream. One that was read before stands at its end; one that cannot
            // go back stands at its start.
            let _ = unsafe { stream.Seek(0, STREAM_SEEK_SET, None) };
            let mut stat = STATSTG::default();
            // SAFETY: as above; `stat` is ours, and without the name nothing in it is to be freed.
            let own = unsafe { stream.Stat(&raw mut stat, STATFLAG_NONAME) };
            return Ok(Contents {
                extent: Extent::Stream(own.is_ok().then_some(stat.cbSize)),
                reader: Box::new(Stream(stream)),
            });
        }
        let memory = medium.memory().ok_or(OpenError::OtherForm)?;
        Ok(Contents {
            extent: Extent::Block(size_of_block(memory) as u64),
            reader: Box::new(Block { medium, at: 0 }),
        })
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

#[cfg(test)]
#[path = "drop_target_tests.rs"]
mod tests;
