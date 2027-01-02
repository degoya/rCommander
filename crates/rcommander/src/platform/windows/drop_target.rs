//! The main window's drop target (RC-130-97), in place of winit's: winit's takes files with paths
//! (`CF_HDROP`) and nothing else, and it cannot be wrapped - it is out of reach once registered and
//! its `QueryInterface` aborts. This one takes the same files the same way, and virtual files too
//! ("FileGroupDescriptorW", "FileContents"): out of a ZIP the Explorer shows, a mail's attachments.
//! winit's window procedure revokes whatever target is registered when the window goes.
//!
//! Over the window the shell's helper draws the picture of the files at the pointer, and a sign of our
//! own beside it names what letting go does and the folder (RC-130-110, `drop_target/label.rs`). What
//! it says, `app/drag/places.rs` knows.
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
              source states and a mail's storage; owner, 2027-01-01, RC-130-110: the sign at the \
              pointer over the window; nothing more)"
)]

use std::{
    cell::RefCell, ffi::OsString, num::NonZeroIsize, os::windows::ffi::OsStringExt, path::PathBuf,
    ptr, sync::Arc,
};

use iced::{
    Task,
    futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender},
    window,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, POINTL, S_OK},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject,
                TYMED_HGLOBAL,
            },
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, RegisterDragDrop, RevokeDragDrop,
            },
            SystemServices::{MK_SHIFT, MODIFIERKEYS_FLAGS},
        },
        UI::Shell::{CLSID_DragDropHelper, IDropTargetHelper},
    },
    core::{Ref, Result as ComResult, implement},
};
use windows_sys::Win32::{
    Foundation::{POINT as Point, RECT},
    Graphics::Gdi::ScreenToClient,
    System::{
        DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW},
        Ole::CF_HDROP,
    },
    UI::{Shell::DragQueryFileW, WindowsAndMessaging::GetClientRect},
};

use super::context_menu::wide;
use crate::{
    app::drag::places::{self, Sign},
    native_window,
    platform::virtual_files::{Dropped, Offered},
};

mod label;
mod mail;
mod source;

use label::Label;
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
    let handle = native_window::hwnd_of(window)?;
    let hwnd = HWND(native_window::raw_hwnd(handle));
    let (out, drops) = mpsc::unbounded();
    let target: IDropTarget = DropTarget::new(out, Some(handle)).into();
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
    /// The window; none in a test.
    hwnd: Option<NonZeroIsize>,
}

thread_local! {
    /// The drag over the window. OLE calls a drop target on the thread that registered it, the
    /// window's, and there is one drag at a time; COM objects may not lie in the target itself,
    /// which has to be shareable between threads.
    static OVER: RefCell<Over> = RefCell::default();
}

/// The drag over the window.
#[derive(Default)]
struct Over {
    /// The shell's drawer of the files' picture; without it the system shows its plain pointer.
    helper: Option<IDropTargetHelper>,
    /// What it may come to: nothing, a copy, or a copy and a move.
    taken: DROPEFFECT,
    /// Whether it has files with paths; virtual ones are only copied.
    paths: bool,
    /// The sign beside the pointer, from the first place it has words for.
    label: Option<Label>,
}

impl DropTarget {
    fn new(out: UnboundedSender<Dropped>, hwnd: Option<NonZeroIsize>) -> Self {
        Self { out, hwnd }
    }

    fn window(&self) -> Option<HWND> {
        self.hwnd.map(|hwnd| HWND(native_window::raw_hwnd(hwnd)))
    }

    /// The effect for the pointer `at` while `keys` are held, and the sign for it.
    fn aim(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL) -> (DROPEFFECT, Option<Sign>) {
        let (taken, paths) = OVER.with_borrow(|over| (over.taken, over.paths));
        let shown = shown(taken, keys);
        if shown == DROPEFFECT_NONE {
            return (shown, None);
        }
        // The words say what the drop does here (`App::copy_in`), also for a source that allows its
        // pointer no move.
        let moves = paths && keys.0 & MK_SHIFT.0 != 0;
        let sign = self
            .place(at)
            .and_then(|(across, down)| places::places()?.sign(across, down, moves));
        let nothing = sign.as_ref().is_some_and(|sign| !sign.goes);
        (if nothing { DROPEFFECT_NONE } else { shown }, sign)
    }

