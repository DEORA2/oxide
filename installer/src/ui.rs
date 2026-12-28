//! The window. Texts, buttons and the tick box are Windows' own controls, only painted differently, so the keyboard
//! and screen readers work as everywhere else.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;
use std::result::Result::Ok;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

use crate::engine;
use crate::work::{self, Fault, Places, VERSION};

const LOGO: &[u8] = include_bytes!("../../assets/oxide-256.png");
const WIDE: i32 = 480;
const HIGH: i32 = 440;
/// From the worker: how far it is, in thousandths, that Oxide is there and the engine is next, and that it is done.
const PROGRESS: u32 = WM_APP;
const DONE: u32 = WM_APP + 1;
const ENGINE: u32 = WM_APP + 2;
/// Moves the bar that cannot say how far it is.
const TICKING: usize = 1;

// The controls.
const TITLE: i32 = 10;
const TEXT: i32 = 11;
const TICK: i32 = 12;
const GO: i32 = IDOK.0;
const NO: i32 = IDCANCEL.0;
const NOTE: i32 = 13;
const LINK: i32 = 14;

struct Colors {
    back: u32,
    text: u32,
    quiet: u32,
    line: u32,
    accent: u32,
    on_accent: u32,
}
const DARK: Colors = Colors { back: 0x1f2126, text: 0xf2f3f5, quiet: 0xa9aeb7, line: 0x3a3e46, accent: 0xff7d42, on_accent: 0x1d0f06 };
const LIGHT: Colors = Colors { back: 0xf7f8fa, text: 0x1b1d22, quiet: 0x5a606a, line: 0xd3d7dd, accent: 0xbf430d, on_accent: 0xffffff };

#[derive(Clone, Copy, PartialEq)]
enum Page {
    /// Before anything is done.
    Ask,
    Busy,
    /// Oxide is there. Microsoft's installer works, and does not say how far it is.
    Engine,
    Installed,
    /// Installed, but Microsoft's engine is missing.
    NoEngine,
    Removed,
    Failed,
}

struct Ui {
    places: Places,
    removes: bool,
    page: Cell<Page>,
    part: Cell<f32>,
    dpi: Cell<i32>,
    colors: Colors,
    brush: HBRUSH,
    fonts: RefCell<[HFONT; 3]>,
    logo: Cell<*mut GpImage>,
    /// Where Microsoft's engine comes from, and since when it is being fetched.
    engine: String,
    since: Cell<std::time::Instant>,
    /// The word about the shortcuts, while the engine is still missing.
    said: RefCell<Option<String>>,
    /// What the worker hands back.
    answer: std::sync::Arc<std::sync::Mutex<Option<std::result::Result<Done, Fault>>>>,
}
#[derive(Default)]
struct Done {
    /// What is worth a word although it worked.
    said: Option<String>,
    /// Why there is no engine.
    lacks: Option<String>,
}

thread_local!(static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) });

fn colour(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16)
}

