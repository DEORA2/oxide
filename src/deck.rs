//! How a window arranges its tabs beyond a plain row: groups, two pages side by side, and the strip at the side.

use serde_json::{Value, json};
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use crate::app::{app, try_app};
use crate::tab::Tab;
use crate::window::{Open, Window};

/// Tabs that belong together. They always stand next to each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub color: String,
    /// Folded up: only the tab on screen still shows.
    pub shut: bool,
}
/// The first one is what a value from a page falls back to.
pub const COLORS: &[&str] = &["blue", "orange", "green", "red", "purple", "teal", "pink", "yellow", "grey"];

/// Two tabs shown side by side whenever one of them is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub left: u32,
    pub right: u32,
    /// The left one's part of the width.
    pub share: f64,
}
impl Pair {
    pub fn has(&self, id: u32) -> bool {
        self.left == id || self.right == id
    }
    pub fn other(&self, id: u32) -> u32 {
        if self.left == id { self.right } else { self.left }
    }
}

/// Between two pages, in CSS pixels.
pub const SEAM: f64 = 6.0;
/// The line over the page that has the keyboard.
pub const LINE: f64 = 2.0;
/// Limits for the strip at the side, in CSS pixels, and its width when only icons show.
pub const SIDE: std::ops::RangeInclusive<f64> = 140.0..=480.0;
pub const SIDE_SMALL: f64 = 48.0;

const SEAMS: PCWSTR = w!("OxideSeam");
const GLASS: PCWSTR = w!("OxideGlass");

/// Which group the tab at `at` belongs to, given the groups in their order. A tab between two of a group is part of it,
/// and one that lost touch with its group leaves it.
pub fn group_at(groups: &[u32], at: usize) -> u32 {
    let own = groups[at];
    let (l, r) = (at.checked_sub(1).map_or(0, |i| groups[i]), groups.get(at + 1).copied().unwrap_or(0));
    if l != 0 && l == r {
        return l;
    }
    let others = groups.iter().enumerate().any(|(i, g)| i != at && *g == own);
    if own != 0 && others && l != own && r != own { 0 } else { own }
}

/// The tab to show when `gone`, which stood at `i`, has closed: the one it was opened from, a neighbour in its group,
/// so that work in a group stays there, or the next one.
pub fn next_to(tabs: &[Rc<Tab>], gone: &Tab, i: usize) -> Option<u32> {
    let near = || [Some(i), i.checked_sub(1)].into_iter().flatten().filter_map(|n| tabs.get(n)).find(|o| gone.group.get() != 0 && o.group.get() == gone.group.get());
    let next = || tabs.get(i).or(tabs.last());
    tabs.iter().find(|o| o.id == gone.opener.get()).or_else(near).or_else(next).map(|t| t.id)
}

/// Puts things right after tabs came, went or moved: `id` joins or leaves the group around it, and groups without tabs
/// are gone.
pub fn settle(tabs: &[Rc<Tab>], groups: &mut Vec<Group>, id: u32) {
    if let Some(at) = tabs.iter().position(|t| t.id == id) {
        let t = &tabs[at];
        let of: Vec<u32> = tabs.iter().map(|t| t.group.get()).collect();
        let g = if t.pinned.get() { 0 } else { group_at(&of, at) };
        // Its group may have ended while the tab was on its way.
        t.group.set(if groups.iter().any(|x| x.id == g) { g } else { 0 });
    }
    groups.retain(|g| tabs.iter().any(|t| t.group.get() == g.id));
}

