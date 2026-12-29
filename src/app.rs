//! Browser-wide state, plus the small scheduler everything on the UI thread runs through.

use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, w};

use crate::ext::Ext;
use crate::downloads::Download;
use crate::look;
use crate::shield::{self, Shield};
use crate::spaces::{self, Space};
use crate::store::{Settings, Store};
use crate::tab::Tab;
use crate::util::*;
use crate::window::Window;

pub struct App {
    pub env: ICoreWebView2Environment,
    pub dir: PathBuf,
    pub store: Store,
    pub settings: RefCell<Settings>,
    pub shield: Shield,
    pub windows: RefCell<Vec<Rc<Window>>>,
    /// All spaces, the first one first, and the one that is being deleted.
    pub spaces: RefCell<Vec<Space>>,
    pub ending: Cell<Option<i64>>,
    /// The normal (not private) profile, known once the first window has opened.
    pub profile: RefCell<Option<ICoreWebView2Profile>>,
    pub downloads: RefCell<Vec<Rc<Download>>>,
    pub keys: RefCell<crate::keys::Keys>,
    /// The tab whose Settings page waits for the keys of a new shortcut, or 0.
    pub recording: Cell<u32>,
    pub exts: RefCell<Vec<Ext>>,
    pub pending_ext: RefCell<Option<crate::ext::Pending>>,
    /// Changes when the extension prompt closes, so a download that finishes later is dropped.
    pub ext_job: Cell<u32>,
    /// The window that prompt is in.
    pub ext_win: Cell<isize>,
    /// The store extension the open prompt is about, and the one Chromium is adding.
    pub ext_asked: RefCell<Option<String>>,
    pub installing: RefCell<Option<String>>,
    pub waits: RefCell<Vec<crate::ext::Wait>>,
    pub updating: Cell<bool>,
    /// Updates that ask for more access than the user has agreed to, by extension id.
    pub ext_newer: RefCell<HashMap<String, String>>,
    pub icons: RefCell<HashMap<String, Vec<u8>>>,
    /// Zoom by site. Private windows have their own, which is never saved.
    pub zooms: RefCell<HashMap<(bool, String), f64>>,
    /// Whether the browser itself is dark right now.
    pub dark: Cell<bool>,
    /// Tabs and windows closed lately, newest last. Private windows keep their own list, which ends with them.
    pub closed: RefCell<Vec<Value>>,
    /// The session on disk is open in windows or listed under Recently closed, so it may be overwritten.
    pub session_kept: Cell<bool>,
    /// Switches for single sites set in a private window: which one, the site, and whether it is in that list.
    /// They end with the last private window and are never saved.
    pub quiet: RefCell<Vec<(String, String, bool)>>,
    /// What the bookmarks bar shows, until a bookmark changes.
    pub bar: RefCell<Option<Value>>,
    /// Counts what was typed in address bars, so late search ideas are dropped.
    pub ideas: Cell<u32>,
    pub blocked_total: Cell<u64>,
    /// Why Oxide has started again, until a toolbar has said so: "crash", or "careful" after several.
    pub restarted: Cell<Option<&'static str>>,
    /// A newer engine with its security fixes is installed. It is used once Oxide starts again.
    pub engine_waits: Cell<bool>,
    /// New versions of Oxide itself.
    pub update: crate::update::Update,
    /// The process that waits to hear that this new version works.
    pub watched: Cell<Option<u32>>,
    /// Oxide is about to start again. The windows are closed, and addresses wait for the next copy.
    pub leaving: Cell<bool>,
    engine_watch: Cell<Option<i64>>,
    pub list_status: RefCell<String>,
    next: Cell<u32>,
    session_due: Cell<bool>,
}

