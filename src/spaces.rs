//! Spaces: separate sets of tabs, each with a name, a color and sign-ins of its own.
//!
//! A window shows one of them at a time. The tabs of the others go on in the background, on a shelf. What keeps the
//! sign-ins apart is the engine: every space but the first has a profile of its own. Bookmarks, history, settings and
//! the list of extensions are the same everywhere.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Interface;

use crate::app::{App, after, app, defer, msg_window};
use crate::deck::{self, COLORS, Group, Pair};
use crate::downloads;
use crate::store::Store;
use crate::tab::Tab;
use crate::util::*;
use crate::view::View;
use crate::window::{Open, Window};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Space {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// The space that was always there. It has the engine's usual profile, and nobody can delete it.
pub const FIRST: i64 = 0;
/// More are of no use to anybody, and each one costs memory once it is open.
const MOST: usize = 20;

impl Space {
    fn first() -> Self {
        Space { id: FIRST, name: "Main".into(), color: COLORS[1].into() }
    }
    fn fixed(mut self) -> Self {
        self.name = clean_name(&self.name).unwrap_or_else(|| "Space".into());
        if !COLORS.contains(&self.color.as_str()) {
            self.color = COLORS[0].into();
        }
        self
    }
}

fn clean_name(text: &str) -> Option<String> {
    let name: String = text.trim().chars().filter(|c| !c.is_control()).take(40).collect();
    (!name.is_empty()).then_some(name)
}

/// What the engine calls the profile. A name is never used again, not even after its space was deleted.
pub fn profile_name(space: i64) -> String {
    if space == FIRST { "Default".into() } else { format!("Space{space}") }
}

/// The saved list. Whatever is wrong with it, the first space is there, and is the first.
pub fn read(text: Option<&str>) -> Vec<Space> {
    let mut all: Vec<Space> = text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| s.id >= FIRST && seen.insert(s.id));
    if !seen.contains(&FIRST) {
        all.insert(0, Space::first());
    }
    all.sort_by_key(|s| s.id != FIRST); // keeps the order of the rest
    all.into_iter().map(Space::fixed).collect()
}

/// The tabs of a space that is not on screen, as a window has them for the one that is.
pub struct Shelf {
    pub space: i64,
    pub tabs: Vec<Rc<Tab>>,
    pub active: u32,
    pub groups: Vec<Group>,
    pub pairs: Vec<Pair>,
    /// When it was last on screen.
    left: i64,
}

impl Shelf {
    fn new(space: i64) -> Self {
        Shelf { space, tabs: vec![], active: 0, groups: vec![], pairs: vec![], left: 0 }
    }

    /// Takes a saved row of tabs. None of them loads yet.
    fn from_saved(win: &Rc<Window>, space: i64, row: &Value) -> Self {
        let mut out = Shelf::new(space);
        out.groups = row["groups"].as_array().into_iter().flatten().map(|g| Group {
            id: app().next_id(),
            name: g["name"].as_str().unwrap_or("").chars().take(40).collect(),
            color: COLORS.iter().find(|c| g["color"] == **c).unwrap_or(&COLORS[0]).to_string(),
            shut: g["shut"] == true,
        }).collect();
        let mut ids = vec![];
        for s in row["tabs"].as_array().into_iter().flatten() {
            ids.push(0);
            let Some(url) = s["url"].as_str().filter(|u| !u.is_empty() && !u.starts_with("oxide://crash") && !u.starts_with("oxide://reader")) else { continue };
            let t = Rc::new(Tab::new(app().next_id(), win, url, space));
            *t.title.borrow_mut() = s["title"].as_str().unwrap_or("").into();
            t.pinned.set(s["pinned"] == true);
            t.volume.set(s["volume"].as_u64().unwrap_or(100).min(100) as u32);
            t.visible.set(false);
            if let Some(g) = s["group"].as_u64().and_then(|g| out.groups.get(g as usize)).filter(|_| !t.pinned.get()) {
                t.group.set(g.id);
            }
            *ids.last_mut().unwrap_or(&mut 0) = t.id;
            out.tabs.push(t);
        }
        for id in &ids {
            deck::settle(&out.tabs, &mut out.groups, *id);
        }
        for p in row["pairs"].as_array().into_iter().flatten() {
            let at = |i: usize| p[i].as_u64().and_then(|n| ids.get(n as usize)).copied().filter(|id| *id != 0 && !out.pairs.iter().any(|p| p.has(*id)));
            if let (Some(left), Some(right), Some(share)) = (at(0), at(1), p[2].as_f64()) {
                if left != right {
                    out.pairs.push(Pair { left, right, share: share.clamp(0.15, 0.85) });
                }
            }
        }
        let chosen = row["active"].as_u64().and_then(|i| ids.get(i as usize)).copied().filter(|id| *id != 0);
        out.active = chosen.or(out.tabs.first().map(|t| t.id)).unwrap_or(0);
        out
    }

