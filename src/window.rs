//! A browser window: the native frame, the toolbar, the menu popup and the tabs inside it.

use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result, w};

use crate::app::{after, animate, app, defer, pace, try_app};
use crate::spaces::{self, Shelf};
use crate::tab::Tab;
use crate::tools::Context;
use crate::util::*;
use crate::view::View;
use crate::{crx, deck, downloads, ipc, keys, look, menus};

const MAIN: PCWSTR = w!("OxideMain");
const POPUP: PCWSTR = w!("OxidePopup");

/// Bare strip above the toolbar where the window can be grabbed to resize it.
const GRIP: f64 = 5.0;
/// How long the page before stays in sight while a new one has painted nothing, and how long that one may stay out of
/// sight for it (milliseconds).
const STILL: u32 = 800;
const WAIT: u32 = 3000;
/// Room the menu window has around the menu itself for its shadow, in CSS pixels. `overlay.css` has the same numbers.
const GAP: f64 = 4.0;
const EDGE: f64 = 20.0;
const FOOT: f64 = 28.0;

#[derive(Clone, Copy, Default)]
struct Anchor {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    /// Line the popup up with the right edge instead of the left.
    end: bool,
}

/// The floating window menus are drawn in, so they can extend over the page.
pub struct Popup {
    pub hwnd: HWND,
    view: RefCell<Option<View>>,
    waiting: RefCell<Option<Value>>,
    kind: RefCell<String>,
    anchor: Cell<Anchor>,
    shown: Cell<bool>,
    /// What it shows leaves the keyboard to the address bar.
    quiet: Cell<bool>,
    /// Counts openings and closings, so the end of an old fade does not hide a new menu.
    turn: Cell<u32>,
    closed: RefCell<(String, i64)>,
}

impl Popup {
    pub fn send(&self, msg: &Value) {
        if let Some(v) = &*self.view.borrow() {
            v.send(msg);
        }
    }
}

struct ExtPopup {
    hwnd: HWND,
    /// Stands for it in the list of downloads, where tabs have their number.
    owner: u32,
    id: String,
    view: Option<View>,
}

pub struct Window {
    pub hwnd: HWND,
    pub private: bool,
    chrome: RefCell<Option<View>>,
    chrome_ready: Cell<bool>,
    pub overlay: Popup,
    ext_popup: RefCell<Option<ExtPopup>>,
    ext_closed: RefCell<(String, i64)>,
    /// The space on screen, and what the others have in this window. `tabs`, `active`, `groups` and `pairs` always
    /// belong to the one on screen.
    pub space: Cell<i64>,
    pub shelves: RefCell<Vec<Shelf>>,
    pub tabs: RefCell<Vec<Rc<Tab>>>,
    pub active: Cell<u32>,
    pub groups: RefCell<Vec<deck::Group>>,
    pub pairs: RefCell<Vec<deck::Pair>>,
    /// Thin windows over the page area: the edge between two pages, the edge of the strip at the side, and the line over
    /// the page in use.
    pub seams: (HWND, HWND, HWND),
    /// Pages that were on screen before the tab in front, and stay until that one has painted something.
    still: RefCell<Vec<u32>>,
    still_turn: Cell<u32>,
    glass: HWND,
    pub accent: Cell<COLORREF>,
    /// The window the engine made for the toolbar, which goes under the pages when tabs are at the side.
    chrome_hwnd: Cell<HWND>,
    /// Closed tabs of a private window; the others are in `App::closed`.
    closed: RefCell<Vec<Value>>,
    /// The page waiting for an answer to its context menu.
    pub context: RefCell<Option<Context>>,
    /// Where "Hide this element" was chosen, and how many steps outwards the user went.
    pub zap: Cell<(POINT, i32)>,
    fullscreen: Cell<Option<WINDOWPLACEMENT>>,
    /// The tab whose page asked for full screen, 0 if the user did.
    pub full_by: Cell<u32>,
    /// The user had already chosen full screen before that page did.
    was_full: Cell<bool>,
    /// The window that says so.
    pub notice: Cell<isize>,
    dirty: Cell<bool>,
    pub focus_page: Cell<bool>,
    /// The tab that was last given the keyboard without a click, and when.
    pub color: Cell<COLORREF>,
    /// What the browser's own pages are painted on; tabs show it before a page has drawn anything.
    pub surface: Cell<look::Rgb>,
    /// The bookmarks bar is showing.
    marks: Cell<bool>,
    /// Changes when the page is placed for good, which ends a slide.
    slide: Cell<u32>,
    closing: Cell<bool>,
}

pub enum Open {
    Front,
    Back,
}

pub fn scheme() -> COREWEBVIEW2_PREFERRED_COLOR_SCHEME {
    match app().settings.borrow().theme.as_str() {
        "light" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        "dark" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        _ => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
    }
}

pub fn register_classes() -> Result<()> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let base = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(inst), PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        if RegisterClassExW(&WNDCLASSEXW { lpszClassName: MAIN, lpfnWndProc: Some(main_proc), ..base }) == 0
            || RegisterClassExW(&WNDCLASSEXW { lpszClassName: POPUP, lpfnWndProc: Some(popup_proc), ..base }) == 0
        {
            return Err(windows::core::Error::from_thread());
        }
        deck::register();
        crate::notice::register();
        Ok(())
    }
}

const TOOLBAR: &str = "oxide://chrome/";
const MENUS: &str = "oxide://overlay/";

/// Strip and surface of private windows, as in `common.css`.
const PRIVATE: (look::Rgb, look::Rgb) = ([0x1b, 0x16, 0x27], [0x2a, 0x23, 0x39]);

fn colorref(c: look::Rgb) -> COLORREF {
    COLORREF(u32::from_le_bytes([c[0], c[1], c[2], 0]))
}
fn last(k: &str, or: look::Rgb) -> look::Rgb {
    app().store.get(k).and_then(|v| look::parse(&v)).unwrap_or(or)
}

fn round_corners(h: HWND) {
    let v = DWMWCP_ROUND;
    let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const v).cast(), size_of_val(&v) as u32) };
}

/// A see-through popup leaves its shape and shadow to the page in it, so menus can fade and grow.
unsafe fn new_popup(owner: HWND, clear: bool) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, POPUP, w!(""), WS_POPUP | WS_CLIPCHILDREN, 0, 0, 10, 10, Some(owner), None, Some(inst), None)?;
        if clear {
            let v = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const v).cast(), size_of_val(&v) as u32).ok();
            // An empty region: nothing is blurred, but the window gets a real alpha channel.
            let r = CreateRectRgn(0, 0, -1, -1);
            let _ = DwmEnableBlurBehindWindow(h, &DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: true.into(), hRgnBlur: r, fTransitionOnMaximized: false.into() });
            let _ = DeleteObject(r.into());
        } else {
            round_corners(h);
        }
        Ok(h)
    }
}

impl Window {
    /// Opens a window. `saved` is an entry from the stored session.
    pub fn open(private: bool, saved: Option<&Value>) -> Result<Rc<Window>> {
        let a = app();
        if !private {
            a.keep_session();
        }
        let hwnd = unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let title = if private { w!("Oxide (Private)") } else { w!("Oxide") };
            CreateWindowExW(
                WINDOW_EX_STYLE(0), MAIN, title, WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, None, None, Some(inst), None,
            )?
        };
        let overlay = Popup {
            hwnd: unsafe { new_popup(hwnd, true)? },
            view: RefCell::default(),
            waiting: RefCell::default(),
            kind: RefCell::default(),
            anchor: Cell::default(),
            shown: Cell::new(false),
            quiet: Cell::new(false),
            turn: Cell::new(0),
            closed: RefCell::default(),
        };
        let win = Rc::new(Window {
            hwnd,
            private,
            chrome: RefCell::default(),
            chrome_ready: Cell::new(false),
            overlay,
            ext_popup: RefCell::default(),
            ext_closed: RefCell::default(),
            space: Cell::new(spaces::FIRST),
            shelves: RefCell::default(),
            tabs: RefCell::default(),
            active: Cell::new(0),
            groups: RefCell::default(),
            pairs: RefCell::default(),
            seams: (deck::new_seam(hwnd)?, deck::new_seam(hwnd)?, deck::new_seam(hwnd)?),
            still: RefCell::default(),
            still_turn: Cell::default(),
            glass: deck::new_glass(hwnd)?,
            accent: Cell::new(colorref([0xb0, 0x45, 0x1a])),
            chrome_hwnd: Cell::default(),
            closed: RefCell::default(),
            context: RefCell::default(),
            zap: Cell::default(),
            fullscreen: Cell::new(None),
            full_by: Cell::new(0),
            was_full: Cell::default(),
            notice: Cell::new(0),
            dirty: Cell::new(false),
            focus_page: Cell::new(false),
            color: Cell::new(colorref(if private { PRIVATE.0 } else { last("strip", [0x1a, 0x1c, 0x1f]) })),
            surface: Cell::new(if private { PRIVATE.1 } else { last("surface", [0x26, 0x29, 0x2d]) }),
            marks: Cell::new(a.settings.borrow().bookmarks_show == "always"),
            closing: Cell::new(false),
            slide: Cell::new(0),
        });
        a.windows.borrow_mut().push(win.clone());

        let mut maximized = false;
        unsafe {
            let s = win.scale();
            let rect: Option<Vec<i32>> = saved.and_then(|v| serde_json::from_value(v["rect"].clone()).ok());
            let (x, y, w, h) = match rect.as_deref() {
                Some(&[x, y, w, h]) if on_screen(x, y, w, h) => {
                    maximized = saved.is_some_and(|v| v["max"] == true);
                    (x, y, w, h)
                }
                _ => {
                    let work = win.work_area();
                    let (ww, wh) = (work.right - work.left, work.bottom - work.top);
                    let (w, h) = (((1280.0 * s) as i32).min(ww * 9 / 10), ((820.0 * s) as i32).min(wh * 9 / 10));
                    let step = 28 * (a.windows.borrow().len() as i32 - 1) % 200;
                    (work.left + (ww - w) / 2 + step, work.top + (wh - h) / 2 + step, w, h)
                }
            };
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            let _ = ShowWindow(hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
            let _ = UpdateWindow(hwnd);
        }
        win.create_toolbar();
        Ok(win)
    }