type Local = Box<dyn FnOnce()>;
type Remote = Box<dyn FnOnce() + Send>;
type Frame = Box<dyn FnMut() -> bool>;

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
    static LOCAL: RefCell<VecDeque<Local>> = const { RefCell::new(VecDeque::new()) };
    static TIMERS: RefCell<HashMap<usize, Local>> = RefCell::new(HashMap::new());
    static FRAMES: RefCell<HashMap<usize, Frame>> = RefCell::new(HashMap::new());
    static NEXT_TIMER: Cell<usize> = const { Cell::new(1) };
}
static REMOTE: Mutex<Vec<Remote>> = Mutex::new(Vec::new());
static MSG_WINDOW: AtomicIsize = AtomicIsize::new(0);
pub const WM_JOBS: u32 = WM_APP + 1;

pub fn try_app() -> Option<Rc<App>> {
    APP.with(|a| a.try_borrow().ok().and_then(|a| a.clone()))
}
pub fn app() -> Rc<App> {
    try_app().expect("only called on the UI thread after start-up")
}
pub fn set_app(a: Rc<App>) {
    APP.with(|s| *s.borrow_mut() = Some(a));
}
pub fn set_msg_window(h: HWND) {
    MSG_WINDOW.store(h.0 as isize, Ordering::SeqCst);
}
pub fn msg_window() -> HWND {
    HWND(MSG_WINDOW.load(Ordering::SeqCst) as *mut _)
}

/// Runs `f` on the UI thread. Callable from any thread.
pub fn post(f: impl FnOnce() + Send + 'static) {
    REMOTE.lock().unwrap().push(Box::new(f));
    unsafe {
        let _ = PostMessageW(Some(msg_window()), WM_JOBS, WPARAM(0), LPARAM(0));
    }
}

/// Runs `f` after the current event handler returns. WebView2 forbids re-entrant calls
/// from inside some of its events, so anything that creates or closes a view goes through here.
pub fn defer(f: impl FnOnce() + 'static) {
    LOCAL.with(|q| q.borrow_mut().push_back(Box::new(f)));
    unsafe {
        let _ = PostMessageW(Some(msg_window()), WM_JOBS, WPARAM(0), LPARAM(0));
    }
}

pub fn after(ms: u32, f: impl FnOnce() + 'static) {
    let id = NEXT_TIMER.with(|n| n.replace(n.get() + 1));
    TIMERS.with(|t| t.borrow_mut().insert(id, Box::new(f)));
    unsafe {
        SetTimer(Some(msg_window()), id, ms, None);
    }
}

/// How long animations take, as a factor: 0 when they are off here or in Windows.
pub fn pace() -> f64 {
    let a = app();
    let st = a.settings.borrow();
    if st.motion == "auto" {
        let mut on = BOOL(1);
        let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        if !on.as_bool() {
            return 0.0;
        }
    }
    look::pace(&st)
}

/// Calls `f` once per screen refresh with the progress from 0 to 1, slowing down towards the end.
/// The last call always gets 1. `f` returns false to stop early.
pub fn animate(ms: f64, mut f: impl FnMut(f64) -> bool + 'static) {
    let ms = ms * pace();
    if ms < 1.0 {
        f(1.0);
        return;
    }
    let id = NEXT_TIMER.with(|n| n.replace(n.get() + 1));
    let begun = Instant::now();
    FRAMES.with(|m| m.borrow_mut().insert(id, Box::new(move || {
        let t = begun.elapsed().as_secs_f64() * 1000.0 / ms;
        t < 1.0 && f(1.0 - (1.0 - t).powi(3)) || { if t >= 1.0 { f(1.0); } false }
    })));
    // 0 idle, 1 a frame is under way, 2 finished
    let at = Arc::new(AtomicU8::new(0));
    std::thread::spawn(move || {
        while at.load(Ordering::SeqCst) != 2 {
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(10));
            }
            if at.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                let at = at.clone();
                post(move || {
                    let f = FRAMES.with(|m| m.borrow_mut().remove(&id));
                    let more = f.is_some_and(|mut f| {
                        let more = f();
                        if more {
                            FRAMES.with(|m| m.borrow_mut().insert(id, f));
                        }
                        more
                    });
                    at.store(if more { 0 } else { 2 }, Ordering::SeqCst);
                });
            }
        }
    });
}