pub fn register() -> bool {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return false };
        let class = WNDCLASSW { style: CS_DBLCLKS, lpszClassName: SEAMS, lpfnWndProc: Some(seam_proc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_SIZEWE).unwrap_or_default(), ..Default::default() };
        let glass = WNDCLASSW { lpszClassName: GLASS, lpfnWndProc: Some(glass_proc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class) != 0 && RegisterClassW(&glass) != 0
    }
}
/// A thin native window over the edge between two views, which can be dragged.
pub fn new_seam(owner: HWND) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        CreateWindowExW(WINDOW_EX_STYLE(0), SEAMS, w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0, Some(owner), None, Some(inst), None)
    }
}
/// A window that cannot be seen but takes the clicks. It lies over a page that is only still there because the next one
/// is not painted yet: the second click of a double click must not open its link again.
pub fn new_glass(owner: HWND) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let h = CreateWindowExW(WS_EX_LAYERED, GLASS, w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0, Some(owner), None, Some(inst), None)?;
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
        Ok(h)
    }
}
extern "system" fn glass_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}
pub fn put_seam(h: HWND, r: Option<RECT>) {
    unsafe {
        match r {
            Some(r) => _ = SetWindowPos(h, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW),
            None => _ = ShowWindow(h, SW_HIDE),
        }
    }
}

