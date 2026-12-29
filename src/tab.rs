//! One tab: its WebView2, the events it raises, and request filtering for the page inside it.

use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::rc::{Rc, Weak};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows::Win32::System::Com::IStream;
use windows::core::{Interface, Result};

use crate::app::{after, app, defer};
use crate::carry::Home;
use crate::util::*;
use crate::view::{self, View};
use crate::window::Window;
use crate::{crx, downloads, ipc, omnibox, rules, shield};

/// The empty page that a new view begins with.
const BLANK: &str = "about:blank";

pub struct Tab {
    pub id: u32,
    pub win: Home,
    /// The space it belongs to for as long as it lives. A page cannot change its sign-ins.
    pub space: i64,
    /// Kept here too, because a tab with a running download outlives its window.
    pub private: bool,
    /// For `ui/volume.js`, which must not know the other key.
    loud_key: String,
    /// The registered volume script, and how often the volume was changed.
    loud: RefCell<String>,
    loud_turn: Cell<u32>,
    /// The frames inside the page, for scripts that have to reach all of them.
    frames: RefCell<Vec<ICoreWebView2Frame2>>,
    /// Part of the address `ui/clicks.js` reports with. No page can know it, and no two tabs share one.
    key: String,
    /// None until the tab is first shown, so restoring many tabs stays cheap.
    pub view: RefCell<Option<View>>,
    creating: Cell<bool>,
    /// The view has painted a page. Until then it lies outside the window, and what was there before stays in sight.
    pub drawn: Cell<bool>,
    /// A page opened this tab with an address, which is not there yet: so far it holds only the empty page before it.
    coming: Cell<bool>,
    pub url: RefCell<String>,
    pub title: RefCell<String>,
    pub icon: RefCell<String>,
    pub loading: Cell<bool>,
    pub can_back: Cell<bool>,
    pub can_fwd: Cell<bool>,
    pub pinned: Cell<bool>,
    /// The group it belongs to, 0 for none.
    pub group: Cell<u32>,
    /// Its page is on screen.
    pub visible: Cell<bool>,
    /// There is an article in it for the reading view.
    pub readable: Cell<bool>,
    /// How loud it is, in percent.
    pub volume: Cell<u32>,
    pub muted: Cell<bool>,
    pub audible: Cell<bool>,
    pub asleep: Cell<bool>,
    pub zoom: Cell<f64>,
    /// Zoom chosen with the wheel while the page was still loading.
    wheel: Cell<Option<f64>>,
    pub used: Cell<i64>,
    /// When Oxide itself last put the focus into its page. The engine reports that late.
    pub focused: Cell<i64>,

    /// Address of the document on screen, and of the one being loaded.
    page: RefCell<String>,
    pending: RefCell<String>,
    /// The website answerable for it, which is another one for pages without an address of their own.
    pub owner: RefCell<String>,
    /// What the engine says about the connection: secure, insecure, neutral, or nothing yet.
    pub safety: RefCell<String>,
    /// What the reading view shows, with the number and the address of each. Back and Forward may return to one.
    articles: RefCell<Vec<(u32, String, Value)>>,
    /// The page whose process ended, while this tab says so.
    crashed: RefCell<String>,
    /// This page has asked to start another program.
    asked_program: Cell<bool>,
    /// When the ten seconds began in which tabs opened by this page are counted, and how many with and without a press.
    opens: Cell<(i64, u32, u32)>,
    /// A change of icon is waiting to be looked at.
    icon_due: Cell<bool>,
    /// The document whose icon was last looked at, and last saved.
    icon_seen: Cell<u32>,
    icon_kept: Cell<u32>,
    pub shielded: Cell<bool>,
    pub blocked: Cell<u32>,
    pub blocked_hosts: RefCell<BTreeMap<String, u32>>,
    blocked_urls: RefCell<Vec<String>>,
    exceptions: RefCell<HashSet<String>>,
    generic: Cell<bool>,
    /// Changes with every document so late callbacks for an old page are dropped.
    epoch: Cell<u32>,

    /// The internal page the browser itself is opening; web pages may not open those.
    internal: RefCell<String>,
    /// `http://` address to try when an address we upgraded to https cannot connect.
    fallback: RefCell<Option<String>>,
    /// The navigation it is for. The page before may still finish after a new address was entered.
    fallback_for: Cell<u64>,
    /// The last address served without its tracking codes during this navigation.
    stripped: RefCell<String>,
    /// Id of the script registered to run before a page's own scripts.
    script: RefCell<String>,
    /// The Chrome Web Store page in this tab installs through Oxide.
    pub store_ready: Cell<bool>,

    /// Tabs this page tried to open that were stopped.
    pub held: RefCell<Vec<Held>>,
    /// When this page last opened a tab or tried to, and the link that was pressed to do it.
    opened: Cell<i64>,
    pressed: RefCell<String>,
    /// The tab and page that opened this one, and when it was made.
    pub opener: Cell<u32>,
    /// The same tab; `opener` is forgotten once the user goes elsewhere, this is not.
    parent: Cell<u32>,
    opener_page: RefCell<String>,
    /// Opened by a press on nothing in particular, so it may not leave the opener's site.
    plain: Cell<bool>,
    /// A website has been shown in this tab, so it is past the addresses it was opened with.
    settled: Cell<bool>,
    /// The page may go where it is going, and so may the redirects on the way.
    cleared: Cell<bool>,
    born: i64,
    /// The next navigation was started by the browser, not by the page.
    ours: Cell<bool>,
    /// The answer for the navigation that is under way, which holds for its redirects too.
    ours_now: Cell<bool>,
    /// Chromium is darkening the pages of this tab.
    pub darkened: Cell<bool>,
}

pub struct Held {
    pub url: String,
    pub why: String,
}