pub fn run_jobs() {
    while let Some(f) = LOCAL.with(|q| q.borrow_mut().pop_front()) {
        f();
    }
    let jobs = std::mem::take(&mut *REMOTE.lock().unwrap());
    for f in jobs {
        f();
    }
}

pub fn run_timer(id: usize) {
    unsafe {
        let _ = KillTimer(Some(msg_window()), id);
    }
    if let Some(f) = TIMERS.with(|t| t.borrow_mut().remove(&id)) {
        f();
    }
}

/// Whether a saved window holds more than the browser's own pages.
pub fn has_pages(saved: &Value) -> bool {
    spaces::rows(saved).filter_map(|r| r["tabs"].as_array()).flatten().any(|t| !t["url"].as_str().unwrap_or("").starts_with("oxide:"))
}

pub fn random_key() -> String {
    use std::hash::{BuildHasher, RandomState};
    format!("k{:016x}{:016x}", RandomState::new().hash_one(now_ms()), RandomState::new().hash_one(std::process::id()))
}

impl App {
    pub fn new(env: ICoreWebView2Environment, dir: PathBuf, store: Store, settings: Settings, shield: Shield) -> Self {
        let zooms = store.zooms().into_iter().map(|(h, z)| ((false, h), z)).collect();
        let closed = store.get("closed").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let spaces = spaces::read(store.get("spaces").as_deref());
        let total = store.get("blocked").and_then(|v| v.parse().ok()).unwrap_or(0);
        App {
            env,
            dir,
            store,
            keys: RefCell::new(crate::keys::Keys::new(&settings.keys)),
            settings: RefCell::new(settings),
            shield,
            windows: RefCell::default(),
            spaces: RefCell::new(spaces),
            ending: Cell::new(None),
            profile: RefCell::default(),
            downloads: RefCell::default(),
            recording: Cell::new(0),
            exts: RefCell::default(),
            pending_ext: RefCell::default(),
            ext_job: Cell::new(0),
            ext_win: Cell::new(0),
            ext_asked: RefCell::default(),
            installing: RefCell::default(),
            waits: RefCell::default(),
            updating: Cell::new(false),
            ext_newer: RefCell::default(),
            icons: RefCell::default(),
            zooms: RefCell::new(zooms),
            dark: Cell::new(false),
            closed: RefCell::new(closed),
            session_kept: Cell::new(false),
            quiet: RefCell::default(),
            bar: RefCell::new(None),
            ideas: Cell::new(0),
            blocked_total: Cell::new(total),
            restarted: Cell::new(None),
            engine_waits: Cell::new(false),
            update: Default::default(),
            watched: Cell::new(None),
            leaving: Cell::new(false),
            engine_watch: Cell::new(None),
            list_status: RefCell::default(),
            next: Cell::new(1),
            session_due: Cell::new(false),
        }
    }

    pub fn next_id(&self) -> u32 {
        self.next.replace(self.next.get() + 1)
    }

    pub fn engine_version(&self) -> String {
        let v = get_str(|p| unsafe { self.env.BrowserVersionString(p) });
        v.split(' ').next().unwrap_or("").to_string()
    }

    pub fn window(&self, hwnd: HWND) -> Option<Rc<Window>> {
        self.windows.borrow().iter().find(|w| w.hwnd == hwnd || w.overlay.hwnd == hwnd).cloned()
    }

    /// WebView2 updates itself beside the engine that is running, which stays in use until Oxide lets go of it.
    pub fn watch_engine(&self) {
        let mut token = 0;
        let found = NewBrowserVersionAvailableEventHandler::create(Box::new(|_, _| {
            let a = app();
            a.engine_waits.set(true);
            a.all_windows().iter().for_each(|w| w.sync());
            Ok(())
        }));
        match unsafe { self.env.add_NewBrowserVersionAvailable(&found, &mut token) } {
            Ok(()) => self.engine_watch.set(Some(token)),
            Err(e) => eprintln!("engine updates: {e}"),
        }
        if crate::guard::test_var("OXIDE_TEST_ENGINE").is_some() {
            self.engine_waits.set(true);
        }
    }