    /// Another window. A normal one shows the same space as this one. `place` is as in the stored session.
    pub fn open_beside_this(&self, private: bool, place: Option<&Value>) -> Result<Rc<Window>> {
        let w = Window::open(private, place)?;
        if !private && !self.private {
            w.space.set(self.space.get());
        }
        Ok(w)
    }

    fn create_toolbar(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        View::create(self.hwnd, spaces::FIRST, self.private, move |r| {
            let (Some(win), Ok(v)) = (me.upgrade(), r.inspect_err(|e| eprintln!("toolbar: {e}"))) else { return };
            let c = win.color.get().0;
            v.background(Some([c as u8, (c >> 8) as u8, (c >> 16) as u8]));
            v.zoom(win.ui_size());
            let setup = || -> Result<()> {
                v.lock_down(win.private, TOOLBAR)?;
                let mut token = 0;
                let me = Rc::downgrade(&win);
                unsafe {
                    v.web.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                        if let (Some(w), Some(args)) = (me.upgrade(), args.filter(|a| no_fragment(&get_str(|p| a.Source(p))) == TOOLBAR)) {
                            ipc::receive(&w, ipc::Src::Toolbar, &get_str(|p| args.WebMessageAsJson(p)));
                        }
                        Ok(())
                    })), &mut token)?;
                    let me = Rc::downgrade(&win);
                    v.ctl.add_GotFocus(&FocusChangedEventHandler::create(Box::new(move |_, _| {
                        if let Some(w) = me.upgrade() {
                            w.focus_page.set(false);
                        }
                        Ok(())
                    })), &mut token)?;
                    let me = Rc::downgrade(&win);
                    v.ctl.add_AcceleratorKeyPressed(&keys::handler(move || me.upgrade(), false), &mut token)
                }
            };
            if let Err(e) = setup() {
                eprintln!("toolbar: {e}");
                let _ = unsafe { v.ctl.Close() }; // better none than one without its limits
                return;
            }
            if !win.private && app().profile.borrow().is_none() {
                *app().profile.borrow_mut() = v.profile();
                app().refresh_exts();
            }
            if !win.private {
                crate::ext::adopt_tabs(&v);
            }
            v.navigate(TOOLBAR);
            *win.chrome.borrow_mut() = Some(v);
            win.chrome_hwnd.set(HWND::default());
            win.apply_theme();
            win.layout();
        });
    }

    /// The toolbar page has loaded; now there is time to prepare the menu popup.
    pub fn toolbar_ready(self: &Rc<Self>) {
        self.chrome_ready.set(true);
        crate::update::up(app().watched.get());
        self.tell_keys();
        self.tell_side();
        self.push_state();
        if let Some(why) = app().restarted.take() {
            self.tell_toolbar(json!({"type": "restarted", "why": why}));
        }
        if self.overlay.view.borrow().is_some() {
            return;
        }
        let me = Rc::downgrade(self);
        View::create(self.overlay.hwnd, spaces::FIRST, self.private, move |r| {
            let (Some(win), Ok(v)) = (me.upgrade(), r) else { return };
            if let Err(e) = v.lock_down(win.private, MENUS) {
                eprintln!("menus: {e}");
                let _ = unsafe { v.ctl.Close() };
                return;
            }
            v.background(None);
            v.zoom(win.ui_size());
            let mut token = 0;
            let me = Rc::downgrade(&win);
            unsafe {
                let _ = v.web.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(w), Some(args)) = (me.upgrade(), args.filter(|a| no_fragment(&get_str(|p| a.Source(p))) == MENUS)) {
                        ipc::receive(&w, ipc::Src::Overlay, &get_str(|p| args.WebMessageAsJson(p)));
                    }
                    Ok(())
                })), &mut token);
                let me = Rc::downgrade(&win);
                let _ = v.ctl.add_AcceleratorKeyPressed(&keys::handler(move || me.upgrade(), false), &mut token);
            }
            v.navigate(MENUS);
            *win.overlay.view.borrow_mut() = Some(v);
        });
    }

    // ---- geometry

    pub fn scale(&self) -> f64 {
        f64::from(unsafe { GetDpiForWindow(self.hwnd) }.max(96)) / 96.0
    }

    /// Toolbar and menus can be larger or smaller than pages.
    fn ui_size(&self) -> f64 {
        f64::from(app().settings.borrow().ui_size) / 100.0
    }
    /// Screen pixels per CSS pixel in the toolbar and menus.
    pub fn ui(&self) -> f64 {
        self.scale() * self.ui_size()
    }

    fn maximized(&self) -> bool {
        unsafe {
            if !IsIconic(self.hwnd).as_bool() {
                return IsZoomed(self.hwnd).as_bool();
            }
            // Minimized it counts as what it returns to, or its tabs would jump when it does.
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(self.hwnd, &mut p).is_ok() && p.flags.contains(WPF_RESTORETOMAXIMIZED)
        }
    }

    fn work_area(&self) -> RECT {
        monitor(self.hwnd).rcWork
    }

    fn bar_top(&self) -> i32 {
        if self.maximized() || self.fullscreen.get().is_some() { 0 } else { (GRIP * self.scale()).round() as i32 }
    }

    fn bar_height(&self) -> i32 {
        if self.fullscreen.get().is_some() {
            return 0;
        }
        let (strip, bar, marks) = look::rows(&app().settings.borrow());
        ((strip + bar + if self.marks.get() { marks } else { 0.0 }) * self.ui()).round() as i32
    }

    /// Shows or hides the bookmarks bar if the page on screen or the settings call for it.
    fn check_marks(&self) -> bool {
        let on = self.active_tab().is_some_and(|t| app().settings.borrow().marks_on(&t.url.borrow()));
        self.marks.replace(on) != on
    }

    /// Colours, sizes or speed have changed. Pages get the new style sheet at once.
    pub fn apply_look(&self) {
        let css = |host: &str| json!({"type": "look", "css": look::css(&app().settings.borrow(), host)});
        for v in [self.chrome.borrow().clone(), self.overlay.view.borrow().clone()].into_iter().flatten() {
            v.zoom(self.ui_size());
        }
        self.tell_toolbar(css("chrome"));
        self.overlay.send(&css("overlay"));
        for t in self.every_tab() {
            t.send(&css(&host_of(&t.url.borrow())));
        }
        self.tell_side();
        self.check_marks();
        self.layout();
        self.sync();
    }

    /// The strip with the tabs stands at the side.
    fn upright(&self) -> bool {
        app().settings.borrow().tabs_place == "side"
    }

    /// Where pages go.
    pub fn page_rect(&self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        r.top = (self.bar_top() + self.bar_height()).min(r.bottom);
        if self.upright() && self.fullscreen.get().is_none() {
            r.left = ((deck::side_width(&app().settings.borrow()) * self.ui()).round() as i32).min(r.right / 2);
        }
        r
    }

    /// A place in the toolbar, in its own pixels, as a place on the screen.
    pub fn from_toolbar(&self, x: f64, y: f64) -> POINT {
        let mut p = POINT { x: (x * self.ui()).round() as i32, y: (y * self.ui()).round() as i32 + self.bar_top() };
        let _ = unsafe { ClientToScreen(self.hwnd, &mut p) };
        p
    }
    fn to_toolbar(&self, mut p: POINT) -> (f64, f64) {
        let _ = unsafe { ScreenToClient(self.hwnd, &mut p) };
        (f64::from(p.x) / self.ui(), f64::from(p.y - self.bar_top()) / self.ui())
    }
    /// Whether a place on the screen is on the toolbar or the strip at the side, where tabs can be dropped.
    pub fn on_strip(&self, mut p: POINT) -> bool {
        let page = self.page_rect();
        let _ = unsafe { ScreenToClient(self.hwnd, &mut p) };
        self.fullscreen.get().is_none() && (p.y < page.top || p.x < page.left)
    }
    /// A tab was dropped there: the toolbar finds its place in the row.
    pub fn tell_landed(&self, id: u32, at: POINT) {
        let (x, y) = self.to_toolbar(at);
        self.tell_toolbar(json!({"type": "landed", "id": id, "x": x, "y": y}));
    }
    /// Where the window is when it does not fill the screen.
    pub fn normal_rect(&self) -> RECT {
        self.placement().rcNormalPosition
    }
    fn placement(&self) -> WINDOWPLACEMENT {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = unsafe { GetWindowPlacement(self.hwnd, &mut p) };
        self.fullscreen.get().unwrap_or(p)
    }
    pub fn move_to(&self, r: RECT, max: bool) {
        unsafe {
            if IsZoomed(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            // Twice, because on the way to a screen with another scale Windows changes the size.
            for _ in 0..2 {
                let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if max {
                let _ = ShowWindow(self.hwnd, SW_MAXIMIZE);
            }
        }
    }

    /// Where a tab's page goes: all of the room, or its half.
    fn place_of(&self, id: u32) -> RECT {
        let mut r = self.page_rect();
        let Some(p) = self.pair_of(id).filter(|_| self.shown().len() == 2) else { return r };
        let s = self.scale();
        let (seam, line) = ((deck::SEAM * s).round() as i32, (deck::LINE * s).round() as i32);
        let cut = r.left + (f64::from(r.right - r.left) * p.share).round() as i32;
        r.top = (r.top + line).min(r.bottom);
        if p.left == id { r.right = cut - seam / 2 } else { r.left = cut - seam / 2 + seam }
        r
    }

    /// The same for its view. One that has not painted anything yet waits next to the window, where it can paint unseen.
    fn seat_of(&self, t: &Tab) -> RECT {
        let mut r = self.place_of(t.id);
        if !t.drawn.get() {
            let mut all = RECT::default();
            let _ = unsafe { GetClientRect(self.hwnd, &mut all) };
            (r.left, r.right) = (r.left + all.right, r.right + all.right);
        }
        r
    }

    /// A page has painted for the first time: now it comes into sight, and the one before it goes.
    pub fn page_drawn(self: &Rc<Self>, id: u32) {
        let Some(t) = self.tab(id).filter(|t| !t.drawn.replace(true)) else { return };
        let shown = self.shown();
        if shown.contains(&t.id) {
            if shown.iter().filter_map(|i| self.tab(*i)).all(|t| t.drawn.get()) {
                self.still.borrow_mut().clear();
            }
            self.layout();
            self.sync(); // from now on the toolbar names what is in sight
        }
    }

    /// The tabs in front have changed from `before`. Until they have painted, what was there stays.
    fn keep_still(self: &Rc<Self>, before: &[u32]) {
        let shown = self.shown();
        let turn = self.still_turn.get() + 1;
        self.still_turn.set(turn);
        if shown.iter().filter_map(|i| self.tab(*i)).all(|t| t.drawn.get()) {
            return self.still.borrow_mut().clear();
        }
        let seen = |i: &u32| !shown.contains(i) && self.tab(*i).is_some_and(|t| t.drawn.get() && t.visible.get());
        if before.iter().any(seen) {
            *self.still.borrow_mut() = before.iter().copied().filter(seen).collect();
        } else {
            self.still.borrow_mut().retain(seen);
        }
        for (ms, all) in [(STILL, false), (WAIT, true)] {
            let me = Rc::downgrade(self);
            after(ms, move || {
                let Some(w) = me.upgrade().filter(|w| w.still_turn.get() == turn) else { return };
                w.still.borrow_mut().clear();
                if all {
                    w.shown().into_iter().for_each(|i| w.page_drawn(i));
                }
                w.layout();
            });
        }
    }

    pub fn layout(&self) {
        self.slide.set(self.slide.get() + 1);
        let page = self.page_rect();
        let full = self.fullscreen.get().is_some();
        let upright = self.upright();
        if let Some(c) = &*self.chrome.borrow() {
            if !full {
                // With the tabs at the side the toolbar fills the window and the pages lie on it.
                c.bounds(RECT { left: 0, top: self.bar_top(), right: page.right, bottom: if upright { page.bottom } else { page.top } });
                if upright {
                    self.sink_toolbar(8);
                }
            }
            c.show(!full);
        }
        let shown = self.shown();
        for t in shown.iter().filter_map(|i| self.tab(*i)) {
            if let Some(v) = t.view() {
                v.bounds(self.seat_of(&t));
            }
        }
        self.show_views();
        let still = !self.still.borrow().is_empty();
        deck::put_seam(self.glass, still.then_some(page));
        let edge = |x: i32, w: f64| { let w = (w * self.scale()).round() as i32; RECT { left: x, top: page.top, right: x + w, bottom: page.bottom } };
        let two = shown.len() == 2 && !still;
        deck::put_seam(self.seams.0, two.then(|| edge(self.place_of(shown[0]).right, deck::SEAM)));
        deck::put_seam(self.seams.1, (upright && !full).then(|| edge(page.left - (4.0 * self.scale()).round() as i32, 4.0)));
        deck::put_seam(self.seams.2, two.then(|| {
            let r = self.place_of(self.active.get());
            RECT { left: r.left, top: page.top, right: r.right, bottom: r.top }
        }));
    }

    /// Puts the toolbar's window below the pages. The engine makes that window and does not say which one it is, but it
    /// is the only one that begins at the top left. It moves there a moment after it was told to, hence the tries.
    fn sink_toolbar(&self, tries: u32) {
        let mut h = self.chrome_hwnd.get();
        if h.is_invalid() {
            let (mut all, top) = (RECT::default(), self.bar_top());
            let _ = unsafe { GetClientRect(self.hwnd, &mut all) };
            h = children(self.hwnd).into_iter().find(|c| {
                let mut r = RECT::default();
                let _ = unsafe { GetWindowRect(*c, &mut r) };
                let mut p = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
                unsafe { MapWindowPoints(None, Some(self.hwnd), &mut p) };
                p[0].x == 0 && p[0].y == top && p[1].x == all.right && p[1].y == all.bottom && *c != self.seams.0 && *c != self.seams.1 && *c != self.seams.2
            }).unwrap_or_default();
            self.chrome_hwnd.set(h);
        }
        if !h.is_invalid() {
            let _ = unsafe { SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        } else if tries > 0 {
            let me = self.hwnd.0 as isize;
            after(40, move || {
                if let Some(w) = app().window(HWND(me as *mut _)).filter(|w| w.upright() && w.fullscreen.get().is_none()) {
                    w.sink_toolbar(tries - 1);
                }
            });
        }
    }

    /// Shows the pages that belong on screen and hides the others.
    fn show_views(&self) {
        let shown = [self.shown(), self.still.borrow().clone()].concat();
        let min = unsafe { IsIconic(self.hwnd).as_bool() };
        for t in self.every_tab() {
            if let Some(v) = t.view() {
                let on = shown.contains(&t.id) && !min;
                if t.visible.replace(on) != on {
                    v.show(on);
                }
            }
        }
    }

    /// The bookmarks bar comes or goes: the page glides over it, and is resized only once.
    fn slide_marks(self: &Rc<Self>) {
        let (Some(v), Some(c)) = (self.active_tab().and_then(|t| t.view()), self.chrome.borrow().clone()) else { return self.layout() };
        let (page, mut was) = (self.page_rect(), RECT::default());
        let _ = unsafe { v.ctl.Bounds(&mut was) };
        let (from, to) = (was.top, page.top);
        if self.fullscreen.get().is_some() || from == to || was.right != page.right || self.upright() || self.shown().len() > 1 {
            return self.layout();
        }
        let height = page.bottom - from.min(to);
        c.bounds(RECT { left: 0, top: self.bar_top(), right: page.right, bottom: from.max(to) });
        let turn = self.slide.get() + 1;
        self.slide.set(turn);
        let me = Rc::downgrade(self);
        animate(160.0, move |t| {
            let Some(w) = me.upgrade().filter(|w| w.slide.get() == turn) else { return false };
            if t >= 1.0 {
                w.layout();
            } else {
                let top = from + (f64::from(to - from) * t).round() as i32;
                v.bounds(RECT { left: 0, top, right: page.right, bottom: top + height });
            }
            true
        });
    }

    /// A page went into or out of full screen, for example a video.
    pub fn page_fullscreen(self: &Rc<Self>, id: u32, on: bool) {
        if on && self.shown().contains(&id) && self.full_by.get() != id {
            self.activate(id);
            self.was_full.set(self.fullscreen.get().is_some());
            if !self.was_full.get() {
                self.set_fullscreen(true);
            }
            self.full_by.set(id);
            self.layout();
            crate::notice::full_screen(self, &self.tab(id).map(|t| t.page_host()).unwrap_or_default());
        } else if !on && self.full_by.get() == id {
            self.end_page_fullscreen();
        }
    }

    /// The window goes back to what it was before the page filled the screen.
    pub fn end_page_fullscreen(self: &Rc<Self>) {
        if self.was_full.take() {
            self.full_by.set(0);
            self.layout();
        } else {
            self.set_fullscreen(false);
        }
    }

    pub fn set_fullscreen(self: &Rc<Self>, on: bool) {
        if on == self.fullscreen.get().is_some() || self.closing.get() {
            return;
        }
        self.hide_overlay_now();
        self.full_by.set(0);
        self.was_full.set(false);
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            let frame = (WS_CAPTION | WS_THICKFRAME).0 as isize;
            if on {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(self.hwnd, &mut p);
                self.fullscreen.set(Some(p));
                let r = monitor(self.hwnd).rcMonitor;
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, style & !frame);
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
            } else if let Some(p) = self.fullscreen.take() {
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, style | frame);
                let _ = SetWindowPlacement(self.hwnd, &p);
                let _ = SetWindowPos(self.hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
            }
        }
        self.layout();
        self.sync();
    }

    // ---- state shown in the toolbar

    /// Schedules one update, however many things changed.
    pub fn sync(&self) {
        if self.chrome_ready.get() && !self.dirty.replace(true) {
            let hwnd = self.hwnd;
            defer(move || {
                if let Some(w) = app().window(hwnd) {
                    w.push_state();
                }
            });
        }
    }

    pub fn tell_toolbar(&self, msg: Value) {
        if let Some(c) = &*self.chrome.borrow() {
            c.send(&msg);
        }
    }

    fn push_state(self: &Rc<Self>) {
        self.dirty.set(false);
        let a = app();
        if self.check_marks() {
            self.slide_marks();
        }
        let st = a.settings.borrow();
        let tabs: Vec<Value> = self
            .tabs
            .borrow()
            .iter()
            .map(|t| {
                let (url, title) = t.shown_as();
                json!({"id": t.id, "group": t.group.get(), "beside": self.pair_of(t.id).map(|p| p.other(t.id)), "title": title, "url": url, "icon": *t.icon.borrow(), "loading": t.loading.get(), "volume": t.volume.get(),
                    "pinned": t.pinned.get(), "muted": t.muted.get(), "audible": t.audible.get(), "asleep": t.asleep.get()})
            })
            .collect();
        let nav = self.active_tab().map(|t| {
            let url = if t.reading() { t.address() } else { t.shown_as().0 };
            let store_ext = if self.private { None } else { crx::store_id(&url) };
            json!({"url": url, "back": t.can_back.get(), "forward": t.can_fwd.get(), "loading": t.loading.get(),
                "bookmarked": a.store.bookmark(&url).is_some(), "blocked": t.blocked.get(), "shield": t.shielded.get(), "readable": t.readable.get(), "reading": t.reading(),
                "zoom": (t.zoom.get() * 100.0).round(), "zoomHome": st.zoom, "site": crate::rules::owner_part(&host_of(&url)), "safety": *t.safety.borrow(), "openedBy": t.opened_by(), "held": t.held.borrow().len(),
                "storeExt": store_ext.filter(|_| !t.store_ready.get()).map(|id| json!({"id": id, "installed": a.exts.borrow().iter().any(|e| e.id == id)}))})
        });
        let exts: Vec<Value> = if self.private {
            vec![]
        } else {
            a.exts.borrow().iter().filter(|e| e.enabled && (e.man.popup.is_some() || e.man.options.is_some()))
                .map(|e| json!({"id": e.id, "name": e.man.name})).collect()
        };
        self.tell_toolbar(json!({
            "type": "state", "space": self.space_json(), "tabs": tabs, "groups": self.groups_json(), "side": st.tabs_place == "side", "active": self.active.get(), "nav": nav, "private": self.private,
            "maximized": self.maximized(), "search": st.search_name(), "exts": exts, "downloads": downloads::summary(self.private),
            "newEngine": a.engine_waits.get(), "newVersion": a.update_waits(), "bookmarks": if self.marks.get() { menus::bar() } else { Value::Null }, "toolbar": st.toolbar,
        }));
    }

    pub fn apply_theme(&self) {
        if let Some(p) = self.chrome.borrow().as_ref().and_then(|c| c.profile()) {
            let _ = unsafe { p.SetPreferredColorScheme(scheme()) };
        }
    }

    /// The toolbar page reports its colours so that what Windows paints matches.
    pub fn set_colors(&self, a: &Value) {
        let get = |k: &str| a[k].as_str().and_then(look::parse);
        let Some(strip) = get("strip") else { return };
        self.color.set(colorref(strip));
        let v = colorref(strip);
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            // Windows 10 has no such thing and says no, which is fine.
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_BORDER_COLOR, (&raw const v).cast(), size_of_val(&v) as u32);
        }
        if let Some(c) = &*self.chrome.borrow() {
            c.background(Some(strip));
        }
        if let Some(s) = get("surface") {
            self.surface.set(s);
        }
        if let Some(c) = get("accent") {
            self.accent.set(colorref(c));
        }
        for h in [self.seams.0, self.seams.1, self.seams.2] {
            let _ = unsafe { InvalidateRect(Some(h), None, true) };
        }
        if !self.private && a["done"] == true {
            // The next window opens in these, before its toolbar has loaded.
            for k in ["strip", "surface"] {
                app().store.set(k, a[k].as_str().unwrap_or(""));
            }
        }
    }

    pub fn surface_color(&self) -> COLORREF {
        colorref(self.surface.get())
    }

    pub fn flash_downloads(&self) {
        self.tell_toolbar(json!({"type": "downloadStarted"}));
    }

    // ---- tabs

    /// A tab of this window, whichever space it is in.
    pub fn tab(&self, id: u32) -> Option<Rc<Tab>> {
        self.here(id).or_else(|| self.shelves.borrow().iter().flat_map(|s| &s.tabs).find(|t| t.id == id).cloned())
    }
    /// The same, but only if it stands in the strip.
    pub fn here(&self, id: u32) -> Option<Rc<Tab>> {
        self.tabs.borrow().iter().find(|t| t.id == id).cloned()
    }
    pub fn active_tab(&self) -> Option<Rc<Tab>> {
        self.here(self.active.get())
    }
    fn index_of(&self, id: u32) -> Option<usize> {
        self.tabs.borrow().iter().position(|t| t.id == id)
    }

    pub fn insert(self: &Rc<Self>, url: &str, at: Option<usize>) -> Rc<Tab> {
        let t = Rc::new(Tab::new(app().next_id(), self, url, self.space.get()));
        let mut tabs = self.tabs.borrow_mut();
        let pinned = tabs.iter().filter(|t| t.pinned.get()).count();
        let i = at.unwrap_or(tabs.len()).clamp(pinned, tabs.len());
        tabs.insert(i, t.clone());
        drop(tabs);
        self.settle(t.id);
        t
    }

    pub fn new_tab(self: &Rc<Self>, url: &str, how: Open) -> Rc<Tab> {
        let next = self.index_of(self.active.get()).map(|i| i + 1);
        let blank = url.starts_with("oxide://newtab");
        let t = self.insert(url, if blank { None } else { next });
        // A link opened from a group stays in it.
        if let (false, Some(from)) = (blank, self.active_tab()) {
            t.group.set(from.group.get());
            self.settle(t.id);
        }
        t.go(url);
        if matches!(how, Open::Front) {
            self.focus_page.set(!blank);
            self.activate(t.id);
            if blank {
                self.focus_address();
            }
        }
        self.sync();
        app().session_changed();
        t
    }

    /// A page asked for a new window; it becomes a tab that keeps its link to the opener.
    pub fn adopt(self: &Rc<Self>, opener: &Rc<Tab>, args: ICoreWebView2NewWindowRequestedEventArgs, wait: ICoreWebView2Deferral) {
        let url = get_str(|p| unsafe { args.Uri(p) });
        let back = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) < 0 || GetKeyState(i32::from(VK_MBUTTON.0)) < 0 };
        // Until the new page is there, its opener can write into this tab. It must not do so under another site's address.
        // The engine takes a view of the opener's own profile only, so the tab goes where the opener is.
        let here = opener.space == self.space.get();
        let t = if here {
            let t = self.insert("about:blank", self.index_of(opener.id).map(|i| i + 1));
            t.group.set(opener.group.get());
            self.settle(t.id);
            t
        } else {
            self.shelve(opener.space, "about:blank", self.shelf_index(opener.id).map(|i| i + 1), opener.group.get())
        };
        t.inherit(opener);
        t.await_page(&url);
        let me = Rc::downgrade(&t);
        t.ensure(move |v| {
            let ok = unsafe {
                let ok = args.SetNewWindow(&v.web).is_ok();
                let _ = args.SetHandled(true);
                let _ = wait.Complete();
                ok
            };
            if let (false, true, Some(t)) = (ok, is_web(&url), me.upgrade()) {
                t.go(&url);
            }
            true
        });
        if !back && here {
            self.focus_page.set(true);
            self.activate(t.id);
        } else if !back {
            self.choose_shelved(t.id); // a page out of sight does not get to change what is on screen
        }
        self.sync();
        app().session_changed();
    }

    /// The tab's WebView2 has just been created.
    pub fn view_ready(self: &Rc<Self>, t: &Rc<Tab>, v: &View) {
        v.bounds(self.seat_of(t));
        let on = self.shown().contains(&t.id);
        t.visible.set(on);
        v.show(on);
        if self.upright() {
            self.layout(); // the engine has just put a window over everything
        }
        // A tab that comes up here because the one before went to a window of its own must not call the user back.
        let elsewhere = app().window(unsafe { GetForegroundWindow() }).is_some_and(|w| w.hwnd != self.hwnd);
        if t.id == self.active.get() && self.focus_page.get() && !elsewhere {
            self.give_focus(t.id, &v);
        }
    }

    /// Brings a tab to the front, and the space it is in.
    pub fn activate(self: &Rc<Self>, id: u32) {
        if self.here(id).is_some() {
            self.bring(id, &self.shown(), self.active.get());
        } else {
            self.fetch(id);
        }
    }

    /// The same for a tab in the strip. `before` was on screen until now, and `old` in front.
    pub fn bring(self: &Rc<Self>, id: u32, before: &[u32], old: u32) {
        let Some(t) = self.here(id) else { return };
        // Extensions often open a welcome tab as they are added; that must not take the result away.
        if self.overlay_kind() != "install" || app().pending_ext.borrow().is_some() {
            self.hide_overlay();
        }
        self.close_ext_popup();
        self.active.set(id);
        // A page that filled the screen cannot stay under the toolbar for the next one.
        let filled = old != id && old != 0 && self.full_by.get() == old;
        self.keep_still(if filled { &[] } else { before });
        if filled {
            // Its video filled the screen. The next tab needs the toolbar back.
            self.end_page_fullscreen();
            if let Some(v) = self.tab(old).and_then(|o| o.view()) {
                v.eval("document.exitFullscreen().catch(()=>{})", |_| {});
            }
        }
        if self.check_marks() {
            self.layout();
        }
        // Closing a tab returns to the page that opened it, but only until another tab is chosen.
        for o in self.tabs.borrow().iter().filter(|o| o.id != id) {
            o.opener.set(0);
        }
        let shown = self.shown();
        for t in shown.iter().chain(before).filter_map(|i| self.tab(*i)) {
            t.used.set(now_ms());
        }
        for t in shown.iter().filter_map(|i| self.tab(*i)) {
            t.asleep.set(false);
            if t.view().is_none() {
                t.ensure(|_| false);
            }
        }
        self.layout();
        if let Some(v) = t.view().filter(|_| self.focus_page.get()) {
            self.give_focus(id, &v);
        }
        self.sync();
        app().session_changed();
    }

    /// Closes a tab that turned out to be an ad, leaving no trace in the list of closed tabs.
    pub fn drop_tab(self: &Rc<Self>, id: u32) {
        self.end_tab(id, false);
    }
    pub fn close_tab(self: &Rc<Self>, id: u32) {
        self.end_tab(id, true);
    }

    fn end_tab(self: &Rc<Self>, id: u32, remember: bool) {
        if self.index_of(id).is_none() {
            return self.end_shelved(id, remember);
        }
        if self.tabs.borrow().len() == 1 && self.end_last(id) {
            return;
        }
        let Some((t, i)) = self.pull(id) else { return };
        if remember {
            self.remember(&t, i);
        }
        t.close();
        self.sync();
        app().session_changed();
    }

    /// Takes a tab out of the row. If it was in front, another one comes up. Says where it was.
    pub fn pull(self: &Rc<Self>, id: u32) -> Option<(Rc<Tab>, usize)> {
        let i = self.index_of(id)?;
        let t = self.tabs.borrow_mut().remove(i);
        let beside = self.pair_of(id).map(|p| p.other(id));
        self.pairs.borrow_mut().retain(|p| !p.has(id));
        self.settle(0);
        if self.active.get() == id {
            let next = beside.or_else(|| deck::next_to(&self.tabs.borrow(), &t, i)).unwrap_or(0);
            if self.full_by.get() == id {
                self.end_page_fullscreen();
            }
            self.focus_page.set(true);
            self.activate(next);
        } else if beside.is_some() {
            self.layout(); // the other half gets the whole window
        }
        Some((t, i))
    }

    /// Notes a tab that is about to close, and its place in the row.
    pub fn remember(&self, t: &Tab, index: usize) {
        let url = t.address();
        if url.is_empty() || url.starts_with("oxide://newtab") {
            return;
        }
        let entry = json!({"url": url, "title": *t.title.borrow(), "index": index, "space": t.space});
        if self.private { self.closed.borrow_mut().push(entry) } else { app().remember_closed(entry) }
    }

    /// Runs `f` on the list of closed tabs that belongs to this window.
    fn with_closed<T>(&self, f: impl FnOnce(&mut Vec<Value>) -> T) -> T {
        if self.private {
            return f(&mut self.closed.borrow_mut());
        }
        let r = f(&mut app().closed.borrow_mut());
        app().save_closed();
        r
    }

    /// Closed tabs and windows for the menu, newest first.
    pub fn closed_list(&self) -> Vec<Value> {
        let show = |(i, c): (usize, &Value)| {
            let url = c["url"].as_str().unwrap_or("");
            json!({"at": i, "url": url, "title": c["title"], "host": host_of(url), "tabs": c["window"]["tabs"].is_array().then(|| spaces::count_tabs(&c["window"]))})
        };
        self.with_closed(|c| c.iter().enumerate().rev().map(show).collect())
    }
    pub fn clear_closed(&self) {
        self.with_closed(Vec::clear);
    }

    /// Brings back a closed tab or window: the one at `at`, or the last one.
    pub fn reopen(self: &Rc<Self>, at: Option<usize>) {
        let Some(c) = self.with_closed(|c| {
            let i = at.unwrap_or(c.len().wrapping_sub(1));
            (i < c.len()).then(|| c.remove(i))
        }) else { return };
        if c["window"]["tabs"].is_array() {
            if let Ok(w) = Window::open(false, Some(&c["window"])) {
                w.restore(&c["window"], false);
            }
            return;
        }
        let url = c["url"].as_str().unwrap_or("oxide://newtab/");
        let at = c["index"].as_u64().map(|i| i as usize);
        // Back to where it was, with the sign-ins it had. Without a word about its space it is from before there were any.
        let space = c["space"].as_i64().filter(|s| app().space(*s).is_some()).unwrap_or(spaces::FIRST);
        let t = if self.private || space == self.space.get() { self.insert(url, at) } else { self.shelve(space, url, at, 0) };
        *t.title.borrow_mut() = c["title"].as_str().unwrap_or("").into();
        t.go(url);
        self.focus_page.set(true);
        self.activate(t.id);
    }

    pub fn pin_tab(&self, id: u32, on: bool) {
        if let Some(t) = self.here(id) {
            t.pinned.set(on);
            // Behind the other pins, or first among the rest.
            let next = self.tabs.borrow().iter().find(|t| !t.pinned.get() && t.id != id).map_or(0, |t| t.id);
            self.place_tab(id, next, 0);
        }
    }

    fn step_tab(self: &Rc<Self>, by: isize) {
        let n = self.tabs.borrow().len() as isize;
        if let Some(i) = self.index_of(self.active.get()) {
            self.select_tab((i as isize + by).rem_euclid(n) as usize);
        }
    }

    fn select_tab(self: &Rc<Self>, i: usize) {
        let id = self.tabs.borrow().get(i).map(|t| t.id);
        if let Some(id) = id {
            self.focus_page.set(true);
            self.activate(id);
        }
    }

    /// Menus and tips name the shortcuts as the user has them.
    pub fn tell_keys(&self) {
        let m = json!({"type": "keys", "map": keys::labels(&app().settings.borrow().keys)});
        self.tell_toolbar(m.clone());
        self.overlay.send(&m);
    }

    /// Offers to name the group a tab is in, at the group's own mark in the strip.
    pub fn name_group(&self, tab: u32) {
        if let Some(t) = self.here(tab) {
            self.tell_toolbar(json!({"type": "group", "id": t.group.get()}));
        }
    }

    fn give_focus(&self, id: u32, v: &View) {
        if let Some(t) = self.tab(id) {
            t.focused.set(now_ms());
        }
        v.focus();
    }

    /// The user went into a page, which may be the other one of two.
    pub fn content_focused(self: &Rc<Self>, id: u32) {
        // The engine reports this late. If Oxide itself moved on in the meantime, it is old news.
        if id != self.active.get() && self.tab(id).is_some_and(|t| now_ms() - t.focused.get() < 400) {
            return;
        }
        self.focus_page.set(true);
        if id != self.active.get() && self.shown().contains(&id) {
            let w = self.clone();
            defer(move || {
                if w.shown().contains(&id) {
                    w.activate(id);
                }
            });
        }
        if *self.overlay.kind.borrow() == "suggest" {
            let w = self.clone();
            defer(move || w.hide_overlay());
        }
        self.tell_toolbar(json!({"type": "blur"}));
    }

    pub fn focus_address(&self) {
        if let Some(c) = &*self.chrome.borrow() {
            c.focus();
        }
        self.tell_toolbar(json!({"type": "focusAddress"}));
    }

    /// Brings the window before all others.
    pub fn front(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn focus_content(&self) {
        self.focus_page.set(true);
        if let Some(v) = self.active_tab().and_then(|t| t.view()) {
            self.give_focus(self.active.get(), &v);
        }
    }

    // ---- session

    pub fn session(&self) -> Value {
        let p = self.placement();
        let r = p.rcNormalPosition;
        let mut out = self.rows_json();
        out["rect"] = json!([r.left, r.top, r.right - r.left, r.bottom - r.top]);
        out["max"] = json!(p.showCmd == SW_SHOWMAXIMIZED.0 as u32 || p.flags.contains(WPF_RESTORETOMAXIMIZED));
        out
    }

    /// Recreates saved tabs. Only the active one is loaded; the rest wait until selected.
    /// `careful` leaves all the tabs asleep behind an empty one.
    pub fn restore(self: &Rc<Self>, saved: &Value, careful: bool) {
        self.take_rows(saved);
        if careful {
            // The same goes for the other spaces, when they come on screen.
            let others: Vec<i64> = self.shelves.borrow().iter().map(|s| s.space).collect();
            for space in others {
                let t = self.shelve(space, "oxide://newtab/", None, 0);
                self.choose_shelved(t.id);
            }
        }
        let pick = self.active_tab().filter(|_| !careful);
        match pick {
            Some(t) => {
                self.focus_page.set(true);
                let url = t.url.borrow().clone();
                t.go(&url);
                self.activate(t.id);
            }
            None => _ = self.new_tab("oxide://newtab/", Open::Front),
        }
    }

    // ---- menu popup

    /// `rect` is the button's position in the toolbar page, in CSS pixels.
    pub fn open_overlay(self: &Rc<Self>, kind: &str, rect: &Value, data: Value) {
        let (last, at) = self.overlay.closed.borrow().clone();
        // Clicking the button of an open menu first closes the menu by taking focus. Don't reopen it.
        let button = !matches!(kind, "suggest" | "install" | "page" | "edit" | "tab" | "mark" | "group" | "space");
        if last == kind && now_ms() - at < 250 && button && rect["again"] != true {
            self.tell_toolbar(json!({"type": "menuClosed"})); // the button looks pressed again
            return;
        }
        let s = self.ui();
        let mut o = POINT { x: 0, y: self.bar_top() };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut o);
        }
        let px = |k: &str| (rect[k].as_f64().unwrap_or(0.0) * s).round() as i32;
        let bottom = o.y + px("bottom");
        let top = if rect["top"].is_number() { o.y + px("top") } else { bottom };
        self.overlay.anchor.set(Anchor { left: o.x + px("left"), right: o.x + px("right"), top, bottom, end: rect["end"] == true });
        let width = rect["right"].as_f64().unwrap_or(0.0) - rect["left"].as_f64().unwrap_or(0.0);
        self.show_overlay(kind, data, width);
    }

    /// Shows another menu where the open one is.
    pub fn turn_overlay(&self, kind: &str, data: Value) {
        if !self.overlay_kind().is_empty() {
            self.show_overlay(kind, data, 0.0);
        }
    }

    fn show_overlay(&self, kind: &str, data: Value, width: f64) {
        let an = self.overlay.anchor.get();
        self.overlay.turn.set(self.overlay.turn.get() + 1);
        let work = self.work_area();
        // At the pointer a menu may open upwards; under a button that would cover the button.
        let room = f64::from((work.bottom - an.bottom).max(an.top - work.top)) / self.ui() - 2.0 * GAP;
        let was = self.overlay.kind.replace(kind.into());
        self.leave_kind(&was, kind);
        let msg = json!({"type": "open", "kind": kind, "private": self.private, "data": data, "room": room.max(120.0), "width": width});
        if self.overlay.view.borrow().is_some() {
            self.overlay.send(&msg);
        }
        *self.overlay.waiting.borrow_mut() = Some(msg);
    }

    /// A menu closes or gives way to `next`: whatever was waiting for it is let go.
    fn leave_kind(&self, was: &str, next: &str) {
        if was == "page" && next != "page" {
            if let Some(c) = self.context.borrow_mut().take() {
                defer(move || c.finish(None));
            }
        }
        if was == "zap" && next != "zap" {
            if let Some(t) = self.active_tab() {
                t.outline(POINT::default(), 0, false, |_| {});
            }
        }
    }

    /// The page asked for its context menu.
    pub fn open_page_menu(self: &Rc<Self>, ctx: Context, data: Value) {
        let (page, u, at) = (self.place_of(ctx.tab), self.ui(), ctx.at);
        let (x, y) = (f64::from(at.x + page.left) / u, f64::from(at.y + page.top - self.bar_top()) / u);
        if let Some(old) = self.context.replace(Some(ctx)) {
            old.finish(None);
        }
        self.open_overlay("page", &json!({"left": x, "right": x, "top": y, "bottom": y}), data);
    }

    /// Says something short in the address bar.
    pub fn note(&self, text: &str) {
        self.tell_toolbar(json!({"type": "note", "text": text}));
    }

    pub fn overlay_ready(&self) {
        self.tell_keys();
        // The look may have changed while the page was loading.
        self.overlay.send(&json!({"type": "look", "css": look::css(&app().settings.borrow(), "overlay")}));
        if let Some(m) = &*self.overlay.waiting.borrow() {
            self.overlay.send(m);
        }
    }

    pub fn overlay_kind(&self) -> String {
        self.overlay.kind.borrow().clone()
    }

    /// The menu has been drawn and reports its size; only now is it shown.
    pub fn size_overlay(&self, kind: &str, w: f64, h: f64) {
        if kind.is_empty() || *self.overlay.kind.borrow() != kind {
            return;
        }
        let Some(v) = self.overlay.view.borrow().clone() else { return };
        let (s, an, work) = (self.ui(), self.overlay.anchor.get(), self.work_area());
        let px = |n: f64| (n * s).round() as i32;
        let (w, h) = (((w * s).ceil() as i32).clamp(20, work.right - work.left), ((h * s).ceil() as i32).max(20));
        let below = an.bottom + px(GAP);
        // A menu at the pointer opens upwards when there is no room under it.
        let up = below + h > work.bottom && an.top - px(GAP) - h >= work.top;
        let y = if up { an.top - px(GAP) - h } else { below.min(work.bottom - 80) };
        let x = if an.end { an.right - w } else { an.left }.clamp(work.left, (work.right - w).max(work.left));
        // The window is larger than the menu, to leave room for the shadow the page draws around it.
        let (x, y, w, h) = (x - px(EDGE), y - px(GAP), w + 2 * px(EDGE), h + px(GAP) + px(FOOT));
        let first = !self.overlay.shown.replace(true);
        let quiet = kind == "suggest";
        // A menu that takes the place of suggestions has yet to get the keyboard.
        let was_quiet = self.overlay.quiet.replace(quiet);
        v.bounds(RECT { left: 0, top: 0, right: w, bottom: h });
        v.show(true);
        unsafe {
            let _ = SetWindowPos(self.overlay.hwnd, Some(HWND_TOP), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if !quiet && (first || was_quiet) {
                let _ = SetForegroundWindow(self.overlay.hwnd);
                v.focus();
            }
        }
        if first {
            self.overlay.send(&json!({"type": "shown", "up": up}));
        }
    }

    /// Closes the menu. It counts as closed at once; only its picture takes a moment to fade.
    pub fn hide_overlay(&self) {
        self.close_overlay(100.0);
    }

    fn hide_overlay_now(&self) {
        self.close_overlay(0.0);
        self.end_overlay(self.overlay.turn.get());
    }

    fn close_overlay(&self, ms: f64) {
        let kind = std::mem::take(&mut *self.overlay.kind.borrow_mut());
        *self.overlay.waiting.borrow_mut() = None;
        self.leave_kind(&kind, "");
        if kind == "install" && app().ext_win.get() == self.hwnd.0 as isize {
            app().cancel_ext();
        }
        *self.overlay.closed.borrow_mut() = (kind.clone(), now_ms());
        if !self.overlay.shown.replace(false) {
            return;
        }
        unsafe {
            let had_focus = GetForegroundWindow() == self.overlay.hwnd;
            if had_focus {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        let ms = if kind == "suggest" { 0.0 } else { ms * pace() };
        self.overlay.send(&json!({"type": "close", "now": ms == 0.0}));
        let turn = self.overlay.turn.get() + 1;
        self.overlay.turn.set(turn);
        if ms == 0.0 {
            self.end_overlay(turn);
        } else {
            let hwnd = self.hwnd;
            after(ms as u32 + 25, move || {
                if let Some(w) = app().window(hwnd) {
                    w.end_overlay(turn);
                }
            });
        }
        if kind != "suggest" {
            self.tell_toolbar(json!({"type": "menuClosed"}));
        }
    }

    fn end_overlay(&self, turn: u32) {
        if self.overlay.turn.get() == turn && !self.overlay.shown.get() {
            unsafe {
                let _ = ShowWindow(self.overlay.hwnd, SW_HIDE);
            }
            if let Some(v) = &*self.overlay.view.borrow() {
                v.show(false);
            }
        }
    }

    /// The bottom of the toolbar's buttons in CSS pixels.
    fn under_bar(&self) -> f64 {
        let (strip, bar, _) = look::rows(&app().settings.borrow());
        strip + bar - 6.0 // with the tabs at the side there is no strip
    }

    pub fn show_install(self: &Rc<Self>, mut info: Value) {
        info["job"] = json!(app().ext_job.get());
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        let mid = f64::from(r.right) / self.ui() / 2.0;
        if self.overlay_kind() == "install" {
            self.overlay.send(&json!({"type": "update", "kind": "install", "data": info}));
        } else {
            self.hide_overlay_now();
            self.open_overlay("install", &json!({"left": mid - 200.0, "right": mid + 200.0, "bottom": self.under_bar()}), info);
        }
    }

    // ---- extension popups

    /// Closes everything the engine shows in this window, which itself goes with the program.
    pub fn shut_views(&self) {
        self.closing.set(true);
        self.close_ext_popup();
        for t in self.every_tab() {
            t.end();
        }
        let views = [self.chrome.borrow_mut().take(), self.overlay.view.borrow_mut().take()];
        for v in views.into_iter().flatten() {
            let _ = unsafe { v.ctl.Close() };
        }
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    fn close_ext_popup(&self) {
        let p = self.ext_popup.borrow_mut().take();
        if let Some(p) = p {
            *self.ext_closed.borrow_mut() = (p.id, now_ms());
            // What it is downloading would lose the only page that reports on it.
            if let (Some(v), true) = (&p.view, downloads::busy(p.owner)) {
                let (v, hwnd) = (v.clone(), p.hwnd);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0); // the window it belongs to may go first
                }
                return downloads::keep(p.owner, move || unsafe {
                    let _ = v.ctl.Close();
                    let _ = DestroyWindow(hwnd);
                });
            }
            unsafe {
                if let Some(v) = p.view {
                    let _ = v.ctl.Close();
                }
                let _ = DestroyWindow(p.hwnd);
            }
        }
    }

    /// WebView2 has no toolbar for extensions, so their popup page is hosted here.
    pub fn open_ext(self: &Rc<Self>, id: &str, rect: &Value) {
        let page = app().exts.borrow().iter().find(|e| e.id == id && e.enabled).map(|e| (e.man.popup.clone(), e.man.options.clone()));
        let (popup, options) = page.unwrap_or_default();
        let Some(popup) = popup else {
            if let Some(o) = options {
                self.new_tab(&format!("chrome-extension://{id}/{o}"), Open::Front);
            }
            return;
        };
        let (last, at) = self.ext_closed.borrow().clone();
        if last == id && now_ms() - at < 250 {
            return;
        }
        self.close_ext_popup();
        let (s, u) = (self.scale(), self.ui());
        let mut o = POINT { x: (rect["right"].as_f64().unwrap_or(0.0) * u) as i32, y: self.bar_top() + ((rect["bottom"].as_f64().unwrap_or(0.0) + 4.0) * u) as i32 };
        if rect.is_null() {
            // Chosen in the extensions menu: it opens where that was.
            let an = self.overlay.anchor.get();
            o = POINT { x: an.right, y: an.bottom + (4.0 * u) as i32 };
        } else {
            let _ = unsafe { ClientToScreen(self.hwnd, &mut o) };
        }
        let Ok(hwnd) = (unsafe { new_popup(self.hwnd, false) }) else { return };
        *self.ext_popup.borrow_mut() = Some(ExtPopup { hwnd, owner: app().next_id(), id: id.into(), view: None });
        let (me, url) = (Rc::downgrade(self), format!("chrome-extension://{id}/{popup}"));
        View::create(hwnd, self.space.get(), self.private, move |r| {
            let (Some(win), Ok(v)) = (me.upgrade(), r) else { return };
            let current = win.ext_popup.borrow().as_ref().is_some_and(|p| p.hwnd == hwnd);
            if !current {
                let _ = unsafe { v.ctl.Close() };
                return;
            }
            let _ = win.wire_ext_popup(&v, hwnd, o, &url);
            v.show(false); // until there is a size; the page counts as hidden while its window is
            v.bounds(RECT { left: 0, top: 0, right: (360.0 * s) as i32, bottom: (200.0 * s) as i32 });
            if let Some(p) = &mut *win.ext_popup.borrow_mut() {
                p.view = Some(v.clone());
            }
            // The page may only load once the script below is registered.
            let (next, js) = (v.clone(), include_str!("../ui/ext-popup.js").replace("__HERE__", &win.active_page().to_string()));
            let ready = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, _| {
                next.navigate(&url);
                Ok(())
            }));
            let _ = unsafe { v.web.AddScriptToExecuteOnDocumentCreated(&h(js), &ready) };
        });
    }

    /// The address and size of the page on screen, as an extension would see them.
    fn active_page(&self) -> Value {
        let Some(t) = self.active_tab() else { return json!({}) };
        let mut r = RECT::default();
        if let Some(v) = t.view() {
            let _ = unsafe { v.ctl.Bounds(&mut r) };
        }
        let s = self.scale();
        json!({"url": *t.url.borrow(), "width": f64::from(r.right - r.left) / s, "height": f64::from(r.bottom - r.top) / s})
    }

    fn wire_ext_popup(self: &Rc<Self>, v: &View, hwnd: HWND, corner: POINT, page: &str) -> Result<()> {
        // Everything up to the path: `chrome-extension://<id>/`.
        let own = page.splitn(4, '/').take(3).collect::<Vec<_>>().join("/") + "/";
        let mine = own.clone();
        unsafe {
            let s = v.web.Settings()?;
            s.SetIsStatusBarEnabled(false)?;
            s.SetIsWebMessageEnabled(false)?;
            s.SetIsZoomControlEnabled(false)?;
            let mut token = 0;
            let me = Rc::downgrade(self);
            v.web.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let (Some(w), Some(args)) = (me.upgrade(), args) {
                    args.SetHandled(true)?;
                    let url = get_str(|p| args.Uri(p));
                    // Its own pages, the web, and an empty tab for `tabs.create` without an address.
                    if is_web(&url) || url.starts_with(&own) || url == "oxide://newtab/" {
                        defer(move || {
                            w.close_ext_popup();
                            w.new_tab(&url, Open::Front);
                        });
                    }
                }
                Ok(())
            })), &mut token)?;
            let me = Rc::downgrade(self);
            v.web.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let (Some(w), Some(args)) = (me.upgrade(), args) {
                    let url = get_str(|p| args.Uri(p));
                    if !url.starts_with(&mine) {
                        args.SetCancel(true)?;
                        if is_web(&url) {
                            defer(move || _ = w.new_tab(&url, Open::Front));
                        }
                    }
                }
                Ok(())
            })), &mut token)?;
            let (me, owner, space) = (Rc::downgrade(self), self.ext_popup.borrow().as_ref().map_or(0, |p| p.owner), self.space.get());
            v.web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(&DownloadStartingEventHandler::create(Box::new(move |_, args| match (me.upgrade(), args) {
                (Some(w), Some(args)) => downloads::start(&w, owner, space, w.private, args),
                (None, Some(args)) => args.SetCancel(true),
                _ => Ok(()),
            })), &mut token)?;
            v.web.cast::<ICoreWebView2_18>()?.add_LaunchingExternalUriScheme(&LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                match args {
                    Some(a) if !crate::rules::may_start_program(&get_str(|p| a.Uri(p))) => a.SetCancel(true),
                    _ => Ok(()),
                }
            })), &mut token)?;
            let me = Rc::downgrade(self);
            v.web.add_WindowCloseRequested(&WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                if let Some(w) = me.upgrade() {
                    defer(move || w.close_ext_popup());
                }
                Ok(())
            })), &mut token)?;
            let me = Rc::downgrade(self);
            v.web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                // Popups often build their content with script, so measure a few times.
                for ms in [0, 80, 250, 600, 1200, 2500] {
                    let me = me.clone();
                    after(ms, move || {
                        if let Some(w) = me.upgrade() {
                            w.fit_ext_popup(hwnd, corner);
                        }
                    });
                }
                Ok(())
            })), &mut token)
        }
    }

    fn fit_ext_popup(self: &Rc<Self>, hwnd: HWND, corner: POINT) {
        let v = self.ext_popup.borrow().as_ref().filter(|p| p.hwnd == hwnd).and_then(|p| p.view.clone());
        let Some(v) = v else { return };
        let me = Rc::downgrade(self);
        const MEASURE: &str = "(()=>{const d=document.documentElement,b=document.body;if(!b)return[0,0];const o=d.style.width;\
            d.style.width='max-content';const w=Math.min(800,Math.max(d.getBoundingClientRect().width,b.getBoundingClientRect().width));d.style.width=o;\
            const h=Math.max(d.getBoundingClientRect().height,b.getBoundingClientRect().height+b.offsetTop,\
            document.compatMode==='CSS1Compat'&&getComputedStyle(b).overflowY==='visible'?b.scrollHeight+b.offsetTop:0);return[Math.ceil(w),Math.ceil(h)]})()";
        v.clone().eval(MEASURE, move |out| {
            let Some(win) = me.upgrade() else { return };
            if !win.ext_popup.borrow().as_ref().is_some_and(|p| p.hwnd == hwnd) {
                return;
            }
            let [w, h]: [f64; 2] = serde_json::from_str(&out).unwrap_or([0.0, 0.0]);
            if w < 1.0 || h < 1.0 {
                return;
            }
            let (s, work) = (win.scale(), win.work_area());
            // The same limits Chrome uses.
            let (w, h) = ((w.clamp(25.0, 800.0) * s).ceil() as i32, (h.clamp(25.0, 600.0) * s).ceil() as i32);
            v.bounds(RECT { left: 0, top: 0, right: w, bottom: h });
            unsafe {
                let first = !IsWindowVisible(hwnd).as_bool();
                let x = (corner.x - w).clamp(work.left, (work.right - w).max(work.left));
                let _ = SetWindowPos(hwnd, Some(HWND_TOP), x, corner.y, w, h, SWP_SHOWWINDOW | SWP_NOACTIVATE);
                if first {
                    v.show(true);
                    let _ = SetForegroundWindow(hwnd);
                    v.focus();
                }
            }
        });
    }

    // ---- commands shared by shortcuts and menus

    pub fn command(self: &Rc<Self>, cmd: &str) {
        if self.closing.get() {
            return;
        }
        let tab = self.active_tab();
        let view = tab.as_ref().and_then(|t| t.view());
        // The zoom buttons sit inside the menu, which should stay open while they are used.
        if self.overlay_kind() != "install" && !(cmd.starts_with("zoom.") && self.overlay_kind() == "menu") {
            self.hide_overlay();
        }
        let open = |url: &str| {
            // Reuse the page if it is already open in this window.
            let found = self.tabs.borrow().iter().find(|t| t.url.borrow().starts_with(url)).map(|t| t.id);
            match found {
                Some(id) => {
                    self.focus_page.set(true);
                    self.activate(id);
                }
                None => _ = self.new_tab(url, Open::Front),
            }
        };
        match cmd {
            "tab.new" => _ = self.new_tab("oxide://newtab/", Open::Front),
            "tab.reopen" => self.reopen(None),
            "tabs.search" => self.tell_toolbar(json!({"type": "menu", "kind": "tabs", "at": "#alltabs"})),
            "tab.close" => self.close_tab(self.active.get()),
            "tab.next" => self.step_tab(1),
            "tab.prev" => self.step_tab(-1),
            "tab.last" => self.select_tab(self.tabs.borrow().len() - 1),
            "space.next" => self.step_space(1),
            "space.prev" => self.step_space(-1),
            "win.new" | "win.private" => {
                if let Ok(w) = self.open_beside_this(cmd == "win.private", None) {
                    w.new_tab("oxide://newtab/", Open::Front);
                }
            }
            "split.toggle" | "split.swap" | "split.other" => self.split_command(cmd),
            "tabs.side" => {
                let side = app().settings.borrow().tabs_place == "side";
                app().update_settings(&json!({"tabs_place": if side { "top" } else { "side" }}));
            }
            "tabs.small" => {
                let small = app().settings.borrow().side_small;
                app().update_settings(&json!({"side_small": !small}));
            }
            "group.new" => {
                let id = self.active.get();
                match tab.map(|t| t.group.get()) {
                    Some(0) => {
                        self.group_tab(id, Some(0));
                        self.name_group(id);
                    }
                    _ => self.group_tab(id, None),
                }
            }
            "tab.mute" => {
                if let Some(t) = tab {
                    t.set_muted(!t.muted.get());
                }
            }
            "tab.louder" | "tab.quieter" => {
                if let Some(t) = tab {
                    let to = if cmd == "tab.louder" { t.volume.get() + 10 } else { t.volume.get().saturating_sub(10) };
                    t.set_volume(to);
                    self.note(&format!("Volume of this tab: {}%", t.volume.get()));
                }
            }
            "win.close" => self.close(),
            "win.min" => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            "win.max" => unsafe {
                let _ = ShowWindow(self.hwnd, if self.maximized() { SW_RESTORE } else { SW_MAXIMIZE });
            },
            "win.fullscreen" => self.set_fullscreen(self.fullscreen.get().is_none()),
            "focus.address" => {
                self.set_fullscreen(false);
                self.focus_address();
            }
            "bookmark.toggle" => self.tell_toolbar(json!({"type": "bookmark"})),
            "bookmark.bar" => {
                let on = app().settings.borrow().bookmarks_show == "always";
                app().update_settings(&json!({"bookmarks_show": if on { "never" } else { "always" }}));
            }
            "open.bookmarks" => open("oxide://bookmarks/"),
            "open.history" => open("oxide://history/"),
            "open.downloads" => open("oxide://downloads/"),
            "open.extensions" => open("oxide://extensions/"),
            "open.settings" => open("oxide://settings/"),
            "open.clear" => _ = self.new_tab("oxide://settings/#clear", Open::Front),
            "nav.home" => {
                let home = app().settings.borrow().home.clone();
                if let Some(t) = tab {
                    t.go(&home);
                }
            }
            _ => {
                if let Some(i) = cmd.strip_prefix("tab.").and_then(|n| n.parse::<usize>().ok()) {
                    self.select_tab(i - 1);
                } else if let (Some(t), Some(v)) = (tab, view) {
                    if let Err(e) = self.page_command(cmd, &t, &v) {
                        eprintln!("{cmd}: {e}");
                    }
                }
            }
        }
    }

    fn page_command(self: &Rc<Self>, cmd: &str, t: &Rc<Tab>, v: &View) -> Result<()> {
        const STEPS: [f64; 15] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0, 5.0];
        unsafe {
            let zoom = t.zoom.get();
            match cmd {
                "nav.back" => v.web.GoBack(),
                "nav.forward" => v.web.GoForward(),
                "nav.reload" => v.web.Reload(),
                "nav.stop" => v.web.Stop(),
                "zoom.in" => t.set_zoom(STEPS.iter().copied().find(|s| *s > zoom + 0.01).unwrap_or(5.0)),
                "zoom.out" => t.set_zoom(STEPS.iter().rev().copied().find(|s| *s < zoom - 0.01).unwrap_or(0.25)),
                "zoom.reset" => t.set_zoom(f64::from(app().settings.borrow().zoom) / 100.0),
                "page.devtools" => v.web.OpenDevToolsWindow(),
                "page.tasks" => v.web.cast::<ICoreWebView2_6>()?.OpenTaskManagerWindow(),
                "page.shot" | "page.shotfull" => {
                    t.screenshot(cmd == "page.shotfull");
                    Ok(())
                }
                "page.pip" => {
                    t.pop_out();
                    Ok(())
                }
                "page.read" => {
                    t.read();
                    Ok(())
                }
                "page.save" => {
                    downloads::save_page(self, t);
                    Ok(())
                }
                "page.print" => v.web.cast::<ICoreWebView2_16>()?.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER),
                "page.find" => {
                    self.focus_content();
                    let o = app().env.cast::<ICoreWebView2Environment15>()?.CreateFindOptions()?;
                    let f = v.web.cast::<ICoreWebView2_28>()?.Find()?;
                    f.Start(&o, &FindStartCompletedHandler::create(Box::new(|_| Ok(()))))
                }
                _ => Ok(()),
            }
        }
    }

    // ---- closing

    pub fn close(self: &Rc<Self>) {
        let a = app();
        if self.closing.get() {
            return;
        }
        let last = a.windows.borrow().len() == 1;
        let last_private = self.private && a.windows.borrow().iter().filter(|w| w.private).count() == 1;
        let running = a.downloads.borrow().iter().any(|d| (last || last_private && d.private) && d.unfinished());
        let unchecked = last && downloads::private_scans(); // the scan of any other goes on at the next start
        if running || unchecked {
            let text = match (running, last) {
                (true, true) => w!("A download is not finished. Close Oxide and cancel it?"),
                (true, false) => w!("A private download is not finished. Close this window and cancel it?"),
                _ => w!("A private download is still being checked for viruses. Close Oxide anyway?"),
            };
            let r = unsafe { MessageBoxW(Some(self.hwnd), text, w!("Oxide"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) };
            if r != IDYES {
                return;
            }
        }
        self.closing.set(true);
        self.close_ext_popup();
        self.hide_overlay_now();
        // The last normal window is what comes back next time, so save while it still exists.
        let only_normal = !self.private && a.windows.borrow().iter().filter(|w| !w.private).count() == 1;
        if only_normal {
            a.save_session();
            a.session_kept.set(false); // if a private window stays, the next normal one must not overwrite it
        }
        a.windows.borrow_mut().retain(|w| w.hwnd != self.hwnd);
        if !only_normal && !self.private {
            a.save_session();
            let s = self.session();
            if crate::app::has_pages(&s) {
                a.remember_closed(json!({"window": s}));
            }
        }
        unsafe {
            // Gone at once; taking the pages apart may take a moment longer.
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        let all = self.every_tab();
        self.tabs.borrow_mut().clear();
        self.shelves.borrow_mut().clear();
        for t in all {
            t.close();
        }
        if last_private {
            a.end_private();
        }
        if last {
            for d in a.downloads.borrow().iter() {
                d.cancel();
            }
            crate::downloads::end_kept(true);
        }
        unsafe {
            let views = [self.overlay.view.borrow_mut().take(), self.chrome.borrow_mut().take()];
            for v in views.into_iter().flatten() {
                let _ = v.ctl.Close();
            }
            let _ = DestroyWindow(self.overlay.hwnd);
            let _ = DestroyWindow(self.hwnd);
            if last {
                PostQuitMessage(0);
            }
        }
    }
}

/// The whole engine process died. Everything on screen lived in it, so start again with the same tabs.
pub fn engine_lost() {
    thread_local!(static SEEN: Cell<bool> = const { Cell::new(false) });
    if SEEN.replace(true) {
        return; // every tab reports it
    }
    if crate::update::on_trial() {
        return unsafe { PostQuitMessage(1) };
    }
    let a = app();
    a.save_session();
    for w in a.all_windows() {
        unsafe {
            let _ = ShowWindow(w.hwnd, SW_HIDE);
        }
    }
    let last: i64 = a.store.get("engine_lost").and_then(|v| v.parse().ok()).unwrap_or(0);
    a.store.set("engine_lost", &now_ms().to_string());
    // Twice in a minute means starting again does not help.
    let again = now_ms() - last > 60_000 && a.start_again("--after-crash");
    if !again {
        a.store.set("careful_start", "1");
    }
    unsafe {
        if !again {
            let text = w!("The browser engine keeps stopping. Your tabs are saved. Next time they will be there again, but none of them loads until you choose it, in case one of them is the cause.\n\nPrograms that draw over other windows, such as RivaTuner Statistics Server, can cause this. Try closing them, or excluding msedgewebview2.exe in their settings.");
            MessageBoxW(None, text, w!("Oxide"), MB_OK | MB_ICONERROR);
        }
        PostQuitMessage(1);
    }
}

fn monitor(h: HWND) -> MONITORINFO {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
    }
    m
}

