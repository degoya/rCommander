//! The main window's drop target (RC-130-97), in place of winit's: winit's takes files with paths
//! (`CF_HDROP`) and nothing else, and it cannot be wrapped - it is out of reach once registered and
//! its `QueryInterface` aborts. This one takes the same files the same way, and virtual files too
//! ("FileGroupDescriptorW", "FileContents"): out of a ZIP the Explorer shows, a mail's attachments.
//! winit's window procedure revokes whatever target is registered when the window goes.
//!
//! `Drop` only takes a reference and returns, so neither window waits for the bytes: they are read
//! on a thread of their own (`app/drag/receive.rs`) through an agile reference, and a source that
//! knows `IDataObjectAsyncCapability` is told when that starts and ends (`drop_target/source.rs`). A
//! whole mail comes as a compound storage (`drop_target/mail.rs`, RC-130-99). The list, the bytes and
//! the storage are hostile input; `platform/virtual_files.rs`, its `store.rs` and its `mail.rs` check
//! them.

#![allow(
    unsafe_code,
    reason = "a drop target and a data object's formats exist only as COM interfaces and calls on \
              global memory, unsafe fns of the windows crates; every block says why it holds \
              (owner, 2026-12-27: a drop target and these formats; for RC-130-99 also the zone a \
              source states and a mail's storage; nothing more)"
)]

use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use iced::{
    Task,
    futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender},
    window,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINTL, S_OK},
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
                RegisterDragDrop, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
    },
    core::{Ref, Result as ComResult, implement},
};
use windows_sys::Win32::{
    System::{
        DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW},
        Ole::CF_HDROP,
    },
    UI::Shell::DragQueryFileW,
};

use super::context_menu::wide;
use crate::{
    native_window,
    platform::virtual_files::{Dropped, Offered},
};

mod mail;
mod source;

use source::{Handed, Medium, OnClipboard};

/// `CFSTR_FILEDESCRIPTORW`, `CFSTR_FILECONTENTS` and `CFSTR_ZONEIDENTIFIER`.
const LIST: &str = "FileGroupDescriptorW";
const CONTENTS: &str = "FileContents";
const ZONE: &str = "ZoneIdentifier";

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

#[cfg(test)]
#[path = "drop_target_tests.rs"]
mod tests;