    /// Has to happen before the program ends, which would wait for the watching thread for ever.
    pub fn unwatch_engine(&self) {
        if let Some(t) = self.engine_watch.take() {
            let _ = unsafe { self.env.remove_NewBrowserVersionAvailable(t) };
        }
    }

    /// Starts a new copy, which waits for this process to end. The folder of the profile goes along only if it was on the
    /// command line: a copy that gets it there takes this for a test run, see `guard::testing`, and is never updated.
    pub fn start_again(&self, why: &str) -> bool {
        crate::update::last_try(true);
        let dir = crate::guard::testing().then(|| format!("--data-dir={}", self.dir.display()));
        std::env::current_exe().is_ok_and(|exe| std::process::Command::new(exe).arg(format!("{why}={}", std::process::id())).args(dir).spawn().is_ok())
    }

    /// Ends the engine and starts Oxide again with the same tabs, after asking if something would be lost.
    pub fn renew_engine(self: &Rc<Self>, win: &Rc<Window>) {
        let all = self.all_windows();
        let mut lost = vec![];
        if all.iter().any(|w| w.private) {
            lost.push("Private windows are closed for good.");
        }
        if self.downloads.borrow().iter().any(|d| d.unfinished()) {
            lost.push("Unfinished downloads are cancelled.");
        }
        if crate::downloads::private_scans() {
            lost.push("A private download is still being checked for viruses, and that would stop.");
        }
        let text = format!("Oxide will close and open again with your tabs. Text you typed into pages and have not sent is lost.{}{}\n\nRestart now?", if lost.is_empty() { "" } else { "\n\n" }, lost.join(" "));
        let test = ["OXIDE_TEST_ENGINE", "OXIDE_TEST_UPDATE"].into_iter().any(|v| crate::guard::test_var(v).is_some());
        if !test && unsafe { MessageBoxW(Some(win.hwnd), &h(text), w!("Oxide"), MB_YESNO | MB_ICONQUESTION) } != IDYES {
            return;
        }
        self.leaving.set(true);
        self.save_session();
        for d in self.downloads.borrow().iter() {
            d.cancel();
        }
        thread_local!(static LEFT: Cell<bool> = const { Cell::new(false) });
        // The new engine cannot use the profile before the old one has let go of it.
        let leave = || {
            if LEFT.replace(true) {
                return;
            }
            let a = app();
            let started = a.start_again("--after-update");
            unsafe { PostQuitMessage(i32::from(!started)) };
        };
        let mut token = 0;
        let ended = BrowserProcessExitedEventHandler::create(Box::new(move |_, _| {
            defer(leave);
            Ok(())
        }));
        if let Ok(env) = self.env.cast::<ICoreWebView2Environment5>() {
            let _ = unsafe { env.add_BrowserProcessExited(&ended, &mut token) };
        }
        *self.profile.borrow_mut() = None;
        crate::downloads::end_kept(true);
        // One may have been opened while the question was on the screen.
        for w in self.all_windows() {
            w.shut_views();
        }
        after(8_000, leave);
    }

    pub fn all_windows(&self) -> Vec<Rc<Window>> {
        self.windows.borrow().clone()
    }

    pub fn all_tabs(&self) -> Vec<Rc<Tab>> {
        self.all_windows().iter().flat_map(|w| w.every_tab()).collect()
    }

    pub fn send_pages(&self, msg: &Value) {
        for t in self.all_tabs() {
            t.send(msg);
        }
    }