pub fn show(places: Places, package: Option<impl Sized>, engine: String) -> Result<()> {
    unsafe {
        let mut light = 1u32;
        let mut n = 4u32;
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut light).cast()), Some(&mut n));
        let colors = if light == 0 { DARK } else { LIGHT };
        let mut token = 0usize;
        GdiplusStartup(&mut token, &GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() }, std::ptr::null_mut());
        let mut logo = std::ptr::null_mut();
        GdipLoadImageFromStream(SHCreateMemStream(Some(LOGO)).as_ref(), &mut logo);

        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let brush = CreateSolidBrush(colour(colors.back));
        let class = WNDCLASSW {
            lpszClassName: w!("OxideSetup"),
            lpfnWndProc: Some(proc),
            hInstance: inst,
            hIcon: LoadIconW(Some(inst), PCWSTR(1 as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let ui = Rc::new(Ui {
            places,
            removes: package.is_none(),
            page: Cell::new(Page::Ask),
            part: Cell::new(0.0),
            dpi: Cell::new(96),
            colors,
            brush,
            fonts: RefCell::default(),
            logo: Cell::new(logo),
            engine,
            since: Cell::new(std::time::Instant::now()),
            said: RefCell::default(),
            answer: Default::default(),
        });
        UI.set(Some(ui.clone()));
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let name = if ui.removes { w!("Remove Oxide") } else { w!("Oxide Setup") };
        let win = CreateWindowExW(WS_EX_CONTROLPARENT, w!("OxideSetup"), name, style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, Some(inst), None)?;
        for (attribute, value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(light == 0)), (DWMWA_CAPTION_COLOR, colour(ui.colors.back).0)] {
            let _ = DwmSetWindowAttribute(win, attribute, (&raw const value).cast(), 4);
        }
        // The keyboard goes through them in this order.
        for (id, class, how) in [(TITLE, w!("STATIC"), 1), (TEXT, w!("STATIC"), 1), (TICK, w!("BUTTON"), BS_AUTOCHECKBOX), (GO, w!("BUTTON"), BS_DEFPUSHBUTTON), (NO, w!("BUTTON"), BS_PUSHBUTTON), (LINK, w!("BUTTON"), BS_PUSHBUTTON), (NOTE, w!("STATIC"), 1)] {
            let tab = if id == TITLE || id == TEXT || id == NOTE { WINDOW_STYLE(0x80) } else { WS_TABSTOP }; // 0x80: no "&" keys in texts
            CreateWindowExW(WINDOW_EX_STYLE(0), class, w!(""), WS_CHILD | tab | WINDOW_STYLE(how as u32), 0, 0, 0, 0, Some(win), Some(HMENU(id as _)), Some(inst), None)?;
        }
        let tick = if ui.removes { false } else { ui.places.installed().is_none() || ui.places.on_desktop() };
        SendMessageW(item(win, TICK), BM_SETCHECK, Some(WPARAM(usize::from(tick))), None);

        ui.dpi.set(GetDpiForWindow(win) as i32);
        ui.fit(win, true);
        ui.turn(win, Page::Ask);
        let _ = ShowWindow(win, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(win);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if !IsDialogMessageW(win, &m).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        Ok(())
    }
}

fn item(win: HWND, id: i32) -> HWND {
    unsafe { GetDlgItem(Some(win), id).unwrap_or_default() }
}
fn set(win: HWND, id: i32, text: &str) {
    unsafe {
        let _ = SetWindowTextW(item(win, id), &HSTRING::from(text));
        let _ = ShowWindow(item(win, id), if text.is_empty() { SW_HIDE } else { SW_SHOW });
    }
}

impl Ui {
    fn px(&self, dip: i32) -> i32 {
        (dip * self.dpi.get() + 48) / 96
    }

    /// Sizes the window and its fonts for the screen it is on.
    fn fit(&self, win: HWND, middle: bool) {
        unsafe {
            let made = [(27, 600, "Segoe UI Variable Display"), (15, 400, "Segoe UI Variable Text"), (13, 400, "Segoe UI Variable Text")].map(|(size, weight, name)| self.font(size, weight, name));
            for f in self.fonts.replace(made) {
                let _ = DeleteObject(f.into());
            }
            for (id, f) in [(TITLE, made[0]), (TEXT, made[1]), (TICK, made[1]), (GO, made[1]), (NO, made[1]), (LINK, made[1]), (NOTE, made[2])] {
                SendMessageW(item(win, id), WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
            }
            if middle {
                let mut r = RECT { left: 0, top: 0, right: self.px(WIDE), bottom: self.px(HIGH) };
                let _ = AdjustWindowRectExForDpi(&mut r, WINDOW_STYLE(GetWindowLongW(win, GWL_STYLE) as u32), false, WS_EX_CONTROLPARENT, self.dpi.get() as u32);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromWindow(win, MONITOR_DEFAULTTONEAREST), &mut m);
                let a = m.rcWork;
                let _ = SetWindowPos(win, None, (a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }
    /// Windows 10 does not have the newer cut of its own typeface.
    fn font(&self, size: i32, weight: i32, name: &str) -> HFONT {
        let make = |name: &str| unsafe { CreateFontW(-self.px(size), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(name)) };
        let f = make(name);
        unsafe {
            let dc = GetDC(None);
            let old = SelectObject(dc, f.into());
            let mut got = [0u16; 64];
            let n = GetTextFaceW(dc, Some(&mut got)) as usize;
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            if String::from_utf16_lossy(&got[..n.saturating_sub(1)]).starts_with(name) {
                return f;
            }
            let _ = DeleteObject(f.into());
        }
        make("Segoe UI")
    }

    fn turn(&self, win: HWND, page: Page) {
        self.page.set(page);
        unsafe {
            if page == Page::Engine {
                self.since.set(std::time::Instant::now());
                SetTimer(Some(win), TICKING, 30, None);
            } else {
                let _ = KillTimer(Some(win), TICKING);
            }
        }
        let was = self.places.installed();
        let [title, text, tick, go, no, note] = match (page, self.removes) {
            (Page::Ask, false) => {
                let (title, text, go) = match &was {
                    None => ("Oxide".into(), "A browser with ad blocking, Chrome extensions\nand 4K video built in.".into(), "Install"),
                    Some(v) if work::newer(VERSION, v) => ("Update Oxide".into(), format!("Version {v} is installed. This is {VERSION}.\nYour tabs, bookmarks and settings stay."), "Update"),
                    Some(v) if v == VERSION => (format!("Oxide {v} is installed"), "Install it again if something is wrong with it.\nYour tabs, bookmarks and settings stay.".into(), "Install again"),
                    Some(v) => ("You have a newer Oxide".into(), format!("Version {v} is installed. This is only {VERSION}."), "Install the older one"),
                };
                [title, text, "Shortcut on the desktop".into(), go.into(), String::new(), if engine::there() { "For your Windows account only. No administrator is needed.\nRemove it any time in Windows Settings, under Apps." } else { "This PC also needs WebView2, Microsoft's free engine that draws\nthe pages. Setup gets it from Microsoft, over the internet." }.into()]
            }
            (Page::Ask, true) => ["Remove Oxide?".into(), "Your bookmarks, history, passwords and settings stay\nin case you come back, unless you tick the box.".into(), "Delete those as well".into(), "Remove".into(), "Keep it".into(), String::new()],
            (Page::Busy, false) => ["Installing…".into(), String::new(), String::new(), String::new(), String::new(), String::new()],
            (Page::Busy, true) => ["Removing…".into(), String::new(), String::new(), String::new(), String::new(), String::new()],
            (Page::Engine, _) => ["Getting Microsoft's engine…".into(), "Oxide is installed. Now WebView2 comes from Microsoft, the free engine that draws the pages. This can take a few minutes.".into(), String::new(), String::new(), String::new(), String::new()],
            (Page::Installed, _) => ["Oxide is ready".into(), "You find it in the Start menu.".into(), String::new(), "Open Oxide".into(), "Close".into(), "To use it for all links, open Oxide's Settings and choose\n“Make default”.".into()],
            (Page::NoEngine, _) => ["One thing is missing".into(), "Oxide is installed, but needs WebView2, Microsoft's free engine.".into(), String::new(), "Try again".into(), "Close".into(), String::new()],
            (Page::Removed, _) => ["Oxide is removed".into(), String::new(), String::new(), "Close".into(), String::new(), String::new()],
            (Page::Failed, _) => return,
        };
        self.texts(win, [&title, &text, &tick, &go, &no, &note]);
    }
    fn failed(&self, win: HWND, title: &str, text: &str) {
        self.page.set(Page::Failed);
        self.texts(win, [title, text, "", "Try again", "Close", ""]);
    }
    fn texts(&self, win: HWND, all: [&str; 6]) {
        for (id, text) in [TITLE, TEXT, TICK, GO, NO, NOTE].into_iter().zip(all) {
            set(win, id, text);
        }
        set(win, LINK, if self.page.get() == Page::NoEngine { "Get it by hand from Microsoft" } else { "" });
        self.arrange(win);
        unsafe {
            let _ = SetFocus(Some(item(win, GO)));
            let _ = InvalidateRect(Some(win), None, true);
        }
    }

    fn arrange(&self, win: HWND) {
        let px = |n| self.px(n);
        let shown = |id| unsafe { GetWindowLongW(item(win, id), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
        let put = |id, x, y, w, h| unsafe {
            let _ = SetWindowPos(item(win, id), None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        };
        let wide = px(WIDE);
        put(TITLE, px(20), px(176), wide - px(40), px(40));
        put(TEXT, px(36), px(220), wide - px(72), px(if shown(TICK) { 44 } else { 88 }));
        // The tick box is as wide as its words, so that it stands in the middle like the rest.
        let w = (self.width(win, TICK) + px(30)).min(wide - px(40));
        put(TICK, (wide - w) / 2, px(274), w, px(28));
        let size = |id| if shown(id) { (self.width(win, id) + px(48)).max(px(if id == GO { 168 } else { 108 })) } else { 0 };
        let (go, no) = (size(GO), size(NO));
        let gap = if no > 0 { px(10) } else { 0 };
        let x = (wide - go - gap - no) / 2;
        put(GO, x, px(318), go, px(42));
        put(NO, x + go + gap, px(318), no, px(42));
        let link = size(LINK);
        put(LINK, (wide - link) / 2, px(372), link, px(38));
        put(NOTE, px(20), px(380), wide - px(40), px(44));
    }
    fn width(&self, win: HWND, id: i32) -> i32 {
        unsafe {
            let mut text = [0u16; 200];
            let n = GetWindowTextW(item(win, id), &mut text) as usize;
            let dc = GetDC(None);
            let old = SelectObject(dc, self.fonts.borrow()[1].into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &text[..n], &mut size);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            size.cx
        }
    }

    /// Does the work: all of it, or only what was missing after the last time.
    fn start(&self, win: HWND) {
        let ticked = unsafe { SendMessageW(item(win, TICK), BM_GETCHECK, None, None).0 == 1 };
        let only_engine = self.page.get() == Page::NoEngine;
        let said = self.said.take();
        self.part.set(0.0);
        self.turn(win, if only_engine { Page::Engine } else { Page::Busy });
        let (answer, places, engine, to, removes) = (self.answer.clone(), self.places.clone(), self.engine.clone(), win.0 as isize, self.removes);
        std::thread::spawn(move || {
            let post = move |m, n: usize| unsafe {
                let _ = PostMessageW(Some(HWND(to as _)), m, WPARAM(n), LPARAM(0));
            };
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            let r = if removes {
                work::remove(&places, ticked)
            } else if only_engine {
                Ok(said)
            } else {
                match work::package() {
                    Some(p) => work::install(&places, p, ticked, |n| post(PROGRESS, (n * 1000.0) as usize)),
                    None => Err(Fault::Other("This setup file is not there any more. Get it once more.".into())),
                }
            };
            let r = r.map(|said| {
                let wanted = !removes && !engine::there();
                if wanted {
                    post(ENGINE, 0);
                }
                Done { said, lacks: wanted.then(|| engine::get(&engine).err()).flatten() }
            });
            *answer.lock().unwrap() = Some(r);
            post(DONE, 0);
        });
    }
    fn done(&self, win: HWND) {
        let Some(r) = self.answer.lock().unwrap().take() else { return };
        match r {
            Ok(Done { lacks: Some(why), said }) => {
                self.said.replace(said);
                self.turn(win, Page::NoEngine);
                set(win, TEXT, &format!("Oxide is installed, but needs WebView2, Microsoft's free engine. {why}"));
                self.arrange(win);
            }
            Ok(Done { said, .. }) if !self.removes => {
                self.turn(win, Page::Installed);
                if let Some(t) = said {
                    set(win, TEXT, &t);
                    self.arrange(win);
                }
            }
            Ok(Done { said: None, .. }) => self.turn(win, Page::Removed),
            Ok(Done { said: Some(left), .. }) => {
                self.turn(win, Page::Removed);
                set(win, TEXT, &format!("These could not be deleted, because something still uses them:\n{left}"));
                self.arrange(win);
            }
            Err(Fault::Open) => self.failed(win, "Oxide is open", "Close all its windows, then try again.\nYour tabs come back when it starts."),
            Err(Fault::Other(e)) => self.failed(win, "That did not work", &e),
        }
    }

    fn press(&self, win: HWND, id: i32) {
        let close = || unsafe {
            let _ = DestroyWindow(win);
        };
        match (id, self.page.get()) {
            (_, Page::Busy | Page::Engine) => {}
            (GO, Page::Ask | Page::Failed | Page::NoEngine) => self.start(win),
            (GO, Page::Installed) => {
                work::open(&self.places.exe().display().to_string());
                close();
            }
            (LINK, Page::NoEngine) => work::open(engine::BY_HAND),
            (GO, Page::Removed) | (NO, _) => close(),
            _ => {}
        }
    }

    // ---- painting

    fn paint(&self, win: HWND) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(win, &mut r);
            // Painted out of sight first, so that nothing flickers.
            let mem = CreateCompatibleDC(Some(dc));
            let map = CreateCompatibleBitmap(dc, r.right, r.bottom);
            let old = SelectObject(mem, map.into());
            FillRect(mem, &r, self.brush);
            let g = Pen::on(mem);
            let size = self.px(120);
            GdipSetInterpolationMode(g.0, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(g.0, PixelOffsetModeHalf);
            GdipDrawImageRectI(g.0, self.logo.get(), (r.right - size) / 2, self.px(38), size, size);
            if self.page.get() == Page::Busy && !self.removes {
                let bar = self.bar(r.right);
                g.round(&bar, self.px(3), self.colors.line);
                let done = RECT { right: bar.left + ((bar.right - bar.left) as f32 * self.part.get()) as i32, ..bar };
                if done.right - done.left > self.px(6) {
                    g.round(&done, self.px(3), self.colors.accent);
                }
            }
            if self.page.get() == Page::Engine && moves() {
                let (bar, wide) = (self.bar(r.right), self.px(280) as f32);
                g.round(&bar, self.px(3), self.colors.line);
                // A piece of a third runs through, again and again.
                let at = (self.since.get().elapsed().as_millis() % 1600) as f32 / 1600.0 * wide * 4.0 / 3.0 - wide / 3.0;
                let part = RECT { left: bar.left + at.max(0.0) as i32, right: bar.left + (at + wide / 3.0).min(wide) as i32, ..bar };
                if part.right - part.left > self.px(6) {
                    g.round(&part, self.px(3), self.colors.accent);
                }
            }
            drop(g);
            let _ = BitBlt(dc, 0, 0, r.right, r.bottom, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(map.into());
            let _ = DeleteDC(mem);
            let _ = EndPaint(win, &ps);
        }
    }
    fn bar(&self, wide: i32) -> RECT {
        let w = self.px(280);
        let top = if self.page.get() == Page::Engine { 326 } else { 236 }; // there, below the text
        RECT { left: (wide - w) / 2, top: self.px(top), right: (wide + w) / 2, bottom: self.px(top + 6) }
    }

    fn button(&self, d: &NMCUSTOMDRAW) {
        unsafe {
            let (id, r, c) = (d.hdr.idFrom as i32, d.rc, &self.colors);
            let state = |s: NMCUSTOMDRAW_DRAW_STATE_FLAGS| d.uItemState.0 & s.0 != 0;
            FillRect(d.hdc, &r, self.brush);
            let mut words = [0u16; 200];
            let n = GetWindowTextW(d.hdr.hwndFrom, &mut words) as usize;
            let g = Pen::on(d.hdc);
            let keyboard = state(CDIS_FOCUS) && SendMessageW(d.hdr.hwndFrom, WM_QUERYUISTATE, None, None).0 as u32 & UISF_HIDEFOCUS == 0;
            let ink;
            let mut at = r;
            if id == TICK {
                let s = self.px(18);
                let b = RECT { left: r.left + self.px(3), top: (r.bottom - s) / 2, right: r.left + self.px(3) + s, bottom: (r.bottom + s) / 2 };
                let on = SendMessageW(d.hdr.hwndFrom, BM_GETCHECK, None, None).0 == 1;
                g.round(&b, self.px(4), if on { c.accent } else if state(CDIS_HOT) { c.text } else { c.quiet });
                if on {
                    g.tick(&b, c.on_accent, self.px(20) as f32 / 10.0);
                } else {
                    let i = self.px(3).max(3) / 2;
                    g.round(&RECT { left: b.left + i, top: b.top + i, right: b.right - i, bottom: b.bottom - i }, self.px(3), c.back);
                }
                at.left = b.right + self.px(8);
                ink = c.text;
            } else if id == LINK {
                ink = if state(CDIS_HOT) { c.text } else { c.accent };
            } else {
                let main = id == GO;
                let base = if main { c.accent } else { c.line };
                let fill = if state(CDIS_SELECTED) { mix(base, c.back, 22) } else if state(CDIS_HOT) { mix(base, c.text, 12) } else { base };
                g.round(&r, self.px(8), fill);
                ink = if main { c.on_accent } else { c.text };
            }
            if keyboard {
                let i = self.px(3);
                let f = if id == TICK { r } else { RECT { left: r.left + i, top: r.top + i, right: r.right - i, bottom: r.bottom - i } };
                g.frame(&f, self.px(6), if id == GO { c.on_accent } else { c.text }, self.px(15) as f32 / 10.0);
            }
            drop(g);
            SetBkMode(d.hdc, TRANSPARENT);
            SetTextColor(d.hdc, colour(ink));
            let old = SelectObject(d.hdc, self.fonts.borrow()[1].into());
            let how = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | if id == TICK { DT_LEFT } else { DT_CENTER };
            DrawTextW(d.hdc, &mut words[..n], &mut at, how);
            SelectObject(d.hdc, old);
        }
    }
}

/// Whether Windows shows animations. Some people turn them off.
fn moves() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    on.as_bool()
}

fn mix(a: u32, b: u32, percent: u32) -> u32 {
    [16, 8, 0].iter().map(|s| ((a >> s & 0xff) * (100 - percent) + (b >> s & 0xff) * percent) / 100 << s).sum()
}

/// Smooth shapes on a drawing surface.
struct Pen(*mut GpGraphics);
impl Pen {
    fn on(dc: HDC) -> Self {
        let mut g = std::ptr::null_mut();
        unsafe {
            GdipCreateFromHDC(dc, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        }
        Self(g)
    }
    fn shape(r: &RECT, radius: i32, inset: f32) -> *mut GpPath {
        let mut p = std::ptr::null_mut();
        let (x, y, w, h) = (r.left as f32 + inset, r.top as f32 + inset, (r.right - r.left) as f32 - 2.0 * inset, (r.bottom - r.top) as f32 - 2.0 * inset);
        let d = (radius as f32 * 2.0).min(w).min(h);
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut p);
            GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(p);
        }
        p
    }
    fn round(&self, r: &RECT, radius: i32, rgb: u32) {
        unsafe {
            let (p, mut b) = (Self::shape(r, radius, 0.0), std::ptr::null_mut());
            GdipSetPixelOffsetMode(self.0, PixelOffsetModeHalf);
            GdipCreateSolidFill(0xff00_0000 | rgb, &mut b);
            GdipFillPath(self.0, b.cast(), p);
            GdipDeleteBrush(b.cast());
            GdipDeletePath(p);
        }
    }
    fn frame(&self, r: &RECT, radius: i32, rgb: u32, width: f32) {
        unsafe {
            let (p, mut b) = (Self::shape(r, radius, width / 2.0), std::ptr::null_mut());
            GdipCreatePen1(0xff00_0000 | rgb, width, UnitPixel, &mut b);
            GdipDrawPath(self.0, b, p);
            GdipDeletePen(b);
            GdipDeletePath(p);
        }
    }
    fn tick(&self, r: &RECT, rgb: u32, width: f32) {
        let at = |x: f32, y: f32| (r.left as f32 + (r.right - r.left) as f32 * x, r.top as f32 + (r.bottom - r.top) as f32 * y);
        let [a, b, c] = [at(0.25, 0.52), at(0.43, 0.70), at(0.76, 0.32)];
        unsafe {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(0xff00_0000 | rgb, width, UnitPixel, &mut pen);
            GdipDrawLine(self.0, pen, a.0, a.1, b.0, b.1);
            GdipDrawLine(self.0, pen, b.0, b.1, c.0, c.1);
            GdipDeletePen(pen);
        }
    }
}
impl Drop for Pen {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

extern "system" fn proc(win: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let usual = || unsafe { DefWindowProcW(win, m, wp, lp) };
    let Some(ui) = UI.with_borrow(|u| u.clone()) else { return usual() };
    unsafe {
        match m {
            WM_PAINT => ui.paint(win),
            WM_ERASEBKGND => return LRESULT(1),
            WM_CTLCOLORSTATIC => {
                let (dc, id) = (HDC(wp.0 as _), GetDlgCtrlID(HWND(lp.0 as _)));
                SetTextColor(dc, colour(if id == TITLE { ui.colors.text } else { ui.colors.quiet }));
                SetBkColor(dc, colour(ui.colors.back));
                return LRESULT(ui.brush.0 as isize);
            }
            WM_NOTIFY => {
                let d = &*(lp.0 as *const NMCUSTOMDRAW);
                if d.hdr.code == NM_CUSTOMDRAW {
                    if d.dwDrawStage == CDDS_PREPAINT {
                        ui.button(d);
                    }
                    return LRESULT(CDRF_SKIPDEFAULT as isize * isize::from(d.dwDrawStage == CDDS_PREPAINT));
                }
            }
            WM_COMMAND if wp.0 >> 16 == 0 => ui.press(win, (wp.0 & 0xffff) as i32),
            WM_DPICHANGED => {
                ui.dpi.set((wp.0 & 0xffff) as i32);
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(win, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                ui.fit(win, false);
                ui.arrange(win);
                let _ = InvalidateRect(Some(win), None, true);
            }
            ENGINE => ui.turn(win, Page::Engine),
            PROGRESS | WM_TIMER => {
                if m == PROGRESS {
                    ui.part.set(wp.0 as f32 / 1000.0);
                }
                let mut r = RECT::default();
                let _ = GetClientRect(win, &mut r);
                let _ = InvalidateRect(Some(win), Some(&ui.bar(r.right)), false);
            }
            DONE if !IsWindowVisible(win).as_bool() => _ = DestroyWindow(win),
            DONE => ui.done(win),
            WM_CLOSE if ui.page.get() == Page::Busy => {}
            // Microsoft's installer goes on. Out of sight this waits for it and then clears up after it.
            WM_CLOSE if ui.page.get() == Page::Engine => _ = ShowWindow(win, SW_HIDE),
            WM_DESTROY => PostQuitMessage(0),
            _ => return usual(),
        }
    }
    LRESULT(0)
}
