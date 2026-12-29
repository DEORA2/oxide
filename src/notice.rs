//! The words "… is now full screen" over a page that fills the screen. Windows paints them, not the page, and they
//! take neither the pointer nor the keyboard. Without them a page could pass itself off as the desktop. The words at the
//! pointer while a tab is carried out of its window look the same.

use std::cell::Cell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::app::{after, app};
use crate::util::*;
use crate::window::Window;

const CLASS: PCWSTR = w!("OxideNotice");
const STAYS: i64 = 4500;

pub fn register() {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpszClassName: CLASS, lpfnWndProc: Some(paint), hInstance: inst.into(), ..Default::default() };
        RegisterClassW(&class);
    }
}

fn font(dpi: i32) -> HFONT {
    unsafe {
        CreateFontW(-(16 * dpi / 96), 0, 0, 0, 500, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"))
    }
}

extern "system" fn paint(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut p);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let brush = CreateSolidBrush(COLORREF(0x20_1c_1a));
                FillRect(dc, &r, brush);
                let _ = DeleteObject(brush.into());
                let f = font(windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) as i32);
                let old = SelectObject(dc, f.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0xff_ff_ff));
                let mut text = [0u16; 400];
                let n = GetWindowTextW(hwnd, &mut text) as usize;
                DrawTextW(dc, &mut text[..n], &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                SelectObject(dc, old);
                let _ = DeleteObject(f.into());
                let _ = EndPaint(hwnd, &p);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// A window for words, which is not to be seen yet.
fn new_words(owner: HWND, more: WINDOW_EX_STYLE) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let ex = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED | more;
        let hwnd = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 10, 10, Some(owner), None, Some(inst.into()), None).ok()?;
        let v = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const v).cast(), size_of_val(&v) as u32);
        Some(hwnd)
    }
}
fn width(hwnd: HWND, text: &str, dpi: i32) -> i32 {
    unsafe {
        let dc = GetDC(Some(hwnd));
        let f = font(dpi);
        let old = SelectObject(dc, f.into());
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &text.encode_utf16().collect::<Vec<_>>(), &mut size);
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        ReleaseDC(Some(hwnd), dc);
        size.cx
    }
}

pub fn new_label(owner: HWND) -> Option<HWND> {
    let hwnd = new_words(owner, WS_EX_TOPMOST)?;
    let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 235, LWA_ALPHA) };
    Some(hwnd)
}
/// Shows these words beside the pointer, on the screen it is on.
pub fn put_label(hwnd: HWND, text: &str, at: POINT, (work, scale): (RECT, f64)) {
    unsafe {
        let px = |n: f64| (n * scale).round() as i32;
        let mut old = [0u16; 400];
        let n = GetWindowTextW(hwnd, &mut old) as usize;
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let (mut w, h) = (r.right - r.left, px(36.0));
        if String::from_utf16_lossy(&old[..n]) != text || r.bottom - r.top != h {
            let _ = SetWindowTextW(hwnd, &crate::util::h(text));
            w = width(hwnd, text, px(96.0)) + px(32.0);
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
        let x = (at.x + px(14.0)).min(work.right - w).max(work.left);
        let y = if at.y + px(22.0) + h > work.bottom { at.y - px(10.0) - h } else { at.y + px(22.0) };
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
    }
}

/// Tells who fills the screen for as long as that lasts: at first, and whenever the pointer goes to the upper edge.
pub fn full_screen(win: &Rc<Window>, host: &str) {
    // The end of a long host is what counts.
    let n = host.chars().count();
    let who = if n > 60 { format!("\u{2026}{}", host.chars().skip(n - 60).collect::<String>()) } else { host.to_string() };
    let text = format!("{} is now full screen. Press Esc to leave.", if who.is_empty() { "This page" } else { &who });
    let hwnd = unsafe {
        let Some(hwnd) = new_words(win.hwnd, WINDOW_EX_STYLE(0)) else { return };
        let _ = SetWindowTextW(hwnd, &h(&text));
        let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(win.hwnd) as i32;
        let mut r = RECT::default();
        let _ = GetWindowRect(win.hwnd, &mut r);
        let (w, h) = ((width(hwnd, &text, dpi) + 48 * dpi / 96).min(r.right - r.left), 44 * dpi / 96);
        let _ = SetWindowPos(hwnd, None, r.left + (r.right - r.left - w) / 2, r.top + 28 * dpi / 96, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        hwnd
    };
    win.notice.set(hwnd.0 as isize);
    let shown = Rc::new(Cell::new((now_ms() + STAYS, 0u8)));
    let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA) };
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    look_after(win.hwnd.0 as isize, hwnd.0 as isize, shown);
}

fn look_after(owner: isize, me: isize, shown: Rc<Cell<(i64, u8)>>) {
    let hwnd = HWND(me as *mut _);
    let win = app().all_windows().into_iter().find(|w| w.hwnd.0 as isize == owner);
    let Some(win) = win.filter(|w| w.full_by.get() != 0 && w.notice.get() == me) else {
        let _ = unsafe { DestroyWindow(hwnd) }; // gone already if its window is, which does no harm
        return;
    };
    let (mut until, alpha) = shown.get();
    unsafe {
        let (mut p, mut r) = (POINT::default(), RECT::default());
        let _ = GetCursorPos(&mut p);
        let _ = GetWindowRect(win.hwnd, &mut r);
        if p.y <= r.top + 2 && p.y >= r.top && p.x >= r.left && p.x < r.right && GetForegroundWindow() == win.hwnd {
            until = until.max(now_ms() + 2500);
        }
    }
    const FULL: u8 = 235;
    let want = if now_ms() < until { FULL } else { 0 };
    let next = if want > alpha { alpha.saturating_add(40).min(want) } else { alpha.saturating_sub(25).max(want) };
    if next != alpha {
        let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), next, LWA_ALPHA) };
    }
    shown.set((until, next));
    after(if next == want { 150 } else { 16 }, move || look_after(owner, me, shown));
}