    /// Tells every browser-owned page that something changed; pages then ask for what they show.
    pub fn notify(&self, what: &str) {
        if what == "bookmarks" {
            *self.bar.borrow_mut() = None;
        }
        let msg = json!({"type": "changed", "what": what});
        for w in self.all_windows() {
            w.overlay.send(&msg);
            for t in w.every_tab() {
                t.send(&msg);
            }
            w.sync();
        }
    }

    // ---- settings

    pub fn update_settings(self: &Rc<Self>, change: &Value) {
        let old = self.settings.borrow().clone();
        let mut new = old.clone();
        // One wrong value means the page that sent it has a bug, so none of the change is taken.
        if !new.apply(change).is_empty() {
            return;
        }
        self.settings_are(&old, new);
    }

    /// The strip at the side was dragged to another width. It was changed on the way already, so only the rest is left.
    pub fn side_changed(self: &Rc<Self>) {
        let st = self.settings.borrow().clone();
        self.settings_are(&st, st.clone());
        for w in self.all_windows() {
            w.apply_look();
        }
    }

    /// Takes over settings from a file, as far as they make sense. Returns what was used and what was not.
    pub fn import_settings(self: &Rc<Self>, saved: &Value, code_too: bool) -> Value {
        // These belong to one computer.
        let local = ["download_dir", "ntp_picture"];
        // And these could change what every page shows, or send what is typed to someone else.
        let code = ["ui_css", "shield_custom", "search_custom", "search_suggest", "suggest_live", "search_words", "hidden"];
        let mut used = saved.as_object().cloned().unwrap_or_default();
        let old = self.settings.borrow().clone();
        let now = serde_json::to_value(&old).unwrap_or_default();
        // Only what would really change is worth a word.
        let mut left: Vec<String> = if code_too { vec![] } else { code.iter().filter(|k| used.get(**k).is_some_and(|v| *v != now[**k] && *v != json!("") && *v != json!([]) && *v != json!({}) && *v != false)).map(|k| k.to_string()).collect() };
        if left.iter().any(|k| k == "search_custom") && used.get("search").is_some_and(|v| v == "custom") {
            used.remove("search"); // it would point to an address that is not taken over
        }
        used.retain(|k, _| !local.contains(&k.as_str()) && (code_too || !code.contains(&k.as_str())));
        let lowered = if code_too { vec![] } else { old.lowered_by(&used) };
        used.retain(|k, _| !lowered.contains(&k.as_str()));
        let mut new = old.clone();
        let bad = new.apply(&Value::Object(used.clone()));
        used.retain(|k, _| !bad.contains(k));
        if new.ntp_bg == "picture" && new.ntp_picture == 0 {
            new.ntp_bg = "theme".into();
        }
        self.settings_are(&old, new);
        left.extend(lowered.iter().map(|k| k.to_string()));
        json!({"applied": used.len(), "skipped": bad, "lowered": left})
    }

    /// Where the new tab page's own picture is kept.
    pub fn picture(&self) -> PathBuf {
        self.dir.join("newtab.webp")
    }

    /// Stores the picture for the new tab page, or removes it. The page has already made it a WebP of sensible size.
    pub fn set_picture(self: &Rc<Self>, data: &str) -> bool {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        if data.is_empty() {
            let _ = std::fs::remove_file(self.picture());
            self.update_settings(&json!({"ntp_picture": 0, "ntp_bg": "theme"}));
            return true;
        }
        let Ok(b) = STANDARD.decode(data) else { return false };
        let ok = b.len() < 8 << 20 && b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") && std::fs::write(self.picture(), b).is_ok();
        if ok {
            self.update_settings(&json!({"ntp_picture": now_ms(), "ntp_bg": "picture"}));
        }
        ok
    }