    /// Adds the tabs of a row whose space is gone. Pinned ones stay together at the start.
    fn take_in(&mut self, other: Shelf) {
        let pins = self.tabs.iter().filter(|t| t.pinned.get()).count();
        let (pinned, rest): (Vec<_>, Vec<_>) = other.tabs.into_iter().partition(|t| t.pinned.get());
        self.tabs.splice(pins..pins, pinned);
        self.tabs.extend(rest);
        self.groups.extend(other.groups);
        self.pairs.extend(other.pairs);
        if self.active == 0 {
            self.active = other.active;
        }
    }

    fn put(&mut self, t: &Rc<Tab>, at: Option<usize>) {
        let pins = self.tabs.iter().filter(|t| t.pinned.get()).count();
        let i = at.unwrap_or(self.tabs.len()).clamp(pins, self.tabs.len());
        self.tabs.insert(i, t.clone());
        deck::settle(&self.tabs, &mut self.groups, t.id);
        if self.active == 0 {
            self.active = t.id;
        }
    }
}

/// One row of tabs as the session has it.
fn row_json(tabs: &[Rc<Tab>], groups: &[Group], pairs: &[Pair], active: u32) -> Value {
    let at = |id: u32| tabs.iter().position(|t| t.id == id);
    json!({
        "tabs": tabs.iter().map(|t| json!({"url": t.address(), "title": *t.title.borrow(), "pinned": t.pinned.get(), "group": groups.iter().position(|g| g.id == t.group.get()), "volume": t.volume.get()})).collect::<Vec<_>>(),
        "groups": groups.iter().map(|g| json!({"id": g.id, "name": g.name, "color": g.color, "shut": g.shut})).collect::<Vec<_>>(),
        "pairs": pairs.iter().filter_map(|p| Some(json!([at(p.left)?, at(p.right)?, p.share]))).collect::<Vec<_>>(),
        "active": at(active).unwrap_or(0),
    })
}

/// The rows of tabs in a saved window: that of the space on screen, which is all an older Oxide knows, and the others.
pub fn rows(saved: &Value) -> impl Iterator<Item = &Value> {
    std::iter::once(saved).chain(saved["others"].as_array().into_iter().flatten())
}
/// How many tabs a saved window holds.
pub fn count_tabs(saved: &Value) -> usize {
    rows(saved).filter_map(|r| r["tabs"].as_array()).map(Vec::len).sum()
}
/// Takes a page out of a saved window. Says whether anything is left, or None if this is no window.
pub fn without(saved: Option<&mut Value>, url: &str) -> Option<bool> {
    let saved = saved?;
    let strip = |row: &mut Value| {
        // Not `row["tabs"]`: on something changeable that would add what is missing.
        let tabs = row.get_mut("tabs")?.as_array_mut()?;
        tabs.retain(|t| t["url"] != url);
        Some(!tabs.is_empty())
    };
    let mut left = strip(saved)?;
    if let Some(others) = saved.get_mut("others").and_then(Value::as_array_mut) {
        others.retain_mut(|r| strip(r).unwrap_or(false));
        left |= !others.is_empty();
    }
    Some(left)
}