/// The windows directly inside another one, topmost first.
fn children(h: HWND) -> Vec<HWND> {
    let mut out = vec![];
    let mut next = unsafe { GetWindow(h, GW_CHILD) };
    while let Ok(c) = next {
        out.push(c);
        next = unsafe { GetWindow(c, GW_HWNDNEXT) };
    }
    out
}

/// Whether a saved position still has its title bar on a connected monitor.
fn on_screen(x: i32, y: i32, w: i32, h: i32) -> bool {
    let bar = RECT { left: x + 40, top: y, right: x + w - 40, bottom: y + 40 };
    w >= 300 && h >= 200 && unsafe { !MonitorFromRect(&bar, MONITOR_DEFAULTTONULL).is_invalid() }
}

fn frame(h: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(h);
        windows::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + windows::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let win = || try_app().and_then(|a| a.window(h));
    unsafe {
        match msg {
            WM_NCCALCSIZE if wp.0 != 0 => {
                if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0 {
                    return LRESULT(0); // full screen: no frame at all
                }
                // Keep the side and bottom borders, drop the title bar: the toolbar replaces it.
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let top = p.rgrc[0].top;
                let r = DefWindowProcW(h, msg, wp, lp);
                p.rgrc[0].top = top + if IsZoomed(h).as_bool() { frame(h) } else { 0 };
                return r;
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(h, msg, wp, lp);
                if r.0 == HTCLIENT as isize {
                    let mut w = RECT::default();
                    let _ = GetWindowRect(h, &mut w);
                    let (x, y) = ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32);
                    let f = frame(h);
                    if !IsZoomed(h).as_bool() && y < w.top + f {
                        let hit = if x < w.left + f * 2 { HTTOPLEFT } else if x > w.right - f * 2 { HTTOPRIGHT } else { HTTOP };
                        return LRESULT(hit as isize);
                    }
                }
                return r;
            }
            WM_ERASEBKGND => {
                if let Some(w) = win() {
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    let fill = |r: RECT, c: COLORREF| {
                        let b = CreateSolidBrush(c);
                        FillRect(HDC(wp.0 as *mut _), &r, b);
                        let _ = DeleteObject(b.into());
                    };
                    fill(r, w.color.get());
                    if w.shown().len() == 1 {
                        fill(w.page_rect(), w.surface_color()); // seen while a page has not painted anything yet
                    }
                    return LRESULT(1);
                }
            }
            WM_SIZE => {
                if let Some(w) = win() {
                    let min = wp.0 as u32 == SIZE_MINIMIZED;
                    if !min {
                        w.layout();
                    }
                    // A minimized page stops drawing but keeps playing sound.
                    w.show_views();
                    if w.overlay_kind() != "install" {
                        w.hide_overlay_now();
                    }
                    w.sync();
                    app().session_changed();
                }
            }
            WM_MOVE => {
                if let Some(w) = win() {
                    let toolbar = w.chrome.borrow().clone();
                    for v in w.shown().into_iter().filter_map(|id| w.tab(id)?.view()).chain(toolbar) {
                        let _ = v.ctl.NotifyParentWindowPositionChanged();
                    }
                    if w.overlay_kind() != "install" {
                        w.hide_overlay_now();
                    }
                    app().session_changed();
                }
            }
            WM_GETMINMAXINFO => {
                let m = &mut *(lp.0 as *mut MINMAXINFO);
                let s = GetDpiForWindow(h).max(96) as i32;
                let ui = try_app().map_or(100, |a| a.settings.borrow().ui_size as i32);
                m.ptMinTrackSize = POINT { x: 500 * s / 96 * ui / 100, y: 320 * s / 96 };
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                if let Some(w) = win() {
                    w.layout();
                }
                return LRESULT(0);
            }
            WM_SETFOCUS => {
                if let Some(w) = win() {
                    if w.focus_page.get() {
                        w.focus_content();
                    } else if let Some(c) = &*w.chrome.borrow() {
                        c.focus();
                    }
                    return LRESULT(0);
                }
            }
            WM_CLOSE => {
                if let Some(w) = win() {
                    w.close();
                }
                return LRESULT(0);
            }
            WM_ENDSESSION if wp.0 != 0 => {
                if let Some(a) = try_app() {
                    a.save_session();
                    crate::update::last_try(false);
                }
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

extern "system" fn popup_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_ACTIVATE && (wp.0 & 0xffff) as u32 == WA_INACTIVE {
        // Clicking anywhere else dismisses a menu. Closing here directly would re-enter WebView2.
        defer(move || {
            for w in app().all_windows() {
                if w.overlay.hwnd == h && w.overlay_kind() != "install" {
                    w.hide_overlay();
                }
                if w.ext_popup.borrow().as_ref().is_some_and(|p| p.hwnd == h) {
                    w.close_ext_popup();
                }
            }
        });
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}