    /// Turns something on or off for one site: "shield", "popup" or "dark". What is set in a private window stays there.
    pub fn switch_site(self: &Rc<Self>, private: bool, what: &str, host: &str, listed: bool) {
        let host = host.trim_start_matches("www.");
        if host.is_empty() {
            return;
        }
        if private {
            self.quiet.borrow_mut().push((what.into(), host.into(), listed));
            for t in self.all_tabs().iter().filter(|t| t.private) {
                t.refresh_shielded();
                t.renew_script();
            }
            return self.fit_dark();
        }
        let mut new = self.settings.borrow().clone();
        let Some((key, list)) = new.site_list(what) else { return };
        crate::store::list_site(list, host, listed);
        let change = json!({key: list});
        self.update_settings(&change);
    }

    /// The settings as they hold in normal or in private windows.
    pub fn with_settings<T>(&self, private: bool, f: impl FnOnce(&Settings) -> T) -> T {
        let quiet = self.quiet.borrow();
        if !private || quiet.is_empty() {
            return f(&self.settings.borrow());
        }
        let mut own = self.settings.borrow().clone();
        for (what, host, listed) in quiet.iter() {
            if let Some((_, list)) = own.site_list(what) {
                crate::store::list_site(list, host, *listed);
            }
        }
        f(&own)
    }

    /// The last private window has closed. Nothing of it may show in the next one.
    pub fn end_private(&self) {
        self.quiet.borrow_mut().clear();
        self.zooms.borrow_mut().retain(|k, _| !k.0);
        let mine: Vec<_> = self.downloads.borrow_mut().extract_if(.., |d| d.private).collect();
        for d in &mine {
            d.cancel();
        }
        crate::downloads::end_kept(false);
    }

    /// Everything that has to follow when settings change.
    fn settings_are(self: &Rc<Self>, old: &Settings, new: Settings) {
        *self.settings.borrow_mut() = new.clone();
        new.save(&self.dir.join("settings.json"));
        if old.updates && !new.updates {
            self.stop_updates();
        }
        if new.theme != old.theme {
            for w in self.all_windows() {
                w.apply_theme();
            }
        }
        if new.passwords != old.passwords || new.download_dir != old.download_dir || new.theme != old.theme {
            for t in self.all_tabs() {
                t.apply_settings();
            }
        }
        if new.shield_custom != old.shield_custom {
            self.rebuild_shield();
        }
        if look::css(&new, "") != look::css(old, "") || new.ui_size != old.ui_size || new.tabs_place != old.tabs_place {
            for w in self.all_windows() {
                w.apply_look();
            }
        }
        if new.keys != old.keys {
            *self.keys.borrow_mut() = crate::keys::Keys::new(&new.keys);
            for w in self.all_windows() {
                w.tell_keys();
            }
        }
        if new.zoom != old.zoom {
            for t in self.all_tabs() {
                t.fit_zoom();
            }
        }
        if (new.dark_pages, &new.dark_off) != (old.dark_pages, &old.dark_off) {
            self.fit_dark();
        }
        if new.dark_pages && !old.dark_pages {
            // Pages that are open already were loaded without this.
            for v in self.all_tabs().iter().filter(|t| is_web(&t.url.borrow())).filter_map(|t| t.view()) {
                v.eval(&crate::view::boxes_script(), |_| {});
            }
        }
        let guards = |s: &Settings| (s.click_ads.clone(), s.shield, s.shield_allow.clone(), s.popup_allow.clone(), s.cookie_notices, s.cookie_off.clone(), s.dark_pages);
        let renew = guards(&new) != guards(old);
        for t in self.all_tabs() {
            t.refresh_shielded();
            if renew {
                t.renew_script();
            }
        }
        self.notify("settings");
    }

    pub fn fit_dark(&self) {
        for t in self.all_tabs() {
            let url = t.url.borrow().clone();
            if let (true, Some(v)) = (t.fit_dark(&url), t.view()) {
                v.eval("dispatchEvent(new Event('oxide-dark'))", |_| {}); // for boxes.js
            }
        }
    }

    // ---- blocker