impl Window {
    /// The tabs of all spaces in this window.
    pub fn every_tab(&self) -> Vec<Rc<Tab>> {
        let mut all = self.tabs.borrow().clone();
        all.extend(self.shelves.borrow().iter().flat_map(|s| s.tabs.iter().cloned()));
        all
    }

    /// Exchanges the row of tabs for that of another space. Nothing on screen changes before a tab is brought up.
    fn swap_space(&self, to: i64) {
        let from = self.space.replace(to);
        let old = Shelf { space: from, tabs: self.tabs.take(), active: self.active.get(), groups: self.groups.take(), pairs: self.pairs.take(), left: now_ms() };
        let mut shelves = self.shelves.borrow_mut();
        let next = shelves.iter().position(|s| s.space == to).map_or_else(|| Shelf::new(to), |i| shelves.remove(i));
        if !old.tabs.is_empty() {
            shelves.push(old);
        }
        *self.tabs.borrow_mut() = next.tabs;
        *self.groups.borrow_mut() = next.groups;
        *self.pairs.borrow_mut() = next.pairs;
        self.active.set(next.active);
    }

    /// Shows another space, with the tab that was last in front there.
    pub fn go_space(self: &Rc<Self>, to: i64) {
        if self.private || to == self.space.get() || app().space(to).is_none() {
            return;
        }
        let (before, old) = (self.shown(), self.active.get());
        self.swap_space(to);
        let fresh = self.tabs.borrow().is_empty();
        let id = if fresh {
            let t = self.insert("oxide://newtab/", None);
            t.go("oxide://newtab/");
            t.id
        } else {
            let tabs = self.tabs.borrow();
            tabs.iter().find(|t| t.id == self.active.get()).unwrap_or(&tabs[0]).id
        };
        self.focus_page.set(!fresh);
        self.bring(id, &before, old);
        if fresh {
            self.focus_address();
        }
    }

    pub fn step_space(self: &Rc<Self>, by: isize) {
        let all = app().usable_spaces();
        if let Some(i) = all.iter().position(|s| s.id == self.space.get()).filter(|_| all.len() > 1) {
            self.go_space(all[(i as isize + by).rem_euclid(all.len() as isize) as usize].id);
        }
    }

    /// Brings up a tab that is on a shelf, and its space with it. False if there is none with this number.
    pub fn fetch(self: &Rc<Self>, id: u32) -> bool {
        let to = {
            let mut shelves = self.shelves.borrow_mut();
            let Some(s) = shelves.iter_mut().find(|s| s.tabs.iter().any(|t| t.id == id)) else { return false };
            s.active = id;
            s.space
        };
        self.go_space(to);
        true
    }

    /// Opens a page in a space. If another one is on screen, the page waits there.
    pub fn new_tab_in(self: &Rc<Self>, space: i64, url: &str, how: Open) {
        if self.private || space == self.space.get() || app().space(space).is_none() {
            self.new_tab(url, how);
            return;
        }
        let t = self.shelve(space, url, None, 0);
        t.go(url);
        self.sync();
        app().session_changed();
    }
    /// A new tab on the shelf of a space, at the end or at a place in the row, and in a group if there is one.
    pub fn shelve(self: &Rc<Self>, space: i64, url: &str, at: Option<usize>, group: u32) -> Rc<Tab> {
        let t = Rc::new(Tab::new(app().next_id(), self, url, space));
        t.visible.set(false);
        t.group.set(group);
        self.put_on_shelf(&t, at);
        t
    }
    pub fn put_on_shelf(&self, t: &Rc<Tab>, at: Option<usize>) {
        let mut shelves = self.shelves.borrow_mut();
        if !shelves.iter().any(|s| s.space == t.space) {
            shelves.push(Shelf::new(t.space));
        }
        if let Some(s) = shelves.iter_mut().find(|s| s.space == t.space) {
            s.put(t, at);
        }
    }
    /// Where a tab stands in its row, if that is on a shelf.
    pub fn shelf_index(&self, id: u32) -> Option<usize> {
        self.shelves.borrow().iter().find_map(|s| s.tabs.iter().position(|t| t.id == id))
    }
    /// The tab that will be in front once its space is on screen again.
    pub fn choose_shelved(&self, id: u32) {
        if let Some(s) = self.shelves.borrow_mut().iter_mut().find(|s| s.tabs.iter().any(|t| t.id == id)) {
            s.active = id;
        }
    }

