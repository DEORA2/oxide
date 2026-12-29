//! Carrying a tab out of its strip: into a window of its own where it is let go, or into the strip of another window.
//! The page keeps running all the while.

use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{after, app};
use crate::notice;
use crate::tab::Tab;
use crate::window::Window;

/// The window a tab belongs to, which is another one after the tab was carried there.
pub struct Home(RefCell<Weak<Window>>);
impl Home {
    pub fn new(win: &Rc<Window>) -> Self {
        Home(RefCell::new(Rc::downgrade(win)))
    }
    pub fn upgrade(&self) -> Option<Rc<Window>> {
        self.0.borrow().upgrade()
    }
}

/// What letting go would do.
enum Goal {
    /// The strip of this other window.
    Into(Rc<Window>),
    /// A window of its own.
    Out,
}

thread_local! {
    /// The words at the pointer, as long as a tab is being carried.
    static LABEL: Cell<Option<isize>> = const { Cell::new(None) };
}

/// This close to the upper edge of a screen a window is let go to fill it, as Windows does it.
const EDGE: i32 = 4;

fn screen_at(at: POINT) -> (RECT, f64) {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut x, mut y) = (96, 96);
    unsafe {
        let which = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(which, &mut m);
        let _ = GetDpiForMonitor(which, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    (m.rcWork, f64::from(x.max(96)) / 96.0)
}

/// Where a window of this size goes so that the pointer is still on its tab, and all of it is on that screen.
fn place(at: POINT, grip: (i32, i32), size: (i32, i32), work: RECT) -> RECT {
    let (w, h) = (size.0.min(work.right - work.left), size.1.min(work.bottom - work.top));
    let x = (at.x - grip.0).clamp(work.left, work.right - w);
    let y = (at.y - grip.1).clamp(work.top, work.bottom - h);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn hide_label() {
    if let Some(h) = LABEL.take() {
        let _ = unsafe { DestroyWindow(HWND(h as *mut _)) };
    }
}

/// Esc calls it off, wherever the keyboard is. The words also go when no button is held any more, because a toolbar
/// that stops working meanwhile never says that the tab was let go.
fn watch(label: isize, win: Weak<Window>, turn: u32) {
    let state = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(k.0)) };
    if turn == 0 {
        state(VK_ESCAPE); // forgets that it was pressed before
    }
    after(50, move || {
        if LABEL.get() != Some(label) {
            return;
        }
        let Some(w) = win.upgrade().filter(|w| app().window(w.hwnd).is_some()) else { return hide_label() };
        if state(VK_ESCAPE) != 0 {
            hide_label();
            w.tell_toolbar(json!({"type": "calloff"}));
        } else if turn > 20 && state(VK_LBUTTON) >= 0 && state(VK_RBUTTON) >= 0 {
            hide_label();
        } else {
            watch(label, win, turn + 1);
        }
    });
}

/// Runs `f` once the page of a tab exists, if it is just being made. Until then it hangs on the window it was begun in.
fn when_made(win: &Rc<Window>, id: u32, tries: u32, f: Box<dyn FnOnce(&Rc<Window>)>) {
    if tries == 0 || !win.here(id).is_some_and(|t| t.being_made()) {
        return f(win);
    }
    let me = Rc::downgrade(win);
    after(30, move || {
        if let Some(w) = me.upgrade() {
            when_made(&w, id, tries - 1, f);
        }
    });
}