    pub fn rebuild_shield(self: &Rc<Self>) {
        let dir = self.shield.dir().to_path_buf();
        let custom = self.settings.borrow().shield_custom.clone();
        let turn = self.shield.begin();
        std::thread::spawn(move || {
            let e = shield::build(&dir, &custom);
            post(move || {
                if app().shield.replace(turn, e) {
                    app().notify("shield");
                }
            });
        });
    }

    pub fn update_lists(self: &Rc<Self>, force: bool) {
        let dir = self.shield.dir().to_path_buf();
        if !force && (!self.settings.borrow().update_lists || !shield::lists_are_stale(&dir)) {
            return;
        }
        // One address that does not answer must not make Oxide ask all of them again every minute.
        let tried = self.store.get("lists_tried").and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
        if !force && (0..3_600_000).contains(&(now_ms() - tried)) {
            return;
        }
        self.store.set("lists_tried", &now_ms().to_string());
        *self.list_status.borrow_mut() = "Updating…".into();
        self.notify("shield");
        std::thread::spawn(move || {
            let r = shield::update_lists(&dir, force);
            post(move || {
                let a = app();
                *a.list_status.borrow_mut() = match &r {
                    Ok(n) if *n == shield::LISTS.len() => "Up to date".into(),
                    Ok(_) => "Some lists could not be updated".into(),
                    Err(e) => e.clone(),
                };
                if r.is_ok() {
                    a.rebuild_shield();
                }
                a.notify("shield");
            });
        });
    }

    pub fn count_blocked(&self) {
        let n = self.blocked_total.get() + 1;
        self.blocked_total.set(n);
        if n % 50 == 0 {
            self.store.set("blocked", &n.to_string());
        }
    }

    // ---- session

    pub fn session_changed(&self) {
        if !self.session_due.replace(true) {
            after(1500, || {
                app().session_due.set(false);
                app().save_session();
            });
        }
    }