    /// Puts `sign` beside the pointer `at`, or takes the one there away.
    fn say(&self, sign: Option<&Sign>, at: &POINTL) {
        // No borrow is held over calls that send messages to windows of this thread.
        let label = OVER.with_borrow_mut(|over| over.label.take());
        let label = match (sign, self.window()) {
            (Some(sign), Some(over)) => label.or_else(Label::new).map(|mut label| {
                let at = Point { x: at.x, y: at.y };
                label.show(&sign.text, &sign.look, at, over.0);
                label
            }),
            _ => label.map(|mut label| {
                label.hide();
                label
            }),
        };
        OVER.with_borrow_mut(|over| over.label = label);
    }

    /// How far across and down the window the screen's point `at` lies, 0 to 1.
    fn place(&self, at: &POINTL) -> Option<(f32, f32)> {
        let hwnd = self.window()?.0;
        let mut point = Point { x: at.x, y: at.y };
        let mut client = RECT::default();
        // SAFETY: the live window this target is registered on; `point` and `client` are ours.
        let read = unsafe {
            ScreenToClient(hwnd, &raw mut point) != 0 && GetClientRect(hwnd, &raw mut client) != 0
        };
        let (width, height) = (client.right as f32, client.bottom as f32);
        (read && width > 0.0 && height > 0.0)
            .then(|| (point.x as f32 / width, point.y as f32 / height))
    }
}

/// The shell's drawer of the files' picture, for the drag under way.
fn drawer() -> Option<IDropTargetHelper> {
    OVER.with_borrow(|over| over.helper.clone())
}

/// The drag is over or has left, and the sign goes. The drawer, to be told too.
fn leave() -> Option<IDropTargetHelper> {
    OVER.take().helper
}

#[allow(
    non_snake_case,
    reason = "the methods have the names of the COM interface"
)]
impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ComResult<()> {
        let allowed = get(effect);
        let data = data.ok().ok();
        // Files with paths are always taken, as winit does; virtual ones only as a copy.
        let paths = data.is_some_and(|data| files(data).is_some());
        let taken = data.map_or(DROPEFFECT_NONE, |data| {
            if paths {
                DROPEFFECT(DROPEFFECT_COPY.0 | (allowed.0 & DROPEFFECT_MOVE.0))
            } else if allowed.0 & DROPEFFECT_COPY.0 != 0 && has_list(data) {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            }
        });
        let window = self.window();
        let helper = window.and_then(|_| {
            // SAFETY: no outer object; on the window's thread, where winit started OLE.
            unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok()
        });
        OVER.set(Over {
            helper: helper.clone(),
            taken,
            paths,
            label: None,
        });
        let (shown, sign) = self.aim(keys, at);
        set(effect, shown);
        if let (Some(helper), Some(hwnd), Some(data)) = (helper, window, data) {
            let at = point(at);
            // SAFETY: the live window, the drag's live data object and a point of ours.
            let _ = unsafe { helper.DragEnter(hwnd, data, &raw const at, shown) };
        }
        self.say(sign.as_ref(), at);
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ComResult<()> {
        let (shown, sign) = self.aim(keys, at);
        set(effect, shown);
        if let Some(helper) = drawer() {
            let at = point(at);
            // SAFETY: a point of ours, read for the call.
            let _ = unsafe { helper.DragOver(&raw const at, shown) };
        }
        self.say(sign.as_ref(), at);
        Ok(())
    }

    fn DragLeave(&self) -> ComResult<()> {
        if let Some(helper) = leave() {
            // SAFETY: no pointers; ends the drag `DragEnter` began.
            let _ = unsafe { helper.DragLeave() };
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ComResult<()> {
        let (shown, _) = self.aim(keys, at);
        let helper = leave();
        let data = data.ok()?;
        let at = point(at);
        if let Some(helper) = helper {
            // SAFETY: the drag's live data object and a point of ours; takes the picture away.
            let _ = unsafe { helper.Drop(data, &raw const at, shown) };
        }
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

fn point(at: &POINTL) -> POINT {
    POINT { x: at.x, y: at.y }
}

/// What the pointer shows for a drag that may come to `taken` while `keys` are held: with Shift a
/// move, where there may be one, else a copy (RC-130-110). Only what it shows: the drop itself never
/// answers a move, or the source would delete the files the operations queue has yet to move.
fn shown(taken: DROPEFFECT, keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
    if keys.0 & MK_SHIFT.0 != 0 && taken.0 & DROPEFFECT_MOVE.0 != 0 {
        DROPEFFECT_MOVE
    } else {
        DROPEFFECT(taken.0 & DROPEFFECT_COPY.0)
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