extern "system" fn seam_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let win = || try_app().and_then(|a| a.window(GetParent(h).unwrap_or_default()));
        match msg {
            WM_LBUTTONDOWN => {
                SetCapture(h);
                return LRESULT(0);
            }
            WM_MOUSEMOVE if GetCapture() == h => {
                if let Some(w) = win() {
                    let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: 0 };
                    let _ = MapWindowPoints(Some(h), Some(w.hwnd), std::slice::from_mut(&mut p));
                    w.drag_seam(h, p.x);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP if GetCapture() == h => {
                let _ = ReleaseCapture();
                if let Some(w) = win() {
                    w.drop_seam(h);
                }
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                if let Some(w) = win() {
                    w.reset_seam(h);
                }
                return LRESULT(0);
            }
            WM_ERASEBKGND => {
                if let Some(w) = win() {
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    let b = CreateSolidBrush(w.seam_color(h));
                    FillRect(HDC(wp.0 as *mut _), &r, b);
                    let _ = DeleteObject(b.into());
                    return LRESULT(1);
                }
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

impl Window {
    // ---- groups

    pub fn groups_json(&self) -> Vec<Value> {
        self.groups.borrow().iter().map(|g| json!({"id": g.id, "name": g.name, "color": g.color, "shut": g.shut})).collect()
    }

    pub fn settle(&self, id: u32) {
        settle(&self.tabs.borrow(), &mut self.groups.borrow_mut(), id);
    }

    /// Moves a tab into a group, a new one if `to` is 0, or out of its group if `to` is None.
    pub fn group_tab(&self, id: u32, to: Option<u32>) {
        let Some(t) = self.here(id) else { return };
        if t.pinned.get() {
            t.pinned.set(false);
        }
        let was = t.group.get();
        match to {
            Some(0) => {
                let used: Vec<String> = self.groups.borrow().iter().map(|g| g.color.clone()).collect();
                let color = COLORS.iter().find(|c| !used.iter().any(|u| u == *c)).unwrap_or(&COLORS[0]);
                let g = Group { id: app().next_id(), name: String::new(), color: color.to_string(), shut: false };
                // Out of the middle of its old group it moves behind that.
                self.behind(id, was);
                t.group.set(g.id);
                self.groups.borrow_mut().push(g);
            }
            Some(g) if self.groups.borrow().iter().any(|x| x.id == g) => {
                self.behind(id, g);
                t.group.set(g);
            }
            Some(_) => return,
            None => {
                self.behind(id, was);
                t.group.set(0);
            }
        }
        self.settle(id);
        self.sync();
        app().session_changed();
    }
    /// Places a tab right after the last one of a group.
    fn behind(&self, id: u32, group: u32) {
        let mut tabs = self.tabs.borrow_mut();
        let Some(i) = tabs.iter().position(|t| t.id == id) else { return };
        let t = tabs.remove(i);
        let pins = tabs.iter().filter(|t| t.pinned.get()).count();
        let to = if group == 0 { i.max(pins) } else { tabs.iter().rposition(|t| t.group.get() == group).map_or(i.max(pins), |n| n + 1) };
        tabs.insert(to, t);
    }

    /// Moves a tab before another one, or to the end if `before` is 0, into the group it was dropped in.
    pub fn place_tab(&self, id: u32, before: u32, group: u32) {
        {
            let mut tabs = self.tabs.borrow_mut();
            let Some(i) = tabs.iter().position(|t| t.id == id) else { return };
            let t = tabs.remove(i);
            // Pinned tabs stay together at the start.
            let pins = tabs.iter().filter(|t| t.pinned.get()).count();
            let to = tabs.iter().position(|t| t.id == before).unwrap_or(tabs.len());
            let to = if t.pinned.get() { to.min(pins) } else { to.max(pins) };
            t.group.set(if self.groups.borrow().iter().any(|g| g.id == group) { group } else { 0 });
            tabs.insert(to, t);
        }
        self.settle(id);
        self.sync();
        app().session_changed();
    }

    /// Moves a whole group before a tab, or to the end. Never into another group.
    pub fn place_group(&self, group: u32, before: u32) {
        let mut tabs = self.tabs.borrow_mut();
        let mine: Vec<Rc<Tab>> = tabs.extract_if(.., |t| t.group.get() == group).collect();
        if mine.is_empty() {
            return;
        }
        let pins = tabs.iter().filter(|t| t.pinned.get()).count();
        let mut to = tabs.iter().position(|t| t.id == before).unwrap_or(tabs.len()).max(pins);
        while to > 0 && to < tabs.len() && tabs[to].group.get() != 0 && tabs[to].group.get() == tabs[to - 1].group.get() {
            to += 1;
        }
        tabs.splice(to..to, mine);
        drop(tabs);
        self.sync();
        app().session_changed();
    }

    pub fn edit_group(&self, id: u32, a: &Value) {
        if let Some(g) = self.groups.borrow_mut().iter_mut().find(|g| g.id == id) {
            if let Some(n) = a["name"].as_str() {
                g.name = n.trim().chars().take(40).collect();
            }
            if let Some(c) = a["color"].as_str().filter(|c| COLORS.contains(c)) {
                g.color = c.into();
            }
            if let Some(s) = a["shut"].as_bool() {
                g.shut = s;
            }
        }
        self.sync();
        app().session_changed();
    }

    pub fn group_tabs(&self, group: u32) -> Vec<u32> {
        self.tabs.borrow().iter().filter(|t| group != 0 && t.group.get() == group).map(|t| t.id).collect()
    }

    pub fn end_group(self: &Rc<Self>, group: u32, close: bool) {
        let mut ids = self.group_tabs(group);
        if close {
            ids.sort_by_key(|id| *id == self.active.get()); // last, or each of the others would be woken in turn
            // A window without tabs closes, but this was not about the window.
            if ids.len() == self.tabs.borrow().len() {
                self.new_tab("oxide://newtab/", Open::Front);
            }
            for id in ids {
                self.close_tab(id);
            }
        } else {
            for t in self.tabs.borrow().iter().filter(|t| t.group.get() == group) {
                t.group.set(0);
            }
            self.groups.borrow_mut().retain(|g| g.id != group);
        }
        self.sync();
        app().session_changed();
    }

    // ---- two pages side by side

    pub fn pair_of(&self, id: u32) -> Option<Pair> {
        self.pairs.borrow().iter().find(|p| p.has(id)).copied()
    }

    /// The tabs on screen, from left to right.
    pub fn shown(&self) -> Vec<u32> {
        let id = self.active.get();
        match self.pair_of(id) {
            // A page that fills the screen does so alone.
            Some(p) if self.full_by.get() == 0 => vec![p.left, p.right],
            _ => vec![id],
        }
    }

    pub fn join(self: &Rc<Self>, left: u32, right: u32) {
        if left == right || self.here(left).is_none() || self.here(right).is_none() {
            return;
        }
        self.pairs.borrow_mut().retain(|p| !p.has(left) && !p.has(right));
        self.pairs.borrow_mut().push(Pair { left, right, share: 0.5 });
        let id = self.active.get();
        self.activate(if id == left || id == right { id } else { left });
    }
    pub fn part(self: &Rc<Self>, id: u32) {
        self.pairs.borrow_mut().retain(|p| !p.has(id));
        self.layout();
        self.sync();
        app().session_changed();
    }

    /// Puts an address beside the page on screen.
    pub fn open_beside(self: &Rc<Self>, url: &str) {
        let here = self.active.get();
        let t = self.new_tab(url, Open::Back);
        self.pairs.borrow_mut().retain(|p| !p.has(here));
        self.pairs.borrow_mut().push(Pair { left: here, right: t.id, share: 0.5 });
        self.focus_page.set(!url.starts_with("oxide://newtab"));
        self.activate(t.id);
        if url.starts_with("oxide://newtab") {
            self.focus_address();
        }
    }

    pub fn split_command(self: &Rc<Self>, cmd: &str) {
        let id = self.active.get();
        match (cmd, self.pair_of(id)) {
            ("split.toggle", Some(_)) => self.part(id),
            ("split.toggle", None) => self.open_beside("oxide://newtab/"),
            ("split.swap", Some(p)) => {
                for x in self.pairs.borrow_mut().iter_mut().filter(|x| x.has(id)) {
                    *x = Pair { left: p.right, right: p.left, share: 1.0 - p.share };
                }
                self.layout();
                self.sync();
                app().session_changed();
            }
            ("split.other", Some(p)) => {
                self.focus_page.set(true);
                self.activate(p.other(id));
            }
            _ => {}
        }
    }

    // ---- edges that can be dragged

    pub fn drag_seam(&self, h: HWND, x: i32) {
        if h == self.seams.0 {
            let r = self.page_rect();
            let id = self.active.get();
            let share = f64::from(x - r.left) / f64::from((r.right - r.left).max(1));
            for p in self.pairs.borrow_mut().iter_mut().filter(|p| p.has(id)) {
                p.share = share.clamp(0.15, 0.85);
            }
        } else if h == self.seams.1 {
            self.set_side(f64::from(x) / self.ui());
        }
        self.layout();
    }
    fn set_side(&self, w: f64) {
        // Pulled in far enough, only the icons stay.
        let small = w < 100.0;
        let a = app();
        let mut st = a.settings.borrow_mut();
        st.side_small = small;
        if !small {
            st.side_width = w.clamp(*SIDE.start(), *SIDE.end()).round() as u32;
        }
        drop(st);
        self.tell_side();
    }
    /// Tells the toolbar page how wide its strip is, which it cannot know by itself.
    pub fn tell_side(&self) {
        let a = app();
        let (w, small) = (side_width(&a.settings.borrow()), a.settings.borrow().side_small);
        self.tell_toolbar(json!({"type": "side", "w": w, "small": small}));
    }
    pub fn drop_seam(&self, h: HWND) {
        if h == self.seams.1 {
            app().side_changed();
        }
        app().session_changed();
    }
    pub fn reset_seam(&self, h: HWND) {
        if h == self.seams.0 {
            let id = self.active.get();
            for p in self.pairs.borrow_mut().iter_mut().filter(|p| p.has(id)) {
                p.share = 0.5;
            }
        } else if h == self.seams.1 {
            self.set_side(f64::from(crate::store::Settings::default().side_width));
        }
        self.layout();
        self.drop_seam(h);
    }
    pub fn seam_color(&self, h: HWND) -> COLORREF {
        if h == self.seams.2 { self.accent.get() } else if h == self.seams.1 { self.surface_color() } else { self.color.get() }
    }
}

/// How wide the strip at the side is, in CSS pixels.
pub fn side_width(st: &crate::store::Settings) -> f64 {
    if st.side_small { SIDE_SMALL } else { f64::from(st.side_width) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_join_and_leave_groups_by_their_place() {
        assert_eq!(group_at(&[7, 0, 7], 1), 7, "between two of a group");
        assert_eq!(group_at(&[7, 7, 0], 2), 0, "right behind a group");
        assert_eq!(group_at(&[7, 7, 0, 7], 3), 0, "away from its group");
        assert_eq!(group_at(&[7, 7], 1), 7);
        assert_eq!(group_at(&[0, 7, 0], 1), 7, "a group of one");
        assert_eq!(group_at(&[7, 9, 7], 1), 7);
        assert_eq!(group_at(&[7, 9, 9], 1), 9);
    }
}