const CRASH: &str = "oxide://crash/";
/// The reading view. A number after `?` says which article.
const READER: &str = "oxide://reader/";
/// Larger icons are not worth their memory.
const ICON_MAX: usize = 256 << 10;
/// How long after opening a tab a page may not send its own tab to another site.
const UNDER_MS: i64 = 3000;
/// How long the pages a new tab passes through are checked as if the opener had named them.
const CHILD_MS: i64 = 10_000;
/// Where buttons for signing in and paying lead. Tabs a page opens may always go there.
pub const SIGN_IN: &[&str] = &["accounts.google.com", "appleid.apple.com", "facebook.com", "github.com", "gitlab.com", "login.live.com", "microsoftonline.com", "paypal.com", "stripe.com", "klarna.com", "auth0.com", "okta.com"];
fn signs_in(url: &str) -> bool {
    let host = host_of(url);
    SIGN_IN.iter().any(|s| host.strip_suffix(s).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
}

fn article_number(url: &str) -> Option<u32> {
    url.strip_prefix(READER)?.trim_start_matches('?').parse().ok()
}

impl Tab {
    pub fn new(id: u32, win: &Rc<Window>, url: &str, space: i64) -> Self {
        Tab {
            id,
            win: Home::new(win),
            space,
            private: win.private,
            key: crate::app::random_key(),
            loud_key: crate::app::random_key(),
            loud: RefCell::default(),
            loud_turn: Cell::new(0),
            frames: RefCell::default(),
            view: RefCell::default(),
            creating: Cell::new(false),
            url: RefCell::new(url.into()),
            title: RefCell::default(),
            icon: RefCell::new(host_of(url)),
            loading: Cell::new(false),
            can_back: Cell::new(false),
            can_fwd: Cell::new(false),
            pinned: Cell::new(false),
            group: Cell::new(0),
            visible: Cell::new(true),
            volume: Cell::new(100),
            readable: Cell::new(false),
            muted: Cell::new(false),
            audible: Cell::new(false),
            asleep: Cell::new(false),
            drawn: Cell::new(false),
            coming: Cell::new(false),
            zoom: Cell::new(1.0),
            wheel: Cell::new(None),
            used: Cell::new(now_ms()),
            focused: Cell::default(),
            page: RefCell::default(),
            pending: RefCell::default(),
            owner: RefCell::default(),
            safety: RefCell::default(),
            articles: RefCell::default(),
            crashed: RefCell::default(),
            asked_program: Cell::new(false),
            opens: Cell::new((0, 0, 0)),
            icon_due: Cell::new(false),
            icon_seen: Cell::new(u32::MAX),
            icon_kept: Cell::new(u32::MAX),
            shielded: Cell::new(false),
            blocked: Cell::new(0),
            blocked_hosts: RefCell::default(),
            blocked_urls: RefCell::default(),
            exceptions: RefCell::default(),
            generic: Cell::new(false),
            epoch: Cell::new(0),
            internal: RefCell::default(),
            fallback: RefCell::default(),
            fallback_for: Cell::default(),
            stripped: RefCell::default(),
            script: RefCell::default(),
            store_ready: Cell::new(false),
            held: RefCell::default(),
            opened: Cell::new(0),
            pressed: RefCell::default(),
            opener: Cell::new(0),
            parent: Cell::new(0),
            opener_page: RefCell::default(),
            plain: Cell::new(false),
            settled: Cell::new(false),
            cleared: Cell::new(false),
            born: now_ms(),
            ours: Cell::new(false),
            ours_now: Cell::new(false),
            darkened: Cell::new(false),
        }
    }

    pub fn view(&self) -> Option<View> {
        self.view.borrow().clone()
    }

    /// Where the tab is and what it is called, as the toolbar shows it. A tab whose page is still coming has neither
    /// yet, as long as nothing of it can be seen: its opener may have written into it.
    pub fn shown_as(&self) -> (String, String) {
        let (url, title) = (self.url.borrow().clone(), self.title.borrow().clone());
        if self.coming.get() && !self.drawn.get() && url == BLANK { Default::default() } else { (url, title) }
    }

    /// Tells the window as soon as the page in this view has been painted.
    fn watch_paint(self: &Rc<Self>) {
        let Some(v) = self.view().filter(|_| !self.drawn.get()) else { return };
        let (me, epoch) = (Rc::downgrade(self), self.epoch.get());
        // The engine notes the first paint once it has been on its way to the screen. A page that is ready and still
        // empty never gets one. An empty about:blank is not ready: whoever opened it is about to fill it or send it on.
        let js = "new Promise(r=>{let n=0,all=0;const blank=()=>location.href==='about:blank';\
            const ready=()=>blank()?!!document.body?.hasChildNodes():document.readyState==='complete';\
            const next=()=>requestAnimationFrame(()=>++all>600?r(0):performance.getEntriesByType('paint').length||ready()&&++n>5?\
            requestAnimationFrame(()=>r(1)):next());next()})";
        v.cdp("Runtime.evaluate", &serde_json::json!({"expression": js, "awaitPromise": true, "returnByValue": true, "userGesture": false}), move |r| {
            let done = r.is_some_and(|r| r["result"]["value"] == 1);
            if let Some(t) = me.upgrade().filter(|t| done && t.epoch.get() == epoch) {
                t.painted();
            }
        });
    }
    fn painted(&self) {
        if let Some(w) = self.win.upgrade() {
            w.page_drawn(self.id);
        }
    }

    /// A page opens this tab for `url`.
    pub fn await_page(&self, url: &str) {
        self.coming.set(!url.is_empty() && !url.starts_with("about:"));
    }

    /// A tab opened by a page starts out as untrusted as that page.
    pub fn inherit(&self, opener: &Tab) {
        *self.page.borrow_mut() = opener.page.borrow().clone();
        *self.opener_page.borrow_mut() = opener.owner.borrow().clone();
        *self.owner.borrow_mut() = opener.owner.borrow().clone();
        self.opener.set(opener.id);
        self.parent.set(opener.id);
        self.shielded.set(opener.shielded.get());
    }

    fn sync(&self) {
        if let Some(w) = self.win.upgrade() {
            w.sync();
        }
    }

    /// Messages go to the browser's own pages only, never to a website.
    pub fn send(&self, msg: &Value) {
        if self.page.borrow().starts_with("oxide:") {
            if let Some(v) = self.view() {
                v.send(msg);
            }
        }
    }

    pub fn send_store(&self, msg: &Value) {
        if crx::is_store(&self.page.borrow()) {
            if let Some(v) = self.view() {
                v.send(msg);
            }
        }
    }

    /// Creates the WebView2 if there is none yet. `ready` returns whether it already
    /// arranged what the view shows; otherwise the tab's address is loaded.
    pub fn ensure(self: &Rc<Self>, ready: impl FnOnce(&View) -> bool + 'static) {
        if self.view.borrow().is_some() || self.creating.replace(true) {
            return;
        }
        let Some(win) = self.win.upgrade() else { return };
        self.drawn.set(false);
        let me = Rc::downgrade(self);
        let parent = win.hwnd.0 as isize;
        View::create(win.hwnd, self.space, win.private, move |r| {
            let (tab, view) = match (me.upgrade(), r) {
                (Some(t), Ok(v)) => (t, v),
                (None, Ok(v)) => {
                    let _ = unsafe { v.ctl.Close() }; // closed while it was being created
                    return;
                }
                (tab, Err(e)) => {
                    eprintln!("tab view: {e}");
                    if let Some(t) = tab {
                        t.creating.set(false);
                        if let Some(w) = t.win.upgrade() {
                            w.note("The engine could not open this tab. Choose it again to retry.");
                        }
                    }
                    return;
                }
            };
            if let Err(e) = tab.wire(&view) {
                eprintln!("tab events: {e}");
            }
            let zoom = f64::from(app().settings.borrow().zoom) / 100.0;
            if zoom != 1.0 {
                tab.zoom.set(zoom);
                view.zoom(zoom);
            }
            if tab.muted.get() {
                tab.set_muted_in(&view, true);
            }
            if let Some(win) = tab.win.upgrade() {
                view.background(Some(win.surface.get()));
            }
            let v = view.clone();
            // Nothing may load before the page script is registered, or the first page would run without it.
            tab.follow_frames(&view);
            tab.add_volume(&view);
            let loud = tab.volume.get();
            tab.clone().add_script(&view, move || {
                tab.creating.set(false);
                *tab.view.borrow_mut() = Some(v.clone());
                if !tab.private {
                    app().space_opened(tab.space, &v);
                }
                // Either may have been changed while there was no view yet.
                if tab.volume.get() != loud {
                    tab.add_volume(&v);
                }
                tab.set_muted_in(&v, tab.muted.get());
                if let Some(win) = tab.win.upgrade() {
                    if win.hwnd.0 as isize != parent {
                        v.move_to(win.hwnd); // the tab was carried to another window meanwhile
                    }
                    win.view_ready(&tab, &v);
                }
                if !ready(&v) {
                    let (url, plain) = (tab.url.borrow().clone(), tab.fallback.take());
                    tab.go(&url);
                    *tab.fallback.borrow_mut() = plain;
                }
            });
        });
    }

    /// Its page is on the way, in a view that belongs to its window.
    pub fn being_made(&self) -> bool {
        self.creating.get()
    }

    /// Registers the script that runs in every frame before the page's own scripts.
    fn add_script(self: Rc<Self>, v: &View, done: impl FnOnce() + 'static) {
        let js = view::page_script(self.private, &self.key);
        let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, id| {
            *self.script.borrow_mut() = id;
            done();
            Ok(())
        }));
        if let Err(e) = unsafe { v.web.AddScriptToExecuteOnDocumentCreated(&h(js), &handler) } {
            eprintln!("page script: {e}");
        }
    }

    /// Settings built into the page script have changed; pages loaded from now on get the new ones.
    pub fn renew_script(self: &Rc<Self>) {
        let Some(v) = self.view() else { return };
        let _ = unsafe { v.web.RemoveScriptToExecuteOnDocumentCreated(&h(self.script.take())) };
        self.clone().add_script(&v, || {});
    }

    /// Navigation started by the browser itself.
    pub fn go(self: &Rc<Self>, url: &str) {
        self.used.set(now_ms());
        self.ours.set(true);
        *self.internal.borrow_mut() = if url.starts_with("oxide:") { url.to_string() } else { String::new() };
        match self.view() {
            Some(v) => {
                *self.fallback.borrow_mut() = None;
                self.fallback_for.set(0);
                v.navigate(url);
            }
            None => {
                *self.url.borrow_mut() = url.into();
                self.ensure(|_| false);
            }
        }
    }

    pub fn go_target(self: &Rc<Self>, t: &omnibox::Target) {
        self.go(t.url());
        self.fall_back(t);
    }

    /// An address typed without https tries plain http if the site does not answer.
    pub fn fall_back(&self, t: &omnibox::Target) {
        if let omnibox::Target::Upgraded(u) = t {
            *self.fallback.borrow_mut() = Some(u.replacen("https://", "http://", 1));
        }
    }

    pub fn close(self: &Rc<Self>) {
        self.epoch.set(self.epoch.get() + 1);
        let Some(v) = self.view().filter(|_| downloads::busy(self.id)) else { return self.end() };
        let me = self.clone();
        downloads::keep(self.id, move || me.end());
        v.show(false);
        self.set_muted_in(&v, true);
        unsafe {
            let _ = v.ctl.SetParentWindow(crate::app::msg_window()); // its own window may go
            let _ = v.web.Settings().and_then(|s| s.SetAreDefaultScriptDialogsEnabled(false));
        }
        self.ours.set(true);
        v.navigate("about:blank");
    }

    /// Ends the page and everything it was doing.
    pub fn end(&self) {
        let v = self.view.borrow_mut().take(); // closing calls back into this tab
        self.drawn.set(false);
        if let Some(v) = v {
            let _ = unsafe { v.ctl.Close() };
        }
    }

    pub fn set_muted(&self, on: bool) {
        if let Some(v) = self.view() {
            self.set_muted_in(&v, on);
        }
        self.muted.set(on);
        self.sync();
    }
    fn set_muted_in(&self, v: &View, on: bool) {
        if let Ok(w) = v.web.cast::<ICoreWebView2_8>() {
            let _ = unsafe { w.SetIsMuted(on) };
        }
    }

    pub fn set_volume(self: &Rc<Self>, percent: u32) {
        if self.volume.replace(percent.min(100)) == percent.min(100) {
            return;
        }
        if let Some(v) = self.view() {
            self.add_volume(&v);
            let js = view::volume_script(self.volume.get(), &self.loud_key);
            v.eval(&js, |_| {});
            self.frames.borrow_mut().retain(|f| !get_bool(|p| unsafe { f.IsDestroyed(p) }));
            for f in self.frames.borrow().iter() {
                let _ = unsafe { f.ExecuteScript(&h(js.as_str()), None) };
            }
        }
        self.sync();
        app().session_changed();
    }

    /// The volume for pages and frames that load from now on. A tab at full volume runs no script for it.
    fn add_volume(self: &Rc<Self>, v: &View) {
        let turn = self.loud_turn.get() + 1;
        self.loud_turn.set(turn);
        let remove = |v: &View, id: String| {
            if !id.is_empty() {
                let _ = unsafe { v.web.RemoveScriptToExecuteOnDocumentCreated(&h(id)) };
            }
        };
        remove(v, self.loud.take());
        if self.volume.get() == 100 {
            return;
        }
        let (me, view) = (self.clone(), v.clone());
        let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, id| {
            // The slider has moved on meanwhile.
            if me.loud_turn.get() == turn { *me.loud.borrow_mut() = id } else { remove(&view, id) }
            Ok(())
        }));
        let _ = unsafe { v.web.AddScriptToExecuteOnDocumentCreated(&h(view::volume_script(self.volume.get(), &self.loud_key)), &added) };
    }

    fn follow_frames(self: &Rc<Self>, v: &View) {
        fn follow(me: Weak<Tab>, frame: ICoreWebView2Frame) {
            let Some(t) = me.upgrade() else { return };
            if let Ok(f) = frame.cast::<ICoreWebView2Frame7>() {
                let inner = FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                    if let Some(f) = args.and_then(|a| unsafe { a.Frame() }.ok()) {
                        follow(me.clone(), f);
                    }
                    Ok(())
                }));
                let _ = unsafe { f.add_FrameCreated(&inner, &mut 0) };
            }
            if let Ok(f) = frame.cast::<ICoreWebView2Frame2>() {
                let mut all = t.frames.borrow_mut();
                all.retain(|f| !get_bool(|p| unsafe { f.IsDestroyed(p) }));
                all.push(f);
            }
        }
        let me = Rc::downgrade(self);
        let made = FrameCreatedEventHandler::create(Box::new(move |_, args| {
            if let Some(f) = args.and_then(|a| unsafe { a.Frame() }.ok()) {
                follow(me.clone(), f);
            }
            Ok(())
        }));
        if let Ok(w) = v.web.cast::<ICoreWebView2_4>() {
            let _ = unsafe { w.add_FrameCreated(&made, &mut 0) };
        }
    }

    pub fn sleep_if_idle(self: &Rc<Self>, idle_ms: i64) {
        let busy = self.audible.get() || self.loading.get() || self.asleep.get() || self.pinned.get();
        if !busy && now_ms() - self.used.get() >= idle_ms {
            self.sleep();
        }
    }

    pub fn sleep(self: &Rc<Self>) {
        if downloads::busy(self.id) {
            return;
        }
        let Some(w) = self.view().and_then(|v| v.web.cast::<ICoreWebView2_3>().ok()) else { return };
        let me = Rc::downgrade(self);
        // Chromium refuses when the page is doing something that must not stop, such as a call.
        let done = TrySuspendCompletedHandler::create(Box::new(move |_, ok| {
            if let Some(t) = me.upgrade() {
                t.asleep.set(ok);
                t.sync();
            }
            Ok(())
        }));
        let _ = unsafe { w.TrySuspend(&done) };
    }

    /// The zoom this page should have: the site's own, or the one for all pages.
    fn wanted_zoom(&self) -> f64 {
        let a = app();
        let page = self.page.borrow();
        let own = if is_web(&page) { a.zooms.borrow().get(&(self.private, host_of(&page))).copied() } else { None };
        own.unwrap_or_else(|| f64::from(a.settings.borrow().zoom) / 100.0)
    }

    pub fn fit_zoom(&self) {
        let want = self.wanted_zoom();
        let Some(v) = self.view() else { return };
        let is: f64 = get(|p| unsafe { v.ctl.ZoomFactor(p) });
        if (want - self.zoom.get()).abs() > 0.001 || (want - is).abs() > 0.001 {
            // The event for this does not fire when the program itself sets the zoom.
            self.zoom.set(want);
            v.zoom(want);
            self.show_zoom();
        }
    }

    /// The user chose a zoom. It is kept for the site and applies to all its open tabs.
    pub fn set_zoom(&self, factor: f64) -> Result<()> {
        let a = app();
        let page = self.page.borrow().clone();
        if is_web(&page) {
            let key = (self.private, host_of(&page));
            let own = Some(factor).filter(|f| (f - f64::from(a.settings.borrow().zoom) / 100.0).abs() > 0.001);
            if !key.0 {
                a.store.set_zoom(&key.1, own);
            }
            match own {
                Some(f) => _ = a.zooms.borrow_mut().insert(key, f),
                None => _ = a.zooms.borrow_mut().remove(&key),
            }
            for t in a.all_tabs() {
                t.fit_zoom();
            }
        } else if let Some(v) = self.view() {
            self.zoom.set(factor);
            v.zoom(factor);
            self.show_zoom();
        }
        Ok(())
    }

    fn show_zoom(&self) {
        self.sync();
        if let Some(win) = self.win.upgrade().filter(|w| w.active.get() == self.id) {
            win.overlay.send(&serde_json::json!({"type": "zoom", "zoom": (self.zoom.get() * 100.0).round()}));
        }
    }

    pub fn apply_settings(&self) {
        let Some(v) = self.view() else { return };
        let _ = self.settings(&v);
    }

    fn settings(&self, v: &View) -> Result<()> {
        unsafe {
            let s = v.web.Settings()?;
            s.SetAreHostObjectsAllowed(false)?;
            if let Ok(s) = s.cast::<ICoreWebView2Settings4>() {
                let on = app().settings.borrow().passwords;
                s.SetIsPasswordAutosaveEnabled(on)?;
                s.SetIsGeneralAutofillEnabled(on)?;
            }
            // Each space has a profile of its own, and the toolbar is in the first one only.
            if let Some(p) = v.profile() {
                p.SetDefaultDownloadFolderPath(&h(downloads::folder().to_string_lossy()))?;
                p.SetPreferredColorScheme(crate::window::scheme())?;
            }
        }
        Ok(())
    }

    /// The site of the page on screen, or the one that made it.
    pub fn page_host(&self) -> String {
        host_of(&self.owner.borrow())
    }
    /// The site that opened this tab.
    pub fn opened_by(&self) -> String {
        host_of(&self.opener_page.borrow())
    }

    /// The address to keep: for a page that crashed or is in the reading view, its own.
    pub fn address(&self) -> String {
        let url = self.url.borrow().clone();
        if url.starts_with(CRASH) {
            return self.crashed.borrow().clone();
        }
        if url.starts_with(READER) { self.article().map_or(url, |a| a.0) } else { url }
    }

    // ---- reading view

    pub fn reading(&self) -> bool {
        self.url.borrow().starts_with(READER)
    }
    /// The address and the content of the article on screen.
    pub fn article(&self) -> Option<(String, Value)> {
        let n = article_number(&self.url.borrow())?;
        self.articles.borrow().iter().find(|a| a.0 == n).map(|a| (a.1.clone(), a.2.clone()))
    }
    /// Where the article came from that `url`, a page of the reading view, shows.
    fn article_at(&self, url: &str) -> Option<String> {
        let n = article_number(url)?;
        self.articles.borrow().iter().find(|a| a.0 == n).map(|a| a.1.clone())
    }
    /// Shows the article of this page without everything around it, or the page again.
    pub fn read(self: &Rc<Self>) {
        let Some(v) = self.view() else { return };
        if self.reading() {
            return self.leave_reading();
        }
        let (me, at, epoch) = (self.clone(), self.url.borrow().clone(), self.epoch.get());
        if !is_web(&at) && !at.starts_with("file:") {
            return self.tell_note("The reading view is for websites.");
        }
        v.eval(&view::extract_script("read"), move |out| {
            let found = serde_json::from_str::<Value>(&out).ok().filter(|a| out.len() < 16 << 20 && a["blocks"].as_array().is_some_and(|b| !b.is_empty()));
            defer(move || {
                if me.epoch.get() != epoch {
                    return; // another page meanwhile
                }
                let Some(a) = found else { return me.tell_note("There is no article on this page.") };
                let n = me.articles.borrow().last().map_or(1, |a| a.0 + 1);
                me.articles.borrow_mut().push((n, at, a));
                let old = me.articles.borrow().len().saturating_sub(8);
                me.articles.borrow_mut().drain(..old);
                me.go(&format!("{READER}?{n}"));
            });
        });
    }
    pub fn leave_reading(self: &Rc<Self>) {
        let Some(v) = self.view().filter(|_| self.reading()) else { return };
        if self.can_back.get() {
            let _ = unsafe { v.web.GoBack() }; // to where the page was scrolled
        } else {
            let to = self.address();
            self.go(if to.starts_with(READER) { "oxide://newtab/" } else { &to });
        }
    }
    fn tell_note(&self, text: &str) {
        if let Some(w) = self.win.upgrade() {
            w.note(text);
        }
    }
    /// Looks whether there is an article, once the page has had time to draw itself.
    fn look_for_article(self: &Rc<Self>) {
        self.readable.set(self.reading());
        let url = self.url.borrow().clone();
        if !is_web(&url) && !url.starts_with("file:") {
            return;
        }
        let (me, epoch) = (self.clone(), self.epoch.get());
        after(400, move || {
            let Some(v) = me.view().filter(|_| me.epoch.get() == epoch) else { return };
            v.eval(&view::extract_script("check"), move |out| {
                if me.epoch.get() == epoch {
                    me.readable.set(out == "true");
                    me.sync();
                }
            });
        });
    }
    pub fn load_again(self: &Rc<Self>) {
        let url = self.crashed.borrow().clone();
        self.go(if url.is_empty() { "oxide://newtab/" } else { &url });
    }

    pub fn refresh_shielded(&self) {
        let page = self.owner.borrow();
        self.shielded.set(is_web(&page) && app().with_settings(self.private, |s| s.shield_on_for(&host_of(&page))));
    }

    // ---- request filtering

    fn on_request(&self, args: &ICoreWebView2WebResourceRequestedEventArgs) -> Result<()> {
        unsafe {
            let req = args.Request()?;
            let url = get_str(|p| req.Uri(p));
            if url.starts_with("oxide://") {
                // Pictures and scripts carry no origin, so the engine lets any website ask for ours. The answers
                // would tell it which sites were visited and which extensions are installed.
                let ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT = get(|p| args.ResourceContext(p));
                let itself = ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && no_fragment(&url) == no_fragment(&self.pending.borrow());
                if !itself && !self.page.borrow().starts_with("oxide:") {
                    return args.SetResponse(&app().env.CreateWebResourceResponse(None::<&IStream>, 403, &h("Forbidden"), &h("Cache-Control: no-store"))?);
                }
                return view::serve(args, &url, self.private);
            }
            if !is_web(&url) {
                // Pictures and frames of a saved page could make Windows sign in to someone else's computer.
                if rules::remote_file(&url) && no_fragment(&url) != no_fragment(&self.pending.borrow()) && !rules::same_server(&url, &self.page.borrow()) {
                    return args.SetResponse(&app().env.CreateWebResourceResponse(None::<&IStream>, 403, &h("Forbidden"), &h("Cache-Control: no-store"))?);
                }
                return Ok(());
            }
            let gpc = app().settings.borrow().gpc;
            if gpc {
                req.Headers()?.SetHeader(&h("Sec-GPC"), &h("1"))?;
            }
            let ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT = get(|p| args.ResourceContext(p));
            let bare = no_fragment(&url);
            let main = ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                && (bare == no_fragment(&self.pending.borrow()) || bare == no_fragment(&self.page.borrow()));
            if main && app().settings.borrow().strip_params && get_str(|p| req.Method(p)) == "GET" {
                if let Some(clean) = omnibox::strip_tracking(&url) {
                    // If a site keeps adding the codes back, let them through rather than loop.
                    if *self.stripped.borrow() != clean {
                        // A redirect answered here keeps the referrer, and the first address never leaves this computer.
                        let headers = format!("Location: {clean}\r\nCache-Control: no-store");
                        let r = app().env.CreateWebResourceResponse(None::<&IStream>, 307, &h("Temporary Redirect"), &h(headers))?;
                        *self.stripped.borrow_mut() = clean;
                        return args.SetResponse(&r);
                    }
                }
            }
            // Filters apply to what a page loads, never to the page the user asked for.
            if main || !self.shielded.get() {
                return Ok(());
            }
            let kind = match ctx {
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_TEXT_TRACK => "media",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_EVENT_SOURCE => "xhr",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "ping",
                _ => "other",
            };
            let method = get_str(|p| req.Method(p));
            let a = app();
            if !a.shield.blocks(&url, &self.owner.borrow(), kind, &method) {
                return Ok(());
            }
            let none: Option<&IStream> = None;
            let r = a.env.CreateWebResourceResponse(none, 403, &h("Blocked by Oxide"), &h("Cache-Control: no-store"))?;
            args.SetResponse(&r)?;
            self.blocked.set(self.blocked.get() + 1);
            *self.blocked_hosts.borrow_mut().entry(host_of(&url)).or_default() += 1;
            if matches!(kind, "image" | "sub_frame") {
                let mut b = self.blocked_urls.borrow_mut();
                if b.len() < 300 {
                    b.push(url);
                }
            }
            if self.win.upgrade().is_some_and(|w| !w.private) {
                a.count_blocked();
            }
            self.sync();
            Ok(())
        }
    }

    /// Hides ad elements by the rules for this page, then by class names found in it.
    fn hide_ads(self: &Rc<Self>) {
        if !self.shielded.get() || self.page.borrow().starts_with("oxide:") || !app().settings.borrow().cosmetic {
            return;
        }
        let Some(v) = self.view() else { return };
        let (me, epoch) = (Rc::downgrade(self), self.epoch.get());
        v.eval(&shield::scan_js(&self.blocked_urls.borrow()), move |out| {
            let Some(t) = me.upgrade().filter(|t| t.epoch.get() == epoch) else { return };
            let Ok(found) = serde_json::from_str::<Value>(&out) else { return };
            let names = |k: &str| -> Vec<String> {
                found[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(Into::into)).collect()).unwrap_or_default()
            };
            let (c, i) = (names("c"), names("i"));
            if !t.generic.get() || (c.is_empty() && i.is_empty()) {
                return;
            }
            let css = app().shield.generic_css(&c, &i, &t.exceptions.borrow());
            if let (false, Some(v)) = (css.is_empty(), t.view()) {
                v.eval(&shield::inject_css_js(&css), |_| {});
            }
        });
    }

    fn hide_ads_soon(self: &Rc<Self>) {
        self.hide_ads();
        // Ads often arrive after the page itself.
        for ms in [700, 2500, 6000] {
            let (me, epoch) = (Rc::downgrade(self), self.epoch.get());
            after(ms, move || {
                if let Some(t) = me.upgrade().filter(|t| t.epoch.get() == epoch) {
                    t.hide_ads();
                }
            });
        }
    }

    /// The address this tab was opened with turned out to be a download, so there is nothing to show.
    fn was_a_file(self: &Rc<Self>) {
        let me = self.clone();
        defer(move || {
            let Some(win) = me.win.upgrade() else { return };
            if win.here(me.id).is_none() || win.tabs.borrow().len() > 1 {
                win.drop_tab(me.id);
            } else {
                me.go("oxide://newtab/");
            }
        });
    }

    // ---- tabs opened by pages

    /// Whether tabs opened from `page` are judged.
    fn judged(&self, page: &str) -> bool {
        is_web(page) && app().with_settings(self.private, |s| s.click_ads_on_for(&host_of(page)))
    }

    /// Notes a tab that was not opened, and shows it in the toolbar.
    fn ask_file(&self, url: &str) {
        if rules::remote_file(url) {
            return; // merely looking there would send a proof of the Windows password
        }
        self.held.borrow_mut().retain(|h| h.why != "file");
        self.held.borrow_mut().push(Held { url: url.into(), why: "file".into() });
        if let Some(w) = self.win.upgrade() {
            w.sync();
            if w.active.get() == self.id {
                w.tell_toolbar(serde_json::json!({"type": "held", "open": true}));
            }
        }
    }

    fn hold(&self, url: &str, why: &str) {
        self.opened.set(now_ms());
        let mut held = self.held.borrow_mut();
        // A page that keeps trying the same address is one entry.
        held.retain(|h| h.url != url);
        held.push(Held { url: url.into(), why: why.into() });
        if held.len() > 20 {
            held.remove(0);
        }
        drop(held);
        self.blocked.set(self.blocked.get() + 1);
        if is_web(url) {
            *self.blocked_hosts.borrow_mut().entry(host_of(url)).or_default() += 1;
        }
        if let Some(w) = self.win.upgrade() {
            if !w.private {
                app().count_blocked();
            }
            if w.active.get() == self.id {
                w.tell_toolbar(serde_json::json!({"type": "held"}));
            }
            w.sync();
        }
    }

    /// Decides about a tab the page wants to open. True if it was stopped.
    fn stops_tab(&self, url: &str, frame: &str, by_user: bool) -> bool {
        let page = self.owner.borrow().clone();
        if let Some(note) = url::Url::parse(url).ok().filter(|u| u.host_str().is_some_and(|h| h == format!("{}.oxide.invalid", self.key))) {
            let get = |k: &str| note.query_pairs().find(|p| p.0 == k).map(|p| p.1.into_owned()).unwrap_or_default();
            if get("why") == "plain" {
                let tabs = app().all_tabs();
                if let Some(t) = tabs.iter().filter(|t| t.parent.get() == self.id).max_by_key(|t| t.id) {
                    t.plain.set(true);
                }
                return true;
            }
            *self.pressed.borrow_mut() = get("link");
            if get("why") == "go" {
                return true;
            }
            // The script gives these reasons only. The others are for Oxide itself: "file" would open one after a click.
            let (to, why) = (get("to"), get("why"));
            if ["cover", "page", "link", "early", "play", "other", "under"].contains(&why.as_str()) && (is_web(&to) || to.is_empty() || ["about:", "blob:", "data:"].iter().any(|s| to.starts_with(s))) {
                self.hold(&to, &why);
            }
            return true;
        }
        let shown = self.page.borrow().clone();
        if rules::ask_for_file(url, &shown) {
            self.ask_file(url);
            return true;
        }
        if shown.starts_with("oxide:") {
            return !(is_web(url) || rules::linked_page(url));
        }
        if url.starts_with("oxide:") {
            return true; // these are for the browser alone
        }
        if shown.starts_with("chrome-extension:") {
            return rules::remote_file(url);
        }
        let now = now_ms();
        let (since, pressed, alone) = Some(self.opens.get()).filter(|o| now - o.0 < 10_000).unwrap_or((now, 0, 0));
        let count = if by_user { (since, pressed + 1, alone) } else { (since, pressed, alone + 1) };
        self.opens.set(count);
        if rules::too_many(if by_user { count.1 } else { count.2 }, by_user) {
            self.hold(url, "many");
            return true;
        }
        let allowed = app().with_settings(self.private, |s| s.may_open_tabs(&host_of(&page)));
        if !by_user && !allowed && app().settings.borrow().block_popups {
            self.hold(url, "unasked");
            return true;
        }
        // Many rules name the site of the player in the frame, not the page around it.
        let ad = |from: &str| is_web(from) && app().shield.blocks_tab(url, from);
        if self.judged(&page) && is_web(url) && (ad(&page) || ad(frame)) {
            self.hold(url, "list");
            return true;
        }
        self.pressed.borrow_mut().clear();
        self.opened.set(now_ms());
        false
    }

    /// Pages that open a tab and then turn their own tab into an ad, and ads that arrive in a new tab by redirect.
    fn stops_navigation(self: &Rc<Self>, url: &str, by_user: bool, redirect: bool) -> bool {
        let page = self.owner.borrow().clone();
        let from = self.opener_page.borrow().clone();
        let child = !from.is_empty() && now_ms() - self.born < CHILD_MS && self.judged(&from);
        // Once a page is on screen, what the user presses there is theirs.
        let child = child && !(by_user && self.settled.get());
        if child && (app().shield.blocks_tab(url, &from) || self.plain.get() && !same_site(url, &from) && !signs_in(url)) {
            let me = self.clone();
            let url = url.to_string();
            defer(move || {
                let Some(win) = me.win.upgrade() else { return };
                if let Some(o) = app().all_tabs().iter().find(|o| o.id == me.parent.get()) {
                    o.hold(&url, "list");
                }
                win.drop_tab(me.id);
            });
            return true;
        }
        let away = self.win.upgrade().is_some_and(|w| w.active.get() != self.id) || !self.held.borrow().is_empty();
        let under = !by_user && away && now_ms() - self.opened.get() < UNDER_MS && self.judged(&page) && !same_site(url, &page);
        if !redirect {
            self.cleared.set(no_fragment(&self.pressed.borrow()) == no_fragment(url));
        }
        if under && !self.cleared.get() {
            self.hold(url, "under");
            return true;
        }
        false
    }

    // ---- events

    fn wire(self: &Rc<Self>, v: &View) -> Result<()> {
        self.settings(v)?;
        let w = &v.web;
        let mut token = 0;

        // Builds a handler that does nothing once the tab is gone.
        macro_rules! on {
            ($handler:ident, |$t:ident, $sender:ident, $args:ident| $body:block) => {{
                let me = Rc::downgrade(self);
                $handler::create(Box::new(move |$sender, $args| {
                    if let Some($t) = me.upgrade() {
                        $body
                    }
                    #[allow(unreachable_code)]
                    Ok(())
                }))
            }};
        }

        unsafe {
            // The newer call also covers cross-site frames and workers, where many ads live.
            let all = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            match w.cast::<ICoreWebView2_22>() {
                Ok(w) => w.AddWebResourceRequestedFilterWithRequestSourceKinds(&h("*"), all, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL)?,
                Err(_) => w.AddWebResourceRequestedFilter(&h("*"), all)?,
            }
            w.add_WebResourceRequested(&on!(WebResourceRequestedEventHandler, |t, _s, args| {
                if let Some(args) = args {
                    t.on_request(&args)?;
                }
            }), &mut token)?;

            w.add_NavigationStarting(&on!(NavigationStartingEventHandler, |t, _s, args| {
                if let Some(args) = args {
                    t.on_nav_start(&args)?;
                }
            }), &mut token)?;

            w.add_ContentLoading(&on!(ContentLoadingEventHandler, |t, _s, _a| {
                t.on_commit();
            }), &mut token)?;

            w.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(&on!(DOMContentLoadedEventHandler, |t, _s, _a| {
                t.hide_ads_soon();
            }), &mut token)?;

            w.add_SourceChanged(&on!(SourceChangedEventHandler, |t, s, args| {
                if let Some(s) = s {
                    let url = rules::without_login(&get_str(|p| s.Source(p)));
                    let new_doc = args.is_some_and(|a| get_bool(|p| a.IsNewDocument(p)));
                    let moved = *t.url.borrow() != url;
                    *t.url.borrow_mut() = url.clone();
                    if !new_doc && moved {
                        // Single-page apps change address without loading a document.
                        t.record_visit(&url);
                        t.hide_ads_soon();
                        t.look_for_article();
                    }
                    t.changed();
                }
            }), &mut token)?;

            w.add_HistoryChanged(&on!(HistoryChangedEventHandler, |t, s, _a| {
                if let Some(s) = s {
                    t.can_back.set(get_bool(|p| s.CanGoBack(p)));
                    t.can_fwd.set(get_bool(|p| s.CanGoForward(p)));
                    t.sync();
                }
            }), &mut token)?;

            w.add_DocumentTitleChanged(&on!(DocumentTitleChangedEventHandler, |t, s, _a| {
                if let Some(s) = s {
                    let title = get_str(|p| s.DocumentTitle(p));
                    if t.win.upgrade().is_some_and(|w| !w.private) {
                        app().store.retitle(&t.url.borrow(), &title);
                    }
                    *t.title.borrow_mut() = title;
                    t.changed();
                }
            }), &mut token)?;

            w.add_NavigationCompleted(&on!(NavigationCompletedEventHandler, |t, _s, args| {
                if let Some(args) = args {
                    t.on_nav_done(&args);
                }
            }), &mut token)?;

            w.add_ContainsFullScreenElementChanged(&on!(ContainsFullScreenElementChangedEventHandler, |t, s, _a| {
                if let (Some(s), Some(win)) = (s, t.win.upgrade()) {
                    let (id, full) = (t.id, get_bool(|p| s.ContainsFullScreenElement(p)));
                    defer(move || win.page_fullscreen(id, full));
                }
            }), &mut token)?;

            w.add_NewWindowRequested(&on!(NewWindowRequestedEventHandler, |t, _s, args| {
                if let (Some(args), Some(win)) = (args, t.win.upgrade()) {
                    let frame = args.cast::<ICoreWebView2NewWindowRequestedEventArgs3>().and_then(|a| a.OriginalSourceFrameInfo()).map(|f| get_str(|p| f.Source(p))).unwrap_or_default();
                    let url = get_str(|p| args.Uri(p));
                    if app().just_followed(t.space) && (url.starts_with("chrome-extension:") || !just_pressed()) {
                        return args.SetHandled(true); // an extension greets, see there
                    }
                    if t.stops_tab(&url, &frame, get_bool(|p| args.IsUserInitiated(p))) {
                        return args.SetHandled(true);
                    }
                    let wait = args.GetDeferral()?;
                    defer(move || win.adopt(&t, args, wait));
                }
            }), &mut token)?;

            w.add_WindowCloseRequested(&on!(WindowCloseRequestedEventHandler, |t, _s, _a| {
                let id = t.id;
                if let Some(win) = t.win.upgrade() {
                    defer(move || win.close_tab(id));
                }
            }), &mut token)?;

            w.add_ProcessFailed(&on!(ProcessFailedEventHandler, |t, _s, args| {
                let kind: COREWEBVIEW2_PROCESS_FAILED_KIND = args.map(|a| get(|p| a.ProcessFailedKind(p))).unwrap_or_default();
                eprintln!("process failed: {kind:?}");
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                    let at = t.address();
                    *t.crashed.borrow_mut() = at;
                    defer(move || t.go(CRASH));
                } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    defer(crate::window::engine_lost);
                }
            }), &mut token)?;

            w.add_WebMessageReceived(&on!(WebMessageReceivedEventHandler, |t, _s, args| {
                // `Source` is set by the engine, so a website cannot pose as an internal page.
                if let (Some(args), Some(win)) = (args, t.win.upgrade()) {
                    let (from, m) = (get_str(|p| args.Source(p)), get_str(|p| args.WebMessageAsJson(p)));
                    if from.starts_with("oxide://") {
                        ipc::receive(&win, ipc::Src::Page(t, host_of(&from)), &m);
                    } else if crx::is_store(&from) && !win.private {
                        defer(move || app().store_message(&win, &t, &m));
                    }
                }
            }), &mut token)?;

            if let Ok(w) = w.cast::<ICoreWebView2_4>() {
                w.add_DownloadStarting(&on!(DownloadStartingEventHandler, |t, _s, args| {
                    // The tab may be closed already and only here for its downloads.
                    let all = app().all_windows();
                    let like = all.iter().find(|w| w.private == t.private);
                    let win = t.win.upgrade().or_else(|| like.or(all.first().filter(|_| !t.private)).cloned());
                    if let (Some(args), None) = (&args, &win) {
                        args.SetCancel(true)?; // the last private window is gone, and what it did with it
                    }
                    if let (Some(args), Some(win)) = (args, win) {
                        downloads::start(&win, t.id, t.space, t.private, args)?;
                        if t.page.borrow().is_empty() {
                            t.was_a_file();
                        }
                    }
                }), &mut token)?;
            }

            if let Ok(w) = w.cast::<ICoreWebView2_8>() {
                w.add_IsDocumentPlayingAudioChanged(&on!(IsDocumentPlayingAudioChangedEventHandler, |t, s, _a| {
                    if let Some(s) = s.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                        t.audible.set(get_bool(|p| s.IsDocumentPlayingAudio(p)));
                        t.sync();
                    }
                }), &mut token)?;
            }

            if let Ok(w) = w.cast::<ICoreWebView2_11>() {
                w.add_ContextMenuRequested(&on!(ContextMenuRequestedEventHandler, |t, _s, args| {
                    if let Some(args) = args {
                        t.on_context_menu(args)?;
                    }
                }), &mut token)?;
            }

            if let Ok(w) = w.cast::<ICoreWebView2_18>() {
                w.add_LaunchingExternalUriScheme(&on!(LaunchingExternalUriSchemeEventHandler, |t, _s, args| {
                    if let Some(args) = args {
                        // The engine asks the user, which is worth little when it is asked often.
                        let again = t.asked_program.replace(true) && !get_bool(|p| args.IsUserInitiated(p));
                        if again || !rules::may_start_program(&get_str(|p| args.Uri(p))) {
                            args.SetCancel(true)?;
                        }
                    }
                }), &mut token)?;
            }

            if let Ok(w) = w.cast::<ICoreWebView2_25>() {
                w.add_SaveAsUIShowing(&on!(SaveAsUIShowingEventHandler, |t, _s, args| {
                    if let (Some(args), Some(win)) = (args, t.win.upgrade()) {
                        downloads::choose_page_file(&win, &t, &args)?;
                    }
                }), &mut token)?;
            }

            w.add_FrameNavigationStarting(&on!(NavigationStartingEventHandler, |t, _s, args| {
                if let Some(args) = args {
                    let url = get_str(|p| args.Uri(p));
                    if rules::remote_file(&url) && !rules::same_server(&url, &t.page.borrow()) {
                        args.SetCancel(true)?;
                    }
                }
            }), &mut token)?;

            let seen = on!(DevToolsProtocolEventReceivedEventHandler, |t, _s, args| {
                let m: Value = args.and_then(|a| serde_json::from_str(&get_str(|p| a.ParameterObjectAsJson(p))).ok()).unwrap_or_default();
                if let Some(state) = m["visibleSecurityState"]["securityState"].as_str() {
                    if *t.safety.borrow() != state {
                        *t.safety.borrow_mut() = state.into();
                        t.sync();
                    }
                }
            });
            w.GetDevToolsProtocolEventReceiver(&h("Security.visibleSecurityStateChanged"))?.add_DevToolsProtocolEventReceived(&seen, &mut token)?;

            w.add_PermissionRequested(&on!(PermissionRequestedEventHandler, |_t, _s, args| {
                if let Some(args) = args {
                    let kind: COREWEBVIEW2_PERMISSION_KIND = get(|p| args.PermissionKind(p));
                    if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS && !app().settings.borrow().ask_notify {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        // Not remembered, so turning the setting on again is enough.
                        if let Ok(a) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                            a.SetSavesInProfile(false)?;
                        }
                    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS || kind == COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES {
                        if let Ok(a) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                            a.SetSavesInProfile(false)?; // a yes is for now, not for good
                        }
                    }
                }
            }), &mut token)?;

            if let Ok(w) = w.cast::<ICoreWebView2_15>() {
                w.add_FaviconChanged(&on!(FaviconChangedEventHandler, |t, s, _a| {
                    if let Some(s) = s.and_then(|s| s.cast::<ICoreWebView2_15>().ok()) {
                        // Pages that count unread messages in their icon change it often; some never stop.
                        if !t.icon_due.replace(true) {
                            let me = Rc::downgrade(&t);
                            let wait = if t.icon_seen.replace(t.epoch.get()) == t.epoch.get() { 1000 } else { 0 };
                            after(wait, move || {
                                if let Some(t) = me.upgrade() {
                                    t.icon_due.set(false);
                                    t.load_icon(&s);
                                }
                            });
                        }
                    }
                }), &mut token)?;
            }

            v.ctl.add_ZoomFactorChanged(&on!(ZoomFactorChangedEventHandler, |t, s, _a| {
                if let Some(s) = s {
                    let z: f64 = get(|p| s.ZoomFactor(p));
                    // Also raised while a page loads, with a value nobody chose unless the wheel is turned just then.
                    if !t.loading.get() {
                        if (z - t.zoom.get()).abs() > 0.001 {
                            t.set_zoom(z)?;
                        }
                    } else if GetAsyncKeyState(i32::from(VK_CONTROL.0)) < 0 {
                        t.wheel.set(Some(z));
                    }
                }
            }), &mut token)?;

            v.ctl.add_GotFocus(&on!(FocusChangedEventHandler, |t, _s, _a| {
                if let Some(win) = t.win.upgrade() {
                    win.content_focused(t.id);
                }
            }), &mut token)?;

            let me = Rc::downgrade(self);
            v.ctl.add_AcceleratorKeyPressed(&crate::keys::handler(move || me.upgrade()?.win.upgrade(), true), &mut token)?;
        }
        Ok(())
    }

    fn changed(&self) {
        self.sync();
        app().session_changed();
    }

    fn on_nav_start(self: &Rc<Self>, args: &ICoreWebView2NavigationStartingEventArgs) -> Result<()> {
        unsafe {
            let url = get_str(|p| args.Uri(p));
            let kind: COREWEBVIEW2_NAVIGATION_KIND = args.cast::<ICoreWebView2NavigationStartingEventArgs3>().map(|a| get(|p| a.NavigationKind(p))).unwrap_or(COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT);
            let internal = url.starts_with("oxide:");
            if internal {
                // The browser's own pages may link to each other, whoever it is that sends this tab there.
                let linked = self.page.borrow().starts_with("oxide:") && rules::linked_page(&url);
                let asked = no_fragment(&self.internal.borrow()).trim_end_matches('/') == no_fragment(&url).trim_end_matches('/');
                // Going back or reloading returns to a page the browser opened earlier.
                if !asked && !linked && kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT {
                    return args.SetCancel(true);
                }
            }
            let redirect = get_bool(|p| args.IsRedirected(p));
            if !redirect {
                self.ours_now.set(self.ours.take());
                if self.ours_now.get() && self.fallback.borrow().is_some() {
                    self.fallback_for.set(get(|p| args.NavigationId(p)));
                }
            }
            let ours = self.ours_now.get();
            if !ours && rules::remote_file(&url) && kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT && !rules::same_server(&url, &self.page.borrow()) {
                return args.SetCancel(true);
            }
            if !ours && rules::ask_for_file(&url, &self.page.borrow()) && kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT {
                self.ask_file(&url);
                return args.SetCancel(true);
            }
            if !ours && is_web(&url) && kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT && self.stops_navigation(&url, get_bool(|p| args.IsUserInitiated(p)), redirect) {
                return args.SetCancel(true);
            }
            if !redirect {
                self.stripped.borrow_mut().clear();
            }
            // Websites get no message channel to the browser: anything they post goes nowhere. The one
            // exception is the Chrome Web Store, which can do what `store_message` allows.
            if let Some(v) = self.view() {
                v.web.Settings()?.SetIsWebMessageEnabled(internal || crx::is_store(&url))?;
            }
            self.fit_dark(&url);
            *self.pending.borrow_mut() = url;
            self.loading.set(true);
            self.asleep.set(false);
            self.sync();
            Ok(())
        }
    }

    /// The new document has replaced the old one.
    fn on_commit(self: &Rc<Self>) {
        let url = self.pending.borrow().clone();
        *self.page.borrow_mut() = url.clone();
        // The pictures of an article are still its website's, and so is what applies to them.
        let owner = if url.starts_with(READER) { self.article_at(&url).unwrap_or_default() } else { rules::owner(&url, &self.opener_page.borrow(), &self.owner.borrow()) };
        *self.owner.borrow_mut() = owner;
        if url.starts_with("oxide:") {
            self.internal.borrow_mut().clear(); // it was asked for once
        }
        if app().recording.get() == self.id {
            app().recording.set(0); // Settings is gone
        }
        self.asked_program.set(false);
        self.readable.set(url.starts_with(READER));
        self.watch_safety();
        self.epoch.set(self.epoch.get() + 1);
        self.blocked.set(0);
        self.held.borrow_mut().clear();
        self.opened.set(0);
        self.wheel.set(None);
        if is_web(&url) {
            self.settled.set(true);
        }
        self.blocked_hosts.borrow_mut().clear();
        self.blocked_urls.borrow_mut().clear();
        self.audible.set(false);
        self.store_ready.set(false);
        *self.icon.borrow_mut() = self.page_host();
        self.refresh_shielded();
        self.fit_zoom();
        let empty = self.coming.get() && url == BLANK;
        if let Some(v) = self.view() {
            // Websites without a background of their own expect white. Ours must not flash.
            let ours = self.win.upgrade().filter(|_| empty || url.starts_with("oxide:")).map(|w| w.surface.get());
            v.background(Some(ours.unwrap_or([255; 3])));
        }
        if !empty {
            self.coming.set(false);
            self.watch_paint();
            // One that asks something first, as with alert(), paints only after the answer.
            let (me, epoch, blank) = (Rc::downgrade(self), self.epoch.get(), url == BLANK);
            after(1000, move || {
                if let Some(t) = me.upgrade().filter(|t| !blank && t.visible.get() && t.epoch.get() == epoch) {
                    t.painted();
                }
            });
        }
        if self.shielded.get() && !url.starts_with("oxide:") && app().settings.borrow().cosmetic {
            let css = app().shield.page_css(&url);
            *self.exceptions.borrow_mut() = css.exceptions;
            self.generic.set(css.generic);
            if let (false, Some(v)) = (css.css.is_empty(), self.view()) {
                v.eval(&shield::inject_css_js(&css.css), |_| {});
            }
        }
        if is_web(&url) {
            let a = app();
            let st = a.settings.borrow();
            let mut own = st.hidden.get(&host_of(&url)).map(|l| crate::tools::hide_css(l)).unwrap_or_default();
            if st.light_video {
                own += crate::tools::light_css(&url);
            }
            if let (false, Some(v)) = (own.is_empty(), self.view()) {
                v.eval(&shield::inject_css_js(&own), |_| {});
            }
        }
        self.sync();
    }

    fn on_nav_done(self: &Rc<Self>, args: &ICoreWebView2NavigationCompletedEventArgs) {
        self.loading.set(false);
        if let Some(z) = self.wheel.take() {
            let _ = self.set_zoom(z);
        }
        // An address that turns out to be a download leaves the old page in place, which may be one of ours.
        if let Some(v) = self.view() {
            let ours = self.page.borrow().starts_with("oxide:") || crx::is_store(&self.page.borrow());
            let _ = unsafe { v.web.Settings().and_then(|s| s.SetIsWebMessageEnabled(ours)) };
        }
        let ok = get_bool(|p| unsafe { args.IsSuccess(p) });
        if !(self.coming.get() && ok && *self.page.borrow() == BLANK) {
            self.coming.set(false); // also if it became a download, or nothing
            self.watch_paint();
        }
        let tried = self.fallback_for.get() == get::<u64>(|p| unsafe { args.NavigationId(p) });
        if ok {
            if tried {
                *self.fallback.borrow_mut() = None;
            }
            let url = self.url.borrow().clone();
            self.record_visit(&url);
            self.hide_ads();
            self.look_for_article();
        } else {
            let why: COREWEBVIEW2_WEB_ERROR_STATUS = get(|p| unsafe { args.WebErrorStatus(p) });
            let unreachable = matches!(
                why,
                COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
                    | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                    | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
                    | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
                    | COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT
            );
            // A plain http server answers https with nonsense, which has no status of its own.
            let nonsense = why == COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN
                && args.cast::<ICoreWebView2NavigationCompletedEventArgs2>().is_ok_and(|a| get::<i32>(|p| unsafe { a.HttpStatusCode(p) }) == 0);
            // Certificate errors never fall back: that would hide an attack.
            let next = if tried && (unreachable || nonsense) { self.fallback.borrow_mut().take() } else { None };
            if let Some(u) = next {
                let t = self.clone();
                defer(move || t.go(&u));
            }
        }
        self.changed();
    }

    /// Asks the engine what it thinks of the new page's connection. The answer comes as an event.
    fn watch_safety(&self) {
        self.safety.borrow_mut().clear();
        if let Some(v) = self.view().filter(|_| is_web(&self.page.borrow())) {
            // It reports only changes, unless it is switched on anew.
            v.cdp("Security.disable", &serde_json::json!({}), |_| {});
            v.cdp("Security.enable", &serde_json::json!({}), |_| {});
        }
    }

    fn record_visit(&self, url: &str) {
        if is_web(url) && self.win.upgrade().is_some_and(|w| !w.private) {
            app().store.visit(url, &self.title.borrow());
        }
    }

    fn load_icon(self: &Rc<Self>, w: &ICoreWebView2_15) {
        let src = get_str(|p| unsafe { w.FaviconUri(p) });
        if src.is_empty() {
            return;
        }
        let (me, epoch) = (Rc::downgrade(self), self.epoch.get());
        let done = GetFaviconCompletedHandler::create(Box::new(move |_, stream| {
            if let (Some(t), Some(s)) = (me.upgrade().filter(|t| t.epoch.get() == epoch), stream) {
                let png = view::read_stream(&s, ICON_MAX);
                if !png.is_empty() && png.len() <= ICON_MAX {
                    use std::hash::{DefaultHasher, Hash, Hasher};
                    let mut hs = DefaultHasher::new();
                    png.hash(&mut hs);
                    let key = format!("{:016x}", hs.finish());
                    let page = t.page.borrow().clone();
                    if is_web(&page) && t.icon_kept.replace(epoch) != epoch && t.win.upgrade().is_some_and(|w| !w.private) {
                        app().store.set_icon(&host_of(&page), &png);
                    }
                    *t.icon.borrow_mut() = key.clone();
                    let used: HashSet<String> = app().all_tabs().iter().map(|t| t.icon.borrow().clone()).collect();
                    let a = app();
                    let mut icons = a.icons.borrow_mut();
                    icons.retain(|k, _| used.contains(k));
                    icons.insert(key, png);
                    drop(icons);
                    t.sync();
                }
            }
            Ok(())
        }));
        let _ = unsafe { w.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done) };
    }
}