    /// Closes a tab of a space that is not on screen.
    pub fn end_shelved(self: &Rc<Self>, id: u32, remember: bool) {
        let (t, i) = {
            let mut shelves = self.shelves.borrow_mut();
            let Some((s, i)) = shelves.iter_mut().find_map(|s| { let i = s.tabs.iter().position(|t| t.id == id)?; Some((s, i)) }) else { return };
            let t = s.tabs.remove(i);
            let beside = s.pairs.iter().find(|p| p.has(id)).map(|p| p.other(id));
            s.pairs.retain(|p| !p.has(id));
            deck::settle(&s.tabs, &mut s.groups, 0);
            if s.active == id {
                s.active = beside.or_else(|| deck::next_to(&s.tabs, &t, i)).unwrap_or(0);
            }
            shelves.retain(|s| !s.tabs.is_empty());
            (t, i)
        };
        if remember {
            self.remember(&t, i);
        }
        t.close();
        self.sync();
        app().session_changed();
    }

    /// The space with tabs in this window that was on screen before this one.
    pub fn last_shelf(&self) -> Option<i64> {
        self.shelves.borrow().iter().max_by_key(|s| s.left).map(|s| s.space)
    }

    /// The last tab of the space on screen is about to go. The window stays as long as another space has tabs here.
    /// Says whether that settles it.
    pub fn end_last(self: &Rc<Self>, id: u32) -> bool {
        let Some(next) = self.last_shelf() else {
            self.close();
            return true;
        };
        if self.here(id).is_some_and(|t| t.address().starts_with("oxide://newtab")) {
            self.go_space(next); // there was nothing in this one any more
            self.end_shelved(id, false);
            return true;
        }
        self.new_tab("oxide://newtab/", Open::Front);
        false
    }

    /// Moves a tab to another space, where its page loads again with the sign-ins of that one.
    pub fn send_tab(self: &Rc<Self>, id: u32, to: i64) {
        let Some(space) = app().space(to).filter(|_| to != self.space.get() && !self.private) else { return };
        let Some(old) = self.here(id) else { return };
        let url = Some(old.address()).filter(|u| !u.is_empty()).unwrap_or_else(|| "oxide://newtab/".into());
        let t = self.shelve(to, &url, None, 0);
        *t.title.borrow_mut() = old.title.borrow().clone();
        *t.icon.borrow_mut() = old.icon.borrow().clone();
        t.volume.set(old.volume.get());
        t.muted.set(old.muted.get());
        if old.pinned.get() {
            t.pinned.set(true);
            if let Some(s) = self.shelves.borrow_mut().iter_mut().find(|s| s.space == to) {
                let i = s.tabs.iter().position(|x| x.id == t.id).unwrap_or(0);
                let t = s.tabs.remove(i);
                let pins = s.tabs.iter().filter(|t| t.pinned.get()).count();
                s.tabs.insert(pins, t);
            }
        }
        self.choose_shelved(t.id);
        self.drop_tab(id);
        self.note(&format!("Moved to {}", space.name));
    }

    // ---- session

