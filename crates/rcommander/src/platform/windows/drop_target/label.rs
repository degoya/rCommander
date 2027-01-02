//! The sign beside the pointer while the system drags files over the main window (RC-130-110): a
//! small window of its own that says what letting go does and where to. The window below stands still
//! during a drag of its own entries, and the system's sign stayed without words on a real Windows
//! (owner, 2027-01-01), so neither can say it.
//!
//! The picture is drawn here and handed over whole (`UpdateLayeredWindow`): it needs no message loop
//! and no window procedure of ours. Pointer and clicks go through it, and it never takes the focus.

use std::ptr::{null, null_mut};

use iced::Color;
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
    Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, CreateFontIndirectW, CreateSolidBrush,
        DRAW_TEXT_FORMAT, DT_CALCRECT, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
        DeleteDC, DeleteObject, DrawTextW, FillRect, GetDC, GetMonitorInfoW, HDC,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, SelectObject,
        SetBkMode, SetTextColor, TRANSPARENT,
    },
    UI::{
        HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi},
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SW_HIDE,
            SW_SHOWNOACTIVATE, ShowWindow, ULW_OPAQUE, UpdateLayeredWindow, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};
use windows_sys::w;

use crate::{app::drag::places::Look, platform::windows::context_menu::wide};

/// From the pointer to the sign, in pixels at 96 dpi: clear of the pointer and of the small picture
/// the system draws beside it.
const ACROSS: i32 = 16;
const DOWN: i32 = 44;
/// The room around the text.
const PAD: (i32, i32) = (9, 5);
const LINE: DRAW_TEXT_FORMAT = DT_SINGLELINE | DT_NOPREFIX;

/// The sign's window; it goes with its holder, on the thread that made it.
pub(super) struct Label {
    window: HWND,
    shown: bool,
}