impl Window {
    fn goal(&self, at: POINT) -> Goal {
        let under = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) };
        match app().all_windows().into_iter().find(|w| w.hwnd == under) {
            Some(w) if w.hwnd != self.hwnd && w.private == self.private && w.on_strip(at) => Goal::Into(w),
            _ => Goal::Out,
        }
    }

    /// A tab is being carried and is at this place of the toolbar, which may lie outside the window.
    pub fn carry(self: &Rc<Self>, id: u32, x: f64, y: f64) {
        let Some(t) = self.here(id) else { return hide_label() };
        let at = self.from_toolbar(x, y);
        let title: String = t.shown_as().1.chars().take(40).collect();
        let what = match self.goal(at) {
            Goal::Into(_) => "Move to this window",
            Goal::Out if self.every_tab().len() == 1 => "Move this window here",
            Goal::Out => "Open in a new window",
        };
        let text = if title.is_empty() { what.to_string() } else { format!("{what}: {title}") };
        let label = LABEL.get().or_else(|| {
            let new = notice::new_label(self.hwnd)?.0 as isize;
            LABEL.set(Some(new));
            watch(new, Rc::downgrade(self), 0);
            Some(new)
        });
        if let Some(l) = label {
            notice::put_label(HWND(l as *mut _), &text, at, screen_at(at));
        }
    }
    /// It is back in the strip.
    pub fn carry_ends(&self) {
        hide_label();
    }

    /// The tab was let go. `grip` is where it was held, from the corner of the toolbar.
    pub fn let_go(self: &Rc<Self>, id: u32, (x, y): (f64, f64), grip: (f64, f64)) {
        hide_label();
        let at = self.from_toolbar(x, y);
        when_made(self, id, 100, Box::new(move |w| w.put_down(id, at, grip)));
    }

    fn put_down(self: &Rc<Self>, id: u32, at: POINT, grip: (f64, f64)) {
        let only = self.every_tab().len() == 1;
        if self.here(id).is_none() {
            return;
        }
        if let Goal::Into(w) = self.goal(at) {
            self.hand_over(id, &w);
            w.tell_landed(id, at);
            if only {
                self.close();
            }
            return;
        }
        let (work, scale) = screen_at(at);
        let max = at.y <= work.top + EDGE;
        let normal = self.normal_rect();
        let ratio = scale / self.scale();
        let px = |n: i32| (f64::from(n) * ratio).round() as i32;
        let grip = ((grip.0 * self.ui() * ratio) as i32, (grip.1 * self.ui() * ratio) as i32);
        let to = place(at, grip, (px(normal.right - normal.left), px(normal.bottom - normal.top)), work);
        if only {
            return self.move_to(to, max); // it takes its window along
        }
        self.into_new_window(id, to, max);
    }

    /// The same from the menu of the tab: a window a little below this one.
    pub fn tab_to_window(self: &Rc<Self>, id: u32) {
        if self.every_tab().len() > 1 && self.here(id).is_some() {
            let (r, step) = (self.normal_rect(), (36.0 * self.scale()) as i32);
            let at = POINT { x: r.left + step, y: r.top + step };
            let to = place(at, (0, 0), (r.right - r.left, r.bottom - r.top), screen_at(at).0);
            when_made(self, id, 100, Box::new(move |w| w.into_new_window(id, to, false)));
        }
    }

    fn into_new_window(self: &Rc<Self>, id: u32, to: RECT, max: bool) {
        let rect = [to.left, to.top, to.right - to.left, to.bottom - to.top];
        match self.open_beside_this(self.private, Some(&json!({"rect": rect, "max": max}))) {
            Ok(w) => {
                let r = w.normal_rect();
                if !max || (r.right - r.left, r.bottom - r.top) != (rect[2], rect[3]) {
                    w.move_to(to, max); // on a screen with another scale Windows has resized it
                }
                self.hand_over(id, &w);
            }
            Err(e) => eprintln!("window for a tab: {e}"),
        }
    }

    /// Gives a tab to another window, with its page as it is.
    fn hand_over(self: &Rc<Self>, id: u32, to: &Rc<Window>) {
        let Some((t, _)) = self.pull(id) else { return };
        to.take(&t);
        if self.tabs.borrow().is_empty() {
            // It was the last one of the space on screen. Another space has tabs here, or the window goes.
            if let Some(space) = self.last_shelf() {
                self.go_space(space);
            }
        }
        self.sync();
        to.front();
        to.focus_content();
        app().session_changed();
    }

    /// Takes in a tab that another window has let go of.
    fn take(self: &Rc<Self>, t: &Rc<Tab>) {
        *t.win.0.borrow_mut() = Rc::downgrade(self);
        t.opener.set(0);
        t.group.set(0);
        if let Some(v) = t.view() {
            v.move_to(self.hwnd);
        }
        if t.space == self.space.get() {
            let mut tabs = self.tabs.borrow_mut();
            let at = if t.pinned.get() { tabs.iter().filter(|t| t.pinned.get()).count() } else { tabs.len() };
            tabs.insert(at, t.clone());
            drop(tabs);
            self.settle(t.id);
        } else {
            self.put_on_shelf(t, t.pinned.get().then_some(0)); // the first place after the other pinned ones
        }
        self.focus_page.set(true);
        self.activate(t.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_whole_on_the_screen_where_the_tab_was_let_go() {
        let of = |r: RECT| (r.left, r.top, r.right, r.bottom);
        let second = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };
        assert_eq!(of(place(POINT { x: 2500, y: 300 }, (60, 20), (1200, 700), second)), (2440, 280, 3640, 980));
        // Near an edge it moves in, also on a screen left of the first one, where places are below zero.
        assert_eq!(of(place(POINT { x: 3830, y: 1030 }, (60, 20), (1200, 700), second)), (2640, 340, 3840, 1040));
        assert_eq!(of(place(POINT { x: -1919, y: -190 }, (60, 20), (1200, 700), RECT { left: -1920, top: -200, right: 0, bottom: 840 })), (-1920, -200, -720, 500));
        // Larger than the screen it shrinks to it.
        assert_eq!(of(place(POINT { x: 2500, y: 300 }, (60, 20), (3000, 2000), second)), (1920, 0, 3840, 1040));
    }
}