    /// What the session keeps of the tabs. The space on screen is on top, where an older Oxide looks for them.
    pub fn rows_json(&self) -> Value {
        let mut out = row_json(&self.tabs.borrow(), &self.groups.borrow(), &self.pairs.borrow(), self.active.get());
        if !self.private {
            out["space"] = json!(self.space.get());
            out["others"] = self.shelves.borrow().iter().map(|s| {
                let mut row = row_json(&s.tabs, &s.groups, &s.pairs, s.active);
                row["space"] = json!(s.space);
                row
            }).collect();
        }
        out
    }

    /// Lays out the saved tabs of all spaces. None loads yet. Tabs of a space that is gone come to the first one.
    pub fn take_rows(self: &Rc<Self>, saved: &Value) {
        let known = |row: &Value| row["space"].as_i64().filter(|s| app().space(*s).is_some()).unwrap_or(FIRST);
        let top = if self.private { FIRST } else { known(saved) };
        let mut shelves: Vec<Shelf> = vec![];
        for row in rows(saved) {
            let space = if self.private { FIRST } else { known(row) };
            let mut s = Shelf::from_saved(self, space, row);
            s.left = now_ms();
            match shelves.iter_mut().find(|x| x.space == space) {
                Some(x) => x.take_in(s),
                None => shelves.push(s),
            }
        }
        shelves.retain(|s| !s.tabs.is_empty());
        *self.shelves.borrow_mut() = shelves;
        self.space.set(top);
        self.swap_space(top);
    }

    // ---- what the menus show

    /// The space on screen, for the toolbar. Nothing while there is only the first one.
    pub fn space_json(&self) -> Value {
        let all = app().usable_spaces();
        if self.private || all.len() < 2 {
            return Value::Null;
        }
        let mut out = json!(all.into_iter().find(|s| s.id == self.space.get()));
        out["audible"] = json!(self.shelves.borrow().iter().flat_map(|s| &s.tabs).any(|t| t.audible.get() && !t.muted.get()));
        out
    }
    pub fn spaces_json(&self) -> Vec<Value> {
        let count = |s: i64| if s == self.space.get() { self.tabs.borrow().clone() } else { self.shelves.borrow().iter().find(|x| x.space == s).map(|x| x.tabs.clone()).unwrap_or_default() };
        app().usable_spaces().into_iter().map(|s| {
            let tabs = count(s.id);
            json!({"id": s.id, "name": s.name, "color": s.color, "here": s.id == self.space.get(), "tabs": tabs.len(), "audible": tabs.iter().any(|t| t.audible.get() && !t.muted.get())})
        }).collect()
    }
}

/// A view that nobody sees, for work in a profile that may have no page open. It goes with the last one who holds it.
pub struct Guest(View);
impl Drop for Guest {
    fn drop(&mut self) {
        let v = self.0.clone();
        defer(move || _ = unsafe { v.ctl.Close() }); // not from inside an event of the engine
    }
}

impl App {
    pub fn space(&self, id: i64) -> Option<Space> {
        self.spaces.borrow().iter().find(|s| s.id == id && self.ending.get() != Some(id)).cloned()
    }
    /// All but one that is just being deleted.
    pub fn usable_spaces(&self) -> Vec<Space> {
        self.spaces.borrow().iter().filter(|s| self.ending.get() != Some(s.id)).cloned().collect()
    }
    fn save_spaces(&self) {
        self.store.set("spaces", &json!(*self.spaces.borrow()).to_string());
        self.notify("spaces");
        for w in self.all_windows() {
            w.sync();
        }
    }