impl Label {
    pub(super) fn new() -> Option<Self> {
        let style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: a class of the system, constant texts that end in NUL, no parent, no menu and no
        // data; the window belongs to this thread and to the value returned.
        let window = unsafe {
            CreateWindowExW(
                style,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        (!window.is_null()).then_some(Self {
            window,
            shown: false,
        })
    }

    /// Shows `text` beside the pointer `at`, in the size of the window `over`.
    pub(super) fn show(&mut self, text: &str, look: &Look, at: POINT, over: HWND) {
        // SAFETY: no pointers; 0 for a window that is gone.
        let dpi = match unsafe { GetDpiForWindow(over) } {
            0 => 96,
            dpi => dpi,
        };
        if !paint(self.window, text, look, at, dpi) {
            self.hide();
        } else if !self.shown {
            self.shown = true;
            // SAFETY: our live window; shown without the focus.
            unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
        }
    }

    pub(super) fn hide(&mut self) {
        if std::mem::take(&mut self.shown) {
            // SAFETY: our live window.
            unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }

    #[cfg(test)]
    pub(super) fn window(&self) -> HWND {
        self.window
    }
}

impl Drop for Label {
    fn drop(&mut self) {
        // SAFETY: our window, destroyed once, on the thread that made it: the holder lies in that
        // thread's own storage.
        unsafe { DestroyWindow(self.window) };
    }
}

/// Draws the sign and puts it beside `at`; whether the system took it.
fn paint(window: HWND, text: &str, look: &Look, at: POINT, dpi: u32) -> bool {
    let scaled = |length: i32| length * dpi.cast_signed() / 96;
    let work = work_area(at);
    let mut text = wide(text);
    // SAFETY: each object is made, used and freed here, in this order: the bitmap and the font leave
    // the context before they are deleted, the context and the screen's go last. A null one (GDI out
    // of handles) is refused by the calls that take it. `text` ends in NUL, and every rectangle, point
    // and size is ours and outlives its call.
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let font = message_font(dpi);
        let old_font = SelectObject(dc, font);
        let mut line = RECT::default();
        DrawTextW(dc, text.as_mut_ptr(), -1, &raw mut line, LINE | DT_CALCRECT);
        let (pad_x, pad_y) = (scaled(PAD.0), scaled(PAD.1));
        let widest = (work.right - work.left).max(1);
        let size = SIZE {
            cx: (line.right + 2 * pad_x).min(widest),
            cy: line.bottom + 2 * pad_y,
        };
        let bitmap = CreateCompatibleBitmap(screen, size.cx, size.cy);
        let old_bitmap = SelectObject(dc, bitmap);
        let edge = scaled(1).max(1);
        fill(dc, inset(size, 0, 0), look.edge);
        fill(dc, inset(size, edge, edge), look.back);
        SetBkMode(dc, TRANSPARENT.cast_signed());
        SetTextColor(dc, rgb(look.text));
        let mut inner = inset(size, pad_x, pad_y);
        DrawTextW(
            dc,
            text.as_mut_ptr(),
            -1,
            &raw mut inner,
            LINE | DT_VCENTER | DT_END_ELLIPSIS,
        );
        let to = beside(at, size, (scaled(ACROSS), scaled(DOWN)), work);
        let from = POINT::default();
        let taken = UpdateLayeredWindow(
            window,
            null_mut(),
            &raw const to,
            &raw const size,
            dc,
            &raw const from,
            0,
            null(),
            ULW_OPAQUE,
        );
        SelectObject(dc, old_bitmap);
        SelectObject(dc, old_font);
        DeleteObject(bitmap);
        DeleteObject(font);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        taken != 0
    }
}

/// The font the system writes its messages in, for `dpi`; null for the context's own.
fn message_font(dpi: u32) -> *mut std::ffi::c_void {
    let bytes = size_of::<NONCLIENTMETRICSW>() as u32;
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: bytes,
        ..NONCLIENTMETRICSW::default()
    };
    let to = (&raw mut metrics).cast();
    // SAFETY: `metrics` is a block of the size it states, written during the call.
    let read = unsafe { SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, bytes, to, 0, dpi) };
    if read == 0 {
        return null_mut();
    }
    // SAFETY: the system's own description of a font; the handle is the caller's.
    unsafe { CreateFontIndirectW(&raw const metrics.lfMessageFont) }
}

fn fill(dc: HDC, area: RECT, color: Color) {
    // SAFETY: a context of the caller; the brush is made and deleted here, the area read for the call.
    unsafe {
        let brush = CreateSolidBrush(rgb(color));
        FillRect(dc, &raw const area, brush);
        DeleteObject(brush);
    }
}

/// The screen's area beside the taskbar, where `at` lies.
fn work_area(at: POINT) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    // SAFETY: a point by value; `info` states its size and is written during the call.
    unsafe {
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &raw mut info);
    }
    info.rcWork
}

fn inset(size: SIZE, across: i32, down: i32) -> RECT {
    RECT {
        left: across,
        top: down,
        right: size.cx - across,
        bottom: size.cy - down,
    }
}

/// The corner of a sign of `size` for the pointer `at`: `off` to its right and below; at the edges of
/// `work` on the other side, and never outside.
fn beside(at: POINT, size: SIZE, off: (i32, i32), work: RECT) -> POINT {
    let along = |at: i32, size: i32, off: i32, start: i32, end: i32| {
        let after = at + off;
        let place = if after + size <= end {
            after
        } else {
            at - off - size
        };
        place.min(end - size).max(start)
    };
    POINT {
        x: along(at.x, size.cx, off.0, work.left, work.right),
        y: along(at.y, size.cy, off.1, work.top, work.bottom),
    }
}

/// `color` as GDI takes it: blue, green, red from the top.
fn rgb(color: Color) -> COLORREF {
    let [red, green, blue, _] = color.into_rgba8();
    u32::from_le_bytes([red, green, blue, 0])
}

#[cfg(test)]
#[path = "label_tests.rs"]
mod tests;