    /// The first normal window opens. If the stored session is not on screen, for example because the last normal
    /// window was closed while a private one stayed, it goes to Recently closed instead of being lost.
    pub fn keep_session(&self) {
        if self.session_kept.replace(true) {
            return;
        }
        for s in self.stored_session().iter().filter(|s| has_pages(s)) {
            self.remember_closed(json!({"window": s}));
        }
    }
    fn stored_session(&self) -> Vec<Value> {
        self.store.get("session").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save_session(&self) {
        if crate::update::on_trial() {
            return; // if this version has to go again, the old one opens what it left, and what it was started with
        }
        let list: Vec<Value> = self.all_windows().iter().filter(|w| !w.private).map(|w| w.session()).collect();
        // Closing the last window must not overwrite the session it just saved.
        if !list.is_empty() {
            self.store.set("session", &Value::Array(list).to_string());
        }
        self.store.set("blocked", &self.blocked_total.get().to_string());
    }

    /// `entry` is a tab `{url, title, index}` or a window `{window: session}`.
    pub fn remember_closed(&self, mut entry: Value) {
        entry["when"] = json!(now_ms());
        let mut c = self.closed.borrow_mut();
        c.push(entry);
        if c.len() > 25 {
            c.remove(0);
        }
        drop(c);
        self.save_closed();
    }
    pub fn save_closed(&self) {
        if crate::update::on_trial() {
            return;
        }
        self.store.set("closed", &Value::Array(self.closed.borrow().clone()).to_string());
    }

    /// Removes a page from the history and from the list of closed tabs.
    pub fn forget(&self, url: &str) {
        self.store.forget(url);
        self.closed.borrow_mut().retain_mut(|c| spaces::without(c.get_mut("window"), url).unwrap_or(c["url"] != url));
        self.save_closed();
        if !self.session_kept.get() {
            // Windows that are closed but not in that list yet.
            let mut s = self.stored_session();
            s.retain_mut(|w| spaces::without(Some(w), url).unwrap_or(false));
            self.store.set("session", &Value::Array(s).to_string());
        }
        self.notify("history");
    }

    // ---- browsing data

    pub fn clear_data(self: &Rc<Self>, what: &[String], since_ms: i64) {
        let has = |k: &str| what.iter().any(|w| w == k);
        if has("sites") {
            // These have no date, so a time range does not apply to them.
            self.update_settings(&json!({"hidden": {}, "dark_off": [], "shield_allow": [], "popup_allow": [], "cookie_off": []}));
        }
        if has("sites") || has("history") && since_ms == 0 {
            // Zoom is kept by site, so the list names sites that were visited.
            self.store.clear_zooms();
            self.zooms.borrow_mut().clear();
            for t in self.all_tabs() {
                t.fit_zoom();
            }
        }
        if has("history") {
            self.store.clear_history(since_ms);
            self.closed.borrow_mut().retain(|c| c["when"].as_i64().unwrap_or(0) < since_ms);
            self.save_closed();
            if !self.session_kept.replace(true) {
                self.store.set("session", "[]"); // closed at a time nobody noted
            }
            if since_ms == 0 {
                self.icons.borrow_mut().clear();
                // Hidden shortcuts name sites that were visited.
                self.update_settings(&json!({"ntp_hidden": []}));
            }
        }
        let mut kinds = 0;
        if has("history") {
            kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0;
        }
        if has("cookies") {
            kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0;
        }
        if has("cache") {
            kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
        }
        if has("passwords") {
            kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL.0;
        }
        // Permissions go as a whole, like the other choices for single sites.
        let permissions = if has("sites") { COREWEBVIEW2_BROWSING_DATA_KINDS_SETTINGS.0 } else { 0 };
        let calls: Vec<(i32, i64)> = [(permissions, 0), (kinds, since_ms)].into_iter().filter(|c| c.0 != 0).collect();
        let (left, ok) = (Rc::new(Cell::new(calls.len() * self.usable_spaces().len())), Rc::new(Cell::new(true)));
        let finished = move |fine: bool| {
            ok.set(ok.get() && fine);
            left.set(left.get() - 1);
            if left.get() == 0 {
                app().send_pages(&json!({"type": "cleared", "ok": ok.get()}));
                app().notify("history");
            }
        };
        // In every space: whoever clears what this browser knows means all of it.
        for s in self.usable_spaces() {
            let (calls, finished) = (calls.clone(), finished.clone());
            self.with_profile(s.id, move |p| {
                let (p, guest) = match p.and_then(|(p, guest)| Ok((p.cast::<ICoreWebView2Profile2>()?, guest))) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("clear data: {e}");
                        return calls.iter().for_each(|_| finished(false));
                    }
                };
                for (kinds, since) in calls {
                    let (end, guest) = (finished.clone(), guest.clone());
                    let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
                        end(r.is_ok());
                        drop(guest);
                        Ok(())
                    }));
                    let k = COREWEBVIEW2_BROWSING_DATA_KINDS(kinds);
                    let r = unsafe {
                        if since == 0 {
                            p.ClearBrowsingData(k, &done)
                        } else {
                            p.ClearBrowsingDataInTimeRange(k, since as f64 / 1000.0, now_ms() as f64 / 1000.0, &done)
                        }
                    };
                    if let Err(e) = r {
                        eprintln!("clear data: {e}");
                        finished(false);
                    }
                }
            });
        }
    }

    // ---- housekeeping

    /// Once a minute: put long-unused background tabs to sleep and refresh old filter lists.
    pub fn tick() {
        let a = app();
        let mins = i64::from(a.settings.borrow().sleep_minutes);
        if mins > 0 {
            for w in a.all_windows() {
                let shown = w.shown();
                for t in w.every_tab().iter().filter(|t| !shown.contains(&t.id)) {
                    t.sleep_if_idle(mins * 60_000);
                }
            }
        }
        a.update_lists(false);
        a.update_exts(false);
        a.update_due();
        a.erase_spaces();
        after(60_000, App::tick);
    }
}