    /// Makes a space. Gives its number, or None if there are too many.
    pub fn new_space(&self) -> Option<i64> {
        let mut all = self.spaces.borrow_mut();
        if all.len() >= MOST {
            return None;
        }
        // The time cannot come twice, not even after the list was lost. The profile of an old space must not come back.
        let id = now_ms().max(all.iter().map(|s| s.id + 1).max().unwrap_or(1));
        let color = COLORS.iter().find(|c| !all.iter().any(|s| s.color == **c)).unwrap_or(&COLORS[0]).to_string();
        let name = (2..).map(|n| format!("Space {n}")).find(|n| !all.iter().any(|s| s.name == *n)).unwrap_or_default();
        all.push(Space { id, name, color });
        drop(all);
        self.save_spaces();
        Some(id)
    }

    pub fn edit_space(&self, id: i64, a: &Value) {
        if let Some(s) = self.spaces.borrow_mut().iter_mut().find(|s| s.id == id) {
            if let Some(n) = a["name"].as_str().and_then(clean_name) {
                s.name = n;
            }
            if let Some(c) = a["color"].as_str().filter(|c| COLORS.contains(c)) {
                s.color = c.into();
            }
        }
        self.save_spaces();
    }

    /// Hands the engine's profile of a space to `f`, or why there is none. It is good for as long as the guest is kept.
    pub fn with_profile(&self, space: i64, f: impl FnOnce(windows::core::Result<(ICoreWebView2Profile, Rc<Guest>)>) + 'static) {
        View::create(msg_window(), space, false, move |v| {
            f(v.and_then(|v| {
                v.show(false);
                let p = v.profile();
                let guest = Rc::new(Guest(v));
                Ok((p.ok_or(windows::Win32::Foundation::E_NOINTERFACE)?, guest))
            }));
        });
    }

    /// What goes with a space: its tabs in all windows, and its downloads that are not finished.
    pub fn space_load(&self, id: i64) -> (usize, usize) {
        let tabs = self.all_windows().iter().filter(|w| !w.private).flat_map(|w| w.every_tab()).filter(|t| t.space == id).count();
        (tabs, self.downloads.borrow().iter().filter(|d| !d.private && d.space == id && d.unfinished()).count())
    }

    /// Deletes a space with its tabs, sign-ins, saved passwords and everything its websites have stored. The user has
    /// been asked. It leaves the list only after the engine has agreed: data nobody can reach must not stay behind.
    pub fn delete_space(self: &Rc<Self>, win: &Rc<Window>, id: i64) {
        if id == FIRST || self.space(id).is_none() || self.ending.get().is_some() {
            return;
        }
        let mut tabs = vec![];
        for w in self.all_windows().iter().filter(|w| !w.private) {
            if w.space.get() == id {
                w.go_space(FIRST);
            }
            // Without a word in the list of closed tabs, as after "Close window" for a private one.
            tabs.extend(w.shelves.borrow_mut().extract_if(.., |s| s.space == id).flat_map(|s| s.tabs));
        }
        self.ending.set(Some(id));
        crate::signins::space_ends(id);
        for d in self.downloads.borrow().iter().filter(|d| !d.private && d.space == id) {
            d.cancel();
        }
        self.spaces_changed();
        let win = Rc::downgrade(win);
        when_quiet(id, 30, move || {
            for t in tabs {
                t.end();
            }
            downloads::end_kept(false);
            app().delete_profile(id, win);
        });
    }

    /// The last step: nothing of the space is open any more.
    fn delete_profile(&self, id: i64, win: std::rc::Weak<Window>) {
        let finished = Cell::new(Some(move |ok: bool| {
            let a = app();
            a.ending.set(None);
            let name = a.space(id).map(|s| s.name).unwrap_or_default();
            if ok {
                a.spaces.borrow_mut().retain(|s| s.id != id);
                let mut ids = erased(&a.store);
                ids.push(id);
                a.store.set(ERASE, &json!(ids).to_string());
                after(10_000, || app().erase_spaces());
                a.forget_exts_of(id);
            }
            a.spaces_changed();
            if let Some(w) = win.upgrade() {
                w.note(&if ok { format!("{name} was deleted") } else { format!("{name} could not be deleted. Try again after a restart.") });
            }
        }));
        self.with_profile(id, move |p| {
            let r = p.and_then(|(p, guest)| {
                let r = p.cast::<ICoreWebView2Profile8>().and_then(|p| unsafe { p.Delete() });
                drop(guest);
                r
            });
            if let Err(e) = &r {
                eprintln!("delete space: {e}");
            }
            if let Some(f) = finished.take() {
                f(r.is_ok());
            }
        });
    }
    fn spaces_changed(&self) {
        self.save_spaces();
        self.save_session();
    }
}

// ---- what the engine leaves behind
//
// It says at once that it deletes a profile, but does so when it finds the time. If it ends before, the sign-ins lie on
// the disk until the next start, and now and then a folder stays for ever. So Oxide looks after them itself.

/// The deleted spaces whose folders may still be there. Never one that is on the list, whatever else is wrong.
pub fn erased(store: &Store) -> Vec<i64> {
    let ids: Vec<i64> = store.get(ERASE).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let there = read(store.get("spaces").as_deref());
    ids.into_iter().filter(|id| there.iter().all(|s| s.id != *id)).collect()
}
const ERASE: &str = "erase";

/// The folder of a space, and what it is called while it is being removed.
fn remains(dir: &Path, id: i64) -> [PathBuf; 2] {
    let engine = dir.join("engine");
    [engine.join("EBWebView").join(format!("WV2Profile_space{id}")), engine.join(format!("erase-{id}"))]
}
fn remain(dir: &Path, id: i64) -> bool {
    remains(dir, id).iter().any(|p| p.exists())
}

/// Removes the folders of deleted spaces. Gives whether all of them are gone.
fn erase(dir: &Path, ids: &[i64]) -> bool {
    for id in ids {
        let [folder, away] = remains(dir, *id);
        let _ = fs::remove_dir_all(&away);
        // All of it or nothing: this fails as long as the engine has a single file of it open.
        if fs::rename(&folder, &away).is_ok() {
            let _ = fs::remove_dir_all(&away);
        }
    }
    !ids.iter().any(|id| remain(dir, *id))
}

/// Before the engine starts. A space is forgotten only when nothing of it was there any more: the engine may make its
/// folder once again while it ends.
pub fn erase_first(store: &Store, dir: &Path) {
    if store.get(ERASE).is_none() {
        return;
    }
    let left: Vec<i64> = erased(store).into_iter().filter(|id| remain(dir, *id)).collect();
    if left.is_empty() {
        return store.unset(ERASE);
    }
    erase(dir, &left);
    store.set(ERASE, &json!(left).to_string());
}

/// After the last window has closed. The engine ends a moment later, and until then holds on to its files.
pub fn erase_last(dir: &Path, ids: &[i64]) {
    let end = Instant::now() + Duration::from_secs(4);
    let runs = dir.join("engine").join("EBWebView").join("lockfile"); // there for as long as the engine is
    while !ids.is_empty() {
        let late = Instant::now() > end;
        if (late || !runs.exists()) && erase(dir, ids) || late {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl App {
    /// Now and then while Oxide runs, as some people never close it.
    pub fn erase_spaces(&self) {
        let ids = erased(&self.store);
        if !ids.is_empty() {
            let dir = self.dir.clone();
            std::thread::spawn(move || erase(&dir, &ids));
        }
    }
}

/// Waits until no download of a space is running, for at most `tries` tenths of a second. The engine reports the end of
/// one only as long as the tab it came from is there.
fn when_quiet(space: i64, tries: u32, f: impl FnOnce() + 'static) {
    if tries == 0 || !app().downloads.borrow().iter().any(|d| !d.private && d.space == space && d.unfinished()) {
        return f();
    }
    after(100, move || when_quiet(space, tries - 1, f));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_list_still_has_the_first_space() {
        let first = [Space::first()];
        for bad in [None, Some(""), Some("{}"), Some("[1]"), Some("[]"), Some(r#"[{"id":"0"}]"#)] {
            assert_eq!(read(bad), first, "{bad:?}");
        }
        let text = r#"[{"id":7,"name":" School\u0007 ","color":"green"},{"id":0,"name":"Home","color":"red"},{"id":7,"name":"Twice","color":"red"},{"id":-3,"name":"x","color":"red"},{"id":9,"name":"  ","color":"url(x)"}]"#;
        let all = read(Some(text));
        assert_eq!(all.iter().map(|s| (s.id, s.name.as_str(), s.color.as_str())).collect::<Vec<_>>(), [(0, "Home", "red"), (7, "School", "green"), (9, "Space", COLORS[0])]);
        assert_eq!(read(Some(&json!(all).to_string())), all);
    }

    #[test]
    fn folders_of_deleted_spaces_go_and_no_others() {
        let dir = std::env::temp_dir().join(format!("oxide-erase-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let make = |id: i64| {
            let p = remains(&dir, id)[0].join("Network");
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("Cookies"), "x").unwrap();
            p.join("Cookies")
        };
        fs::create_dir_all(&dir).unwrap();
        let store = Store::open(dir.join("browser.db")).unwrap();
        let (gone, kept, other) = (make(5), make(6), make(7));
        store.set("spaces", &json!([{"id": 0, "name": "Main", "color": "blue"}, {"id": 6, "name": "Kept", "color": "red"}]).to_string());
        store.set(ERASE, "[5,6]"); // 6 is on the list of spaces, so it must not be on this one
        assert_eq!(erased(&store), [5]);
        // In use: nothing of it goes.
        let open = fs::File::open(&gone).unwrap();
        fs::write(gone.with_file_name("Trust"), "x").unwrap();
        assert!(!erase(&dir, &[5]) && gone.exists() && gone.with_file_name("Trust").exists());
        drop(open);
        erase_first(&store, &dir);
        assert!(!remain(&dir, 5) && kept.exists() && other.exists());
        assert_eq!(erased(&store), [5]); // looked at once more the next time
        erase_first(&store, &dir);
        assert_eq!(store.get(ERASE), None);
        // What was left half way.
        fs::create_dir_all(remains(&dir, 5)[1].join("Cache")).unwrap();
        erase_last(&dir, &[5]);
        assert!(!remain(&dir, 5) && kept.exists() && other.exists());
        drop(store);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn profile_names_are_what_the_engine_takes() {
        assert_eq!(profile_name(FIRST), "Default");
        let n = profile_name(i64::MAX);
        assert!(n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn saved_windows_count_their_other_spaces() {
        let tab = |u: &str| json!({"url": u});
        let mut w = json!({"tabs": [tab("oxide://newtab/")], "others": [{"space": 5, "tabs": [tab("https://a.com/"), tab("https://b.com/")]}, {"space": 6, "tabs": [tab("https://a.com/")]}]});
        assert_eq!(count_tabs(&w), 4);
        assert!(crate::app::has_pages(&w));
        assert_eq!(without(Some(&mut w), "https://a.com/"), Some(true));
        assert_eq!((count_tabs(&w), w["others"].as_array().unwrap().len()), (2, 1));
        assert_eq!(without(Some(&mut w), "https://b.com/"), Some(true));
        assert!(!crate::app::has_pages(&w) && w["others"] == json!([]));
        assert_eq!(without(Some(&mut w), "oxide://newtab/"), Some(false));
        // As an older version saved them, and something that is no window at all.
        let mut old = json!({"tabs": [tab("https://a.com/")], "active": 0});
        assert!(count_tabs(&old) == 1 && crate::app::has_pages(&old));
        assert_eq!(without(Some(&mut old), "https://a.com/"), Some(false));
        assert!(old.get("others").is_none());
        assert_eq!(without(Some(&mut json!({"url": "https://a.com/"})), "https://a.com/"), None);
        assert_eq!(without(None, "https://a.com/"), None);
    }
}
