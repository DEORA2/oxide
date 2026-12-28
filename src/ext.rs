//! Installing, listing and removing Chrome extensions.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::Entry as Slot;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU32, Ordering};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{E_ABORT, E_FAIL, ERROR_INVALID_STATE, RPC_E_DISCONNECTED};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::Interface;

use crate::app::{App, after, app, defer, post};
use crate::crx::{self, Manifest, Mark, News, version};
use crate::downloads;
use crate::look;
use crate::spaces::FIRST;
use crate::tab::Tab;
use crate::util::*;
use crate::view::View;
use crate::window::{Open, Window};

/// Where an installed extension's files are, by extension id. Chromium remembers the
/// extension itself; this adds what its API does not report.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Entry {
    dir: PathBuf,
    /// store or folder
    from: String,
    /// What the store holds against it. It is turned off when a mark appears, not again while the mark stays:
    /// what the user turns on after that is theirs to decide, except for malware.
    #[serde(default)]
    mark: Option<Mark>,
}
type Registry = BTreeMap<String, Entry>;
/// What another space runs of an extension.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Copy {
    dir: PathBuf,
    version: String,
    /// It was turned off there.
    #[serde(default)]
    off: bool,
}
type Copies = BTreeMap<String, Copy>;

#[derive(Clone)]
pub struct Ext {
    pub id: String,
    pub enabled: bool,
    pub from: String,
    pub mark: Option<Mark>,
    pub man: Manifest,
}

/// What the open prompt asks.
pub enum Pending {
    Add(New),
    /// To turn on this extension, as the store's page wants.
    On(String),
}
/// Unpacked and checked, waiting for the user to accept its permissions.
pub struct New {
    man: Manifest,
    /// None for a folder the user picked
    store_id: Option<String>,
}

/// A call from the store's page that gets its answer once the user has decided and Chromium has finished.
pub struct Wait {
    tab: Weak<Tab>,
    msg: Value,
    cmd: String,
    ext: String,
}

type Outcome<T> = std::result::Result<T, String>;
type Found = (Vec<News>, Vec<(Outcome<Manifest>, String)>);

/// How long the store's page has to wait after a no before it may ask again.
const PAUSE: i64 = 3000;
/// How long after an extension came to another space its welcome page may appear.
const WELCOME: i64 = 10_000;

/// What can happen to an extension in another space.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Act {
    Add,
    On,
    Off,
    Remove,
}
/// Whether the engine refused to do this to an extension in this space.
fn given_up(space: i64, id: &str, act: Act) -> bool {
    REFUSING.with(|r| r.borrow().contains(&(space, id.to_string(), act)))
}
/// Keeps the profile of a space open until its extensions are as they should be, for at most `tries` fifths of a second.
fn hold(space: i64, guest: Rc<crate::spaces::Guest>, tries: u32) {
    if tries > 0 && FOLLOWING.with(|f| f.borrow().contains_key(&space)) {
        after(200, move || hold(space, guest, tries - 1));
    }
}

/// One look at the extensions of a space, step by step. The engine lets go of it without a word if the tab whose profile
/// is used closes meanwhile. Then the next tab goes on.
struct Pass {
    space: i64,
    tidy: bool,
    done: Cell<bool>,
}
impl Pass {
    fn end(&self) {
        self.done.set(true);
        BROKEN.with(|b| b.borrow_mut().remove(&self.space));
        // Something changed while this was under way. Only this space looks again: if all did, they would keep each other
        // going for ever.
        if FOLLOWING.with(|f| f.borrow_mut().remove(&self.space)) == Some(true) {
            let space = self.space;
            defer(move || app().follow(space));
        }
    }
}
impl Drop for Pass {
    fn drop(&mut self) {
        if self.done.get() {
            return;
        }
        let space = self.space;
        FOLLOWING.with(|f| f.borrow_mut().remove(&space));
        let times = BROKEN.with(|b| {
            let mut b = b.borrow_mut();
            let n = b.entry(space).or_insert(0);
            *n += 1;
            *n
        });
        if times < 10 {
            after(500, move || app().follow(space));
        }
    }
}
/// What calls end with once their tab has closed.
fn closed(e: &windows::core::Error) -> bool {
    [E_ABORT, ERROR_INVALID_STATE.to_hresult(), RPC_E_DISCONNECTED].contains(&e.code())
}

thread_local! {
    /// How often in a row a look at a space broke off.
    static BROKEN: RefCell<HashMap<i64, u32>> = RefCell::default();
    /// Whether the list of extensions has been read from Chromium.
    static LISTED: Cell<bool> = const { Cell::new(false) };
    /// The list of extensions could not be read, and a new one was made of what lies in the folders.
    static UNREAD: Cell<bool> = const { Cell::new(false) };
    /// One download at a time, however often the store's page asks. The last wish waits for its turn.
    static LOADING: Cell<bool> = const { Cell::new(false) };
    static NEXT: RefCell<Option<(isize, String)>> = const { RefCell::new(None) };
    /// Spaces that are being brought in line, and whether to look once more after that.
    static FOLLOWING: RefCell<HashMap<i64, bool>> = RefCell::default();
    /// What the engine did not do in a space. Tried again after the next start.
    static REFUSING: RefCell<HashSet<(i64, String, Act)>> = RefCell::default();
    /// When a space last got an extension.
    static ADDED: RefCell<HashMap<i64, i64>> = RefCell::default();
    /// The engine's names for the profiles of the spaces.
    static CONTEXTS: RefCell<HashMap<String, i64>> = RefCell::default();
    /// When the user last said no to the store's page.
    static REFUSED: Cell<i64> = const { Cell::new(0) };
}

/// Runs work on a package. Whatever goes wrong inside ends as an error, so that somebody always hears of it.
fn guarded<T>(work: impl FnOnce() -> Outcome<T>) -> Outcome<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("The extension's package could not be read".into()))
}

/// What the engine itself brings along: its viewer for PDF files and a helper for the clipboard.
const HELPERS: &[&str] = &["mhjfbmdgcfjbbpaeojofohoefgiehjai", "dgiklkfkllikcanfonkcabmbdfmgleag"];

/// Deletes one of the folders Oxide made for an extension. Whatever the path says, nothing outside `root` goes.
fn wipe(root: &Path, dir: &Path) {
    if let (Ok(root), Ok(dir)) = (root.canonicalize(), dir.canonicalize()) {
        if dir != root && dir.starts_with(&root) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Downloads, checks and unpacks a store extension into a folder of its own. Runs on a worker thread.
fn fetch_ext(root: &Path, id: &str, engine: &str) -> Outcome<Manifest> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let dir = root.join(format!("staging-{}-{}", now_ms(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let r = guarded(|| {
        let data = crx::download(id, engine)?;
        let c = crx::parse(&data)?;
        if c.id != id {
            return Err("The store sent a different extension than the one requested".to_string());
        }
        crx::unpack(&c, &dir)?;
        Manifest::read(&dir)
    });
    if r.is_err() {
        wipe(root, &dir);
    }
    r
}

/// A tab for an extension, in the space it runs in. Extensions have no part in private windows.
pub fn open_tab(url: &str, space: i64) {
    let a = app();
    if a.just_followed(space) {
        return;
    }
    let all = a.all_windows();
    let front = unsafe { GetForegroundWindow() };
    if let Some(w) = all.iter().filter(|w| !w.private).max_by_key(|w| (w.space.get() == space, w.hwnd == front)) {
        w.new_tab_in(space, url, Open::Front);
    }
}

/// The same for one the user is about to be asked about. The store may hold something against it.
fn fetch_new(root: &Path, id: &str, engine: &str) -> Outcome<Manifest> {
    let news = guarded(|| crx::latest(&[(id.to_string(), "0".to_string())], engine))?;
    if news.iter().any(|n| n.id == id && n.mark == Some(Mark::Malware)) {
        return Err(MALWARE.into());
    }
    fetch_ext(root, id, engine)
}
const MALWARE: &str = "The Chrome Web Store removed this extension as malware";

/// Pages that extensions open from their background end up in a tab of the engine's own, which nobody can see and
/// which keeps the engine running after Oxide has closed. This moves them to a tab of Oxide.
pub fn adopt_tabs(view: &View) {
    // Every toolbar hears of every page; the first one takes it.
    thread_local!(static TAKEN: RefCell<HashSet<String>> = RefCell::default());
    let v = view.clone();
    let listen = || unsafe {
        let mut token = 0;
        view.web.GetDevToolsProtocolEventReceiver(&h("Target.targetCreated"))?.add_DevToolsProtocolEventReceived(
            &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let m: Value = serde_json::from_str(&get_str(|p| args.ParameterObjectAsJson(p))).unwrap_or_default();
                let t = &m["targetInfo"];
                let (id, url) = (t["targetId"].as_str().unwrap_or(""), t["url"].as_str().unwrap_or(""));
                // Oxide's own views and pop-ups of pages start without an address, prepared pages have a subtype.
                let theirs = t["type"] == "page" && t["attached"] == false && t["openerId"].is_null() && t["subtype"].is_null();
                if theirs && (url.starts_with("oxide:") || url.starts_with("file:")) {
                    let (v, id) = (v.clone(), id.to_string());
                    defer(move || v.cdp("Target.closeTarget", &json!({"targetId": id}), |_| {}));
                } else if theirs && (is_web(url) || url.starts_with("chrome-extension://")) && TAKEN.with(|a| a.borrow_mut().insert(id.into())) {
                    let (v, id, url) = (v.clone(), id.to_string(), url.to_string());
                    let space = t["browserContextId"].as_str().and_then(|c| CONTEXTS.with(|x| x.borrow().get(c).copied())).unwrap_or(FIRST);
                    defer(move || {
                        v.cdp("Target.closeTarget", &json!({"targetId": id}), |_| {});
                        open_tab(&url, space);
                    });
                }
                Ok(())
            })),
            &mut token,
        )
    };
    if let Err(e) = listen() {
        eprintln!("extension tabs: {e}");
    }
    view.cdp("Target.setDiscoverTargets", &json!({"discover": true, "filter": [{"type": "page"}]}), |_| {});
}

/// A path for one line, with the middle left out if it is long: both ends say where it is.
fn middle(path: &str) -> String {
    let c: Vec<char> = plain(path).chars().collect();
    if c.len() <= 70 { c.iter().collect() } else { format!("{}…{}", c[..24].iter().collect::<String>(), c[c.len() - 45..].iter().collect::<String>()) }
}

const CHANGED: &str = "Its files changed after you were asked. Try again, and do not add it if this happens twice.";

impl App {
    fn ext_root(&self) -> PathBuf {
        self.dir.join("extensions")
    }
    fn registry(&self) -> Registry {
        let at = self.ext_root().join("registry.json");
        for n in 0..6 {
            match std::fs::read(&at) {
                Ok(b) => {
                    return serde_json::from_slice(&b).unwrap_or_else(|_| {
                        let r = self.rebuilt();
                        let _ = std::fs::rename(&at, self.damaged());
                        self.save_registry(&r);
                        r
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Registry::default(),
                // Another program may have it open for a moment.
                Err(_) if n < 5 => std::thread::sleep(std::time::Duration::from_millis(40)),
                Err(_) => {}
            }
        }
        UNREAD.set(true);
        self.rebuilt()
    }
    /// Where a list that could not be read is kept. While it is there, what runs without an entry gets one.
    fn damaged(&self) -> PathBuf {
        self.ext_root().join("registry.damaged.json")
    }
    /// The list was damaged, for example by a power cut. Extensions from the store lie in `<id>/<number>/`, the newest
    /// last. Without an entry they would run on unseen.
    fn rebuilt(&self) -> Registry {
        let mut out = Registry::new();
        for e in std::fs::read_dir(self.ext_root()).into_iter().flatten().flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            let newest = std::fs::read_dir(e.path()).into_iter().flatten().flatten().filter(|d| d.path().join("manifest.json").is_file()).max_by_key(|d| d.metadata().and_then(|m| m.modified()).ok());
            if let Some(d) = newest.filter(|_| id.len() == 32) {
                out.insert(id, Entry { dir: d.path(), from: "store".into(), mark: None });
            }
        }
        out
    }
    fn save_registry(&self, r: &Registry) {
        let _ = std::fs::create_dir_all(self.ext_root());
        if let Ok(b) = serde_json::to_vec_pretty(r) {
            // In one step, so that a power cut leaves either the old list or the new one.
            let (new, at) = (self.ext_root().join("registry.tmp"), self.ext_root().join("registry.json"));
            if UNREAD.take() {
                let _ = std::fs::rename(&at, self.damaged()); // this one was made without it
            }
            let _ = std::fs::write(&new, b).and_then(|_| std::fs::rename(&new, &at));
        }
    }
    /// Where the engine loads an extension from that was added from a folder, by its own notes.
    fn engine_folder_of(&self, id: &str) -> Option<PathBuf> {
        let profile = self.profile.borrow().as_ref().map(|p| get_str(|s| unsafe { p.ProfilePath(s) }))?;
        ["Secure Preferences", "Preferences"].iter().find_map(|f| {
            let all: serde_json::Value = serde_json::from_slice(&std::fs::read(Path::new(&profile).join(f)).ok()?).ok()?;
            let dir = PathBuf::from(all["extensions"]["settings"][id]["path"].as_str()?);
            (dir.is_absolute() && Manifest::read(&dir).is_ok()).then_some(dir)
        })
    }
    fn profile7(&self) -> Option<ICoreWebView2Profile7> {
        self.profile.borrow().as_ref().and_then(|p| p.cast().ok())
    }

    /// Re-reads the installed extensions from Chromium.
    pub fn refresh_exts(self: &Rc<Self>) {
        let Some(p) = self.profile7() else { return };
        let done = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(|r, list| {
            let a = app();
            if let (Ok(()), Some(list)) = (r, list) {
                let mut reg = a.registry();
                let mut out = vec![];
                let n: u32 = get(|p| unsafe { list.Count(p) });
                let (mut found, damaged) = (false, a.damaged().exists());
                for i in 0..n {
                    let Ok(x) = (unsafe { list.GetValueAtIndex(i) }) else { continue };
                    let id = get_str(|p| unsafe { x.Id(p) });
                    // Chromium's own helpers, such as the PDF viewer, are listed too. Skip them.
                    if damaged && !reg.contains_key(&id) && !HELPERS.contains(&id.as_str()) {
                        reg.insert(id.clone(), Entry { dir: a.engine_folder_of(&id).unwrap_or_default(), from: "folder".into(), mark: None });
                        found = true;
                    }
                    let Some(e) = reg.get(&id) else { continue };
                    // One that runs is listed in any case, so that it can be turned off.
                    let man = Some(&e.dir).filter(|d| d.is_absolute()).and_then(|d| Manifest::read(d).ok()).unwrap_or_else(|| Manifest { dir: e.dir.clone(), name: crx::shorten(&get_str(|p| unsafe { x.Name(p) }), 75), ..Manifest::default() });
                    out.push(Ext { id, enabled: get_bool(|p| unsafe { x.IsEnabled(p) }), from: e.from.clone(), mark: e.mark, man });
                }
                if found {
                    a.save_registry(&reg);
                }
                out.sort_by_key(|e| e.man.name.to_lowercase());
                *a.exts.borrow_mut() = out;
                LISTED.set(true);
                a.notify("extensions");
                a.tell_store();
                a.follow_all();
            }
            Ok(())
        }));
        unsafe {
            if let Err(e) = p.GetBrowserExtensions(&done) {
                eprintln!("list extensions: {e}");
            }
        }
    }

    /// Finds one installed extension and hands it to `f`.
    fn with_ext(&self, id: &str, f: impl FnOnce(&ICoreWebView2BrowserExtension) + 'static) {
        let id = id.to_string();
        let done = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
            if let Some(list) = list {
                let n: u32 = get(|p| unsafe { list.Count(p) });
                for i in 0..n {
                    if let Ok(x) = unsafe { list.GetValueAtIndex(i) } {
                        if get_str(|p| unsafe { x.Id(p) }) == id {
                            f(&x);
                            break;
                        }
                    }
                }
            }
            Ok(())
        }));
        if let Some(p) = self.profile7() {
            let _ = unsafe { p.GetBrowserExtensions(&done) };
        }
    }

    pub fn enable_ext(&self, id: &str, on: bool) {
        if on && self.registry().get(id).is_some_and(|e| e.mark == Some(Mark::Malware)) {
            return self.notify("extensions"); // puts the switch back
        }
        self.with_ext(id, move |x| {
            let done = BrowserExtensionEnableCompletedHandler::create(Box::new(|_| {
                app().refresh_exts();
                Ok(())
            }));
            let _ = unsafe { x.Enable(on, &done) };
        });
    }

    pub fn remove_ext(&self, id: &str) {
        let key = id.to_string();
        self.with_ext(id, move |x| {
            let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |r| {
                let a = app();
                if r.is_ok() {
                    let mut reg = a.registry();
                    if let Some(e) = reg.remove(&key) {
                        a.save_registry(&reg);
                        a.discard(&e);
                    }
                }
                a.refresh_exts();
                Ok(())
            }));
            let _ = unsafe { x.Remove(&done) };
        });
    }

    /// Deletes files we unpacked ourselves. A folder the user picked is theirs and is never touched. Neither is one
    /// that some space still runs the extension from; the last one to move on deletes it.
    fn discard(&self, e: &Entry) {
        let used = || self.registry().values().any(|x| x.dir == e.dir) || self.spaces.borrow().iter().any(|s| self.copies(s.id).values().any(|c| c.dir == e.dir));
        if e.from == "store" && !used() {
            wipe(&self.ext_root(), &e.dir);
        }
    }

    // ---- the other spaces

    /// What a space other than the first one has of the extensions.
    fn copies(&self, space: i64) -> Copies {
        self.store.get(&format!("exts:{space}")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    /// Notes what a space has, and cleans up behind it.
    fn note_copy(&self, space: i64, id: &str, now: Option<Copy>) {
        let mut all = self.copies(space);
        let old = match &now {
            Some(c) => all.insert(id.into(), c.clone()),
            None => all.remove(id),
        };
        self.store.set(&format!("exts:{space}"), &json!(all).to_string());
        if let Some(o) = old.filter(|o| now.is_none_or(|n| n.dir != o.dir) && o.dir.starts_with(self.ext_root())) {
            self.discard(&Entry { dir: o.dir, from: "store".into(), mark: None });
        }
    }
    /// A space is gone, and what it had of the extensions with it.
    pub fn forget_exts_of(&self, space: i64) {
        for id in self.copies(space).keys() {
            self.note_copy(space, id, None);
        }
        self.store.unset(&format!("exts:{space}"));
    }

    /// The first space decides which extensions there are and which are on. The others follow, each as soon as it has a
    /// page open. Every one of them has the extension's data to itself.
    fn follow_all(self: &Rc<Self>) {
        for s in self.usable_spaces() {
            self.follow(s.id);
        }
    }
    fn follow(self: &Rc<Self>, space: i64) {
        if space == FIRST || !self.usable_spaces().iter().any(|s| s.id == space) {
            return;
        }
        if let Some(p) = self.all_tabs().iter().filter(|t| !t.private && t.space == space).find_map(|t| t.view()?.profile()) {
            return self.follow_exts(space, &p, false);
        }
        // What was removed or turned off must not wait until somebody opens the space: it would run there first.
        if self.unwanted_in(space) {
            self.with_profile(space, move |p| match p {
                Ok((p, guest)) => {
                    app().follow_exts(space, &p, true);
                    hold(space, guest, 50);
                }
                Err(e) => eprintln!("extensions of a closed space: {e}"),
            });
        }
    }
    /// Which extensions run: those that are on, unless the store has found one to be malware.
    fn running(&self) -> HashSet<String> {
        let reg = self.registry();
        let bad = |id: &str| reg.get(id).is_some_and(|e| e.mark == Some(Mark::Malware));
        self.exts.borrow().iter().filter(|e| e.enabled && !bad(&e.id)).map(|e| e.id.clone()).collect()
    }
    /// Whether a space may still run one that is gone or off.
    fn unwanted_in(&self, space: i64) -> bool {
        let (on, exts) = (self.running(), self.exts.borrow());
        self.copies(space).iter().any(|(id, c)| match exts.iter().any(|e| e.id == *id) {
            true => !on.contains(id) && !c.off && !given_up(space, id, Act::Off),
            false => !given_up(space, id, Act::Remove),
        })
    }

    /// With `tidy`, a space only loses what it should not have. Nothing new comes to one that nobody looks at.
    pub fn follow_exts(self: &Rc<Self>, space: i64, p: &ICoreWebView2Profile, tidy: bool) {
        if space == FIRST || !LISTED.get() {
            return; // the list is on its way, and all follow when it arrives
        }
        let Ok(p) = p.cast::<ICoreWebView2Profile7>() else { return };
        let busy = FOLLOWING.with(|f| match f.borrow_mut().entry(space) {
            Slot::Occupied(mut e) => { e.insert(true); true }
            Slot::Vacant(e) => { e.insert(false); false }
        });
        if !busy {
            self.follow_step(p, 0, Rc::new(Pass { space, tidy, done: Cell::new(false) }));
        }
    }

    /// Looks at what the space has and does the first thing that is missing, until nothing is.
    fn follow_step(self: &Rc<Self>, p: ICoreWebView2Profile7, step: usize, pass: Rc<Pass>) {
        let space = pass.space;
        let me = p.clone();
        let done = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |r, list| {
            let (a, p) = (app(), me);
            let list = match (r, list) {
                (Ok(()), Some(list)) => list,
                (Err(e), _) if closed(&e) => return Ok(()),
                _ => return Ok(pass.end()),
            };
            let n: u32 = get(|p| unsafe { list.Count(p) });
            let have: Vec<_> = (0..n).filter_map(|i| unsafe { list.GetValueAtIndex(i) }.ok()).map(|x| (get_str(|p| unsafe { x.Id(p) }), get_bool(|p| unsafe { x.IsEnabled(p) }), x)).collect();
            let on = p.clone();
            let this = pass.clone();
            let next = move |r: windows::core::Result<()>, id: &str, act: Act| {
                if let Err(e) = r {
                    if closed(&e) {
                        return;
                    }
                    eprintln!("extension {id} in another space did not follow: {e}");
                    REFUSING.with(|r| r.borrow_mut().insert((space, id.to_string(), act)));
                }
                let (p, pass) = (on.clone(), this.clone());
                // Each step changes something, and each extension needs three at most.
                defer(move || if step < 200 { app().follow_step(p, step + 1, pass) } else { pass.end() });
            };
            let given_up = |id: &str, act: Act| given_up(space, id, act);
            let (exts, copies, running) = (a.exts.borrow().clone(), a.copies(space), a.running());
            // Those that came from Oxide and are no longer wanted.
            for (id, _, x) in have.iter().filter(|h| copies.contains_key(&h.0) && !exts.iter().any(|e| e.id == h.0) && !given_up(&h.0, Act::Remove)) {
                let (id, next) = (id.clone(), next.clone());
                let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |r| {
                    if r.is_ok() {
                        app().note_copy(space, &id, None);
                    }
                    Ok(next(r, &id, Act::Remove))
                }));
                if unsafe { x.Remove(&done) }.is_ok() {
                    return Ok(());
                }
            }
            for id in copies.keys().filter(|id| !have.iter().any(|h| h.0 == **id) && !exts.iter().any(|e| e.id == **id)) {
                a.note_copy(space, id, None);
            }
            // Then those that are off, whatever version it is. They do not come to a space that has never had them.
            let turn = |id: &str, x: &ICoreWebView2BrowserExtension, c: Copy, on: bool| {
                let (id, next) = (id.to_string(), next.clone());
                let done = BrowserExtensionEnableCompletedHandler::create(Box::new(move |r| {
                    if r.is_ok() {
                        app().note_copy(space, &id, Some(Copy { off: !on, ..c.clone() }));
                    }
                    Ok(next(r, &id, if on { Act::On } else { Act::Off }))
                }));
                unsafe { x.Enable(on, &done) }.is_ok()
            };
            for e in exts.iter().filter(|e| !running.contains(&e.id) && !given_up(&e.id, Act::Off)) {
                let copy = copies.get(&e.id).cloned();
                match have.iter().find(|h| h.0 == e.id) {
                    Some((id, true, x)) => {
                        let c = copy.unwrap_or_else(|| Copy { dir: e.man.dir.clone(), version: e.man.version.clone(), off: false });
                        if turn(id, x, c, false) {
                            return Ok(());
                        }
                    }
                    _ => if let Some(c) = copy.filter(|c| !c.off) {
                        a.note_copy(space, &e.id, Some(Copy { off: true, ..c }));
                    },
                }
            }
            if pass.tidy {
                return Ok(pass.end());
            }
            for e in exts.iter().filter(|e| running.contains(&e.id)) {
                let want = Copy { dir: e.man.dir.clone(), version: e.man.version.clone(), off: false };
                match have.iter().find(|h| h.0 == e.id) {
                    Some((id, on, x)) if copies.get(id).is_some_and(|c| c.dir == want.dir && c.version == want.version) => {
                        if *on {
                            if copies.get(id) != Some(&want) {
                                a.note_copy(space, id, Some(want));
                            }
                            continue;
                        }
                        if !given_up(id, Act::On) && turn(id, x, want, true) {
                            return Ok(());
                        }
                    }
                    _ if given_up(&e.id, Act::Add) => {}
                    _ => {
                        // Noted before, so that none can run there without a note.
                        a.note_copy(space, &e.id, Some(want));
                        ADDED.with(|x| x.borrow_mut().insert(space, now_ms()));
                        let (id, next) = (e.id.clone(), next.clone());
                        let done = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |r, x| {
                            let same = x.is_some_and(|x| get_str(|p| unsafe { x.Id(p) }) == id);
                            Ok(next(if same { r } else { r.and(Err(E_FAIL.into())) }, &id, Act::Add))
                        }));
                        if unsafe { p.AddBrowserExtension(&h(e.man.dir.to_string_lossy()), &done) }.is_ok() {
                            return Ok(());
                        }
                    }
                }
            }
            Ok(pass.end())
        }));
        let _ = unsafe { p.GetBrowserExtensions(&done) };
    }
    /// Extensions like to open a page when they are added. The user has seen it in the first space already. The engine
    /// makes it look like a click in the page that happens to be open.
    pub fn just_followed(&self, space: i64) -> bool {
        ADDED.with(|a| a.borrow().get(&space).is_some_and(|at| now_ms() - at < WELCOME))
    }

    /// The first page of a space has opened.
    pub fn space_opened(self: &Rc<Self>, space: i64, v: &View) {
        // The engine's own name for the profile, by which `adopt_tabs` knows where a page belongs.
        v.cdp("Target.getTargetInfo", &json!({}), move |r| {
            if let Some(c) = r.as_ref().and_then(|r| r["targetInfo"]["browserContextId"].as_str()) {
                CONTEXTS.with(|x| x.borrow_mut().insert(c.into(), space));
            }
        });
        if let Some(p) = v.profile() {
            self.follow_exts(space, &p, false);
        }
    }

    pub fn clean_staging(&self) {
        for f in std::fs::read_dir(self.ext_root()).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with("staging-") {
                wipe(&self.ext_root(), &f.path());
            }
        }
    }

    /// What is installed. Right after the start Chromium has not said so yet, then our own list has to do.
    fn installed(&self) -> Vec<Ext> {
        if LISTED.get() {
            return self.exts.borrow().clone();
        }
        let known = |(id, e): (String, Entry)| Some(Ext { id, enabled: true, from: e.from, mark: e.mark, man: Manifest::read(&e.dir).ok()? });
        self.registry().into_iter().filter_map(known).collect()
    }

    /// The installed extension that this one would replace, or why it may not.
    fn replaces(&self, m: &Manifest, store_id: Option<&str>) -> Outcome<Option<Ext>> {
        let same = |e: &Ext| store_id.or(m.id.as_deref()).map_or(e.man.dir == m.dir, |id| e.id == id);
        let Some(old) = self.installed().into_iter().find(same) else { return Ok(None) };
        if store_id.is_none() && old.from == "store" {
            return Err(format!("It gives itself the identity of “{}”, which you have from the Chrome Web Store. Remove {0} first if you want to replace it.", old.man.name));
        }
        if store_id.is_some() && version(&m.version) < version(&old.man.version) {
            return Err(format!("The store sent version {}, which is older than the {} you have", m.version, old.man.version));
        }
        Ok(Some(old))
    }

    /// Downloads and checks a store extension, then asks the user. Nothing is installed yet.
    pub fn prepare_store_ext(self: &Rc<Self>, win: &Rc<Window>, id: &str) {
        self.ask_in(win);
        *self.ext_asked.borrow_mut() = Some(id.into());
        let bad = self.registry().get(id).is_some_and(|e| e.mark == Some(Mark::Malware));
        if bad || !crx::valid_id(id) {
            let why = if bad { MALWARE } else { "That is not an extension id" };
            return self.prepared(win.hwnd.0 as isize, Err(why.into()), Some(id.into()));
        }
        win.show_install(json!({"state": "loading"}));
        NEXT.set(Some((win.hwnd.0 as isize, id.into())));
        self.load_next();
    }

    fn load_next(self: &Rc<Self>) {
        if LOADING.get() {
            return;
        }
        let Some((hwnd, id)) = NEXT.take() else { return };
        LOADING.set(true);
        let (root, ver, job) = (self.ext_root(), self.engine_version(), self.ext_job.get());
        std::thread::spawn(move || {
            let r = fetch_new(&root, &id, &ver);
            post(move || {
                let a = app();
                LOADING.set(false);
                if a.ext_job.get() == job {
                    a.prepared(hwnd, r, Some(id));
                } else if let Ok(m) = r {
                    wipe(&root, &m.dir); // the prompt was closed meanwhile
                }
                a.load_next();
            });
        });
    }

    pub fn prepare_folder_ext(self: &Rc<Self>, win: &Rc<Window>, dir: &Path) {
        self.ask_in(win);
        let far = downloads::remote(dir);
        let r = if far { Err("This folder is on another computer. Copy it to this one first.".into()) } else { Manifest::read(dir) };
        self.prepared(win.hwnd.0 as isize, r, None);
    }

    fn prepared(self: &Rc<Self>, hwnd: isize, r: Outcome<Manifest>, store_id: Option<String>) {
        let win = self.all_windows().into_iter().find(|w| w.hwnd.0 as isize == hwnd);
        let r = r.and_then(|man| {
            let old = self.replaces(&man, store_id.as_deref());
            let was = old.as_ref().ok().and_then(Option::as_ref).map(|o| &o.man);
            let theme = man.theme.as_ref().map(|t| look::preview(&look::read_theme(&man.name, t)));
            let info = json!({"state": "ready", "name": man.name, "theme": theme, "version": man.version, "description": man.description, "old": was.map(|m| &m.version),
                "permissions": man.lines(was), "later": man.later, "mv": man.mv, "icon": man.icon.is_some(),
                "folder": store_id.is_none().then(|| middle(&man.dir.to_string_lossy())), "id": man.id.as_ref().filter(|_| store_id.is_none())});
            // From here on closing the prompt deletes what was unpacked.
            *self.pending_ext.borrow_mut() = Some(Pending::Add(New { man, store_id }));
            old.map(|_| info)
        });
        let info = r.unwrap_or_else(|e| {
            self.cancel_ext();
            json!({"state": "error", "error": e})
        });
        match win {
            Some(w) => w.show_install(info),
            None => self.cancel_ext(),
        }
    }

    pub fn pending_icon(&self) -> Option<PathBuf> {
        match &*self.pending_ext.borrow() {
            Some(Pending::Add(p)) => p.man.icon.clone(),
            _ => None,
        }
    }

    /// Ends the question that is open, wherever it is, because `win` is about to ask one.
    fn ask_in(&self, win: &Rc<Window>) {
        self.cancel_ext();
        let was = self.ext_win.replace(win.hwnd.0 as isize);
        if let Some(w) = self.all_windows().into_iter().find(|w| w.hwnd.0 as isize == was && w.hwnd != win.hwnd && w.overlay_kind() == "install") {
            w.hide_overlay();
        }
    }

    /// The prompt was closed, or something else takes its place.
    pub fn cancel_ext(&self) {
        self.ext_job.set(self.ext_job.get() + 1);
        NEXT.set(None);
        if let Some(Pending::Add(p)) = self.pending_ext.take() {
            if p.store_id.is_some() {
                wipe(&self.ext_root(), &p.man.dir);
            }
        }
        if let Some(id) = self.ext_asked.take() {
            if self.answer(&id, &["store.begin", "store.enable", "store.remove"], json!(false)) {
                REFUSED.set(now_ms());
            }
        }
    }

    /// The user accepted what the prompt asked.
    pub fn confirm_ext(self: &Rc<Self>, win: &Rc<Window>) {
        let p = match self.pending_ext.take() {
            Some(Pending::Add(p)) => p,
            Some(Pending::On(id)) => {
                self.ext_asked.take();
                self.enable_ext(&id, true);
                return win.hide_overlay();
            }
            None => return,
        };
        self.ext_asked.take();
        if let Some(theme) = &p.man.theme {
            let t = look::read_theme(&p.man.name, theme);
            self.update_settings(&json!({"palette": "store", "store_theme": t, "accent": ""}));
            win.show_install(json!({"state": "done", "name": p.man.name, "theme": look::preview(&t)}));
            if let Some(id) = &p.store_id {
                wipe(&self.ext_root(), &p.man.dir);
                self.answer(id, &["store.begin"], json!(true));
            }
            return;
        }
        let (name, has_button) = (p.man.name.clone(), p.man.popup.is_some() || p.man.options.is_some());
        win.show_install(json!({"state": "installing", "name": name}));
        let (w, id) = (win.clone(), p.store_id.clone());
        self.add_ext(p, move |r| {
            let info = match r {
                Ok(id) => json!({"state": "done", "name": name, "id": id, "button": has_button}),
                Err(e) => {
                    if let Some(id) = &id {
                        app().answer(id, &["store.begin", "store.finish"], json!(false));
                    }
                    json!({"state": "error", "error": e})
                }
            };
            w.show_install(info);
        });
        if let Some(id) = &self.installing.borrow().clone() {
            self.answer(id, &["store.begin"], json!(true));
        }
    }

    /// Hands an unpacked extension to Chromium. `done` gets its id.
    fn add_ext(self: &Rc<Self>, p: New, done: impl FnOnce(Outcome<String>) + 'static) {
        let (mut man, root) = (p.man, self.ext_root());
        // Asked again, because another update or folder may have come in between.
        if let Err(e) = self.replaces(&man, p.store_id.as_deref()) {
            if p.store_id.is_some() {
                wipe(&root, &man.dir);
            }
            return done(Err(e));
        }
        if let Some(id) = &p.store_id {
            // Nothing from the package goes into this path.
            let to = root.join(id).join(now_ms().to_string());
            let moved = std::fs::create_dir_all(root.join(id)).and_then(|_| {
                // A virus scanner may hold new files for a moment.
                (0..8).find_map(|n| {
                    std::thread::sleep(std::time::Duration::from_millis(if n == 0 { 0 } else { 120 }));
                    match std::fs::rename(&man.dir, &to) {
                        Err(_) if n < 7 => None,
                        r => Some(r),
                    }
                }).unwrap_or(Ok(()))
            });
            if let Err(e) = moved {
                wipe(&root, &man.dir);
                return done(Err(format!("Could not save the extension: {e}")));
            }
            man.dir = to;
        }
        let dir = man.dir.clone();
        let mark = p.store_id.as_ref().and_then(|id| self.registry().get(id).and_then(|e| e.mark));
        let entry = Entry { dir: dir.clone(), from: if p.store_id.is_some() { "store" } else { "folder" }.into(), mark };
        // What the user agreed to has to be what Chromium gets.
        if !crx::unchanged(&man) {
            self.discard(&entry);
            return done(Err(CHANGED.into()));
        }
        *self.installing.borrow_mut() = p.store_id.clone();
        let off = p.store_id.as_ref().is_some_and(|id| self.exts.borrow().iter().any(|e| &e.id == id && !e.enabled));
        let expected = p.store_id.or(man.id.clone());
        let done = Rc::new(Cell::new(Some(done)));
        let finish = done.clone();
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |r, x| {
            let a = app();
            *a.installing.borrow_mut() = None;
            let out = match (r, x) {
                (Ok(()), Some(x)) => {
                    let id = get_str(|p| unsafe { x.Id(p) });
                    let mut reg = a.registry();
                    let old = reg.insert(id.clone(), entry.clone()).filter(|o| o.dir != entry.dir);
                    a.save_registry(&reg);
                    if let Some(old) = old {
                        a.discard(&old);
                    }
                    if expected.is_some_and(|e| e != id) || !crx::unchanged(&man) {
                        a.remove_ext(&id);
                        Err(CHANGED.into())
                    } else {
                        if off { a.enable_ext(&id, false) } else { a.refresh_exts() }
                        Ok(id)
                    }
                }
                (r, _) => {
                    a.discard(&entry);
                    let why = r.err().map(|e| e.message()).unwrap_or_default();
                    // Chromium adds files of its own inside the folder and reports a misleading error if a path gets too long.
                    let long = entry.dir.as_os_str().len();
                    Err(if long > 180 {
                        format!("The folder's path is too long ({long} characters). Move it somewhere shorter, such as C:\\Extensions, and try again.")
                    } else {
                        format!("Chromium did not accept this extension. {why}")
                    })
                }
            };
            if let Some(f) = finish.take() {
                f(out);
            }
            Ok(())
        }));
        let r = match self.profile7() {
            Some(p) => unsafe { p.AddBrowserExtension(&h(dir.to_string_lossy()), &handler) },
            None => Err(windows::Win32::Foundation::E_NOINTERFACE.into()),
        };
        if let Err(e) = r {
            *self.installing.borrow_mut() = None;
            if let Some(f) = done.take() {
                f(Err(format!("Extensions are not available: {}", e.message())));
            }
        }
    }

    // ---- the Chrome Web Store's own page

    /// Whether the store's page may put a question to the user: from the tab in front, one at a time, and not right
    /// after a no. A page can call at any moment, and no click has to come before.
    fn may_ask(&self, win: &Window, tab: &Tab) -> bool {
        let busy = self.ext_asked.borrow().is_some() || self.pending_ext.borrow().is_some();
        let soon = now_ms() - REFUSED.get() < PAUSE;
        if soon && !busy && win.active.get() == tab.id {
            win.note("Wait a moment, then press the button again");
        }
        !busy && !soon && win.active.get() == tab.id
    }

    /// Requests from ui/store.js. The caller has checked that they come from the store.
    pub fn store_message(self: &Rc<Self>, win: &Rc<Window>, tab: &Rc<Tab>, text: &str) {
        let Ok(m) = serde_json::from_str::<Value>(text) else { return };
        let (cmd, msg) = (m["cmd"].as_str().unwrap_or(""), m["id"].clone());
        let ext = m["args"]["id"].as_str().filter(|i| crx::valid_id(i)).unwrap_or("").to_string();
        let have = self.exts.borrow().iter().find(|e| e.id == ext).cloned();
        let wait = || self.waits.borrow_mut().push(Wait { tab: Rc::downgrade(tab), msg: msg.clone(), cmd: cmd.into(), ext: ext.clone() });
        let reply = |data: Value| tab.send_store(&json!({"re": msg, "data": data}));
        match cmd {
            "store.ready" => {
                tab.store_ready.set(true);
                win.sync();
            }
            "store.list" => reply(self.store_list()),
            _ if ext.is_empty() => reply(json!(false)),
            "store.begin" => {
                if !self.may_ask(win, tab) {
                    return reply(json!(false));
                }
                wait();
                self.prepare_store_ext(win, &ext);
            }
            "store.finish" => {
                if self.installing.borrow().as_ref() == Some(&ext) { wait() } else { reply(json!(true)) }
            }
            "store.enable" => {
                let on = m["args"]["on"] == true;
                match have {
                    Some(e) if e.enabled == on => reply(json!(true)),
                    Some(e) if !on && win.active.get() == tab.id => {
                        self.enable_ext(&ext, false);
                        win.note(&format!("“{}” was turned off by the store's page", e.man.name));
                        reply(json!(true));
                    }
                    Some(e) if on && e.mark != Some(Mark::Malware) && self.may_ask(win, tab) => {
                        self.ask_in(win);
                        *self.ext_asked.borrow_mut() = Some(ext.clone());
                        *self.pending_ext.borrow_mut() = Some(Pending::On(ext.clone()));
                        win.show_install(json!({"state": "enable", "id": ext, "name": e.man.name, "permissions": e.man.lines(None)}));
                        wait();
                    }
                    _ => reply(json!(false)),
                }
            }
            "store.remove" => {
                let Some(e) = have.filter(|_| self.may_ask(win, tab)) else { return reply(json!(false)) };
                self.ask_in(win);
                *self.ext_asked.borrow_mut() = Some(ext.clone());
                win.show_install(json!({"state": "remove", "id": ext, "name": e.man.name}));
                wait();
            }
            _ => {}
        }
    }

    /// Answers calls that wait for the user. Tells whether there were any.
    fn answer(&self, ext: &str, cmds: &[&str], data: Value) -> bool {
        let (now, later): (Vec<Wait>, Vec<Wait>) = self.waits.take().into_iter().partition(|w| w.ext == ext && cmds.contains(&w.cmd.as_str()));
        *self.waits.borrow_mut() = later;
        for w in &now {
            if let Some(t) = w.tab.upgrade() {
                t.send_store(&json!({"re": w.msg, "data": data}));
            }
        }
        !now.is_empty()
    }

    fn store_list(&self) -> Value {
        self.exts.borrow().iter().map(|e| json!({"id": e.id, "name": e.man.name, "version": e.man.version, "description": e.man.description, "enabled": e.enabled})).collect()
    }

    /// The list of extensions has changed: open store pages update their buttons.
    fn tell_store(&self) {
        let msg = json!({"type": "store", "list": self.store_list()});
        for t in self.all_tabs().iter().filter(|t| t.store_ready.get()) {
            t.send_store(&msg);
        }
        let ids: Vec<String> = self.waits.borrow().iter().map(|w| w.ext.clone()).collect();
        for id in ids {
            let on = self.exts.borrow().iter().find(|e| e.id == id).map(|e| e.enabled);
            let done: &[&str] = match on {
                Some(true) => &["store.finish", "store.enable"],
                Some(false) => &["store.finish"],
                None => &["store.remove"],
            };
            self.answer(&id, done, json!(true));
        }
    }

    /// The user agreed to remove an extension in the prompt opened by the store's page.
    pub fn confirm_remove(&self, win: &Rc<Window>) {
        let Some(id) = self.ext_asked.borrow_mut().take() else { return };
        self.remove_ext(&id);
        win.hide_overlay();
    }

    // ---- updates

    /// Once a day: asks the store about its extensions and installs newer versions. One that asks for more access waits
    /// for the user. Without automatic updates only what the store holds against them counts.
    pub fn update_exts(self: &Rc<Self>, now: bool) {
        let last: i64 = self.store.get("ext_checked").and_then(|v| v.parse().ok()).unwrap_or(0);
        if !now && (0..86_400_000).contains(&(now_ms() - last)) {
            return;
        }
        let have: Vec<(String, String)> = self.exts.borrow().iter().filter(|e| e.from == "store").map(|e| (e.id.clone(), e.man.version.clone())).collect();
        if have.is_empty() || self.updating.replace(true) {
            return;
        }
        self.store.set("ext_checked", &now_ms().to_string());
        let (root, ver, install) = (self.ext_root(), self.engine_version(), now || self.settings.borrow().ext_updates);
        std::thread::spawn(move || {
            let found = guarded(|| {
                let news = crx::latest(&have, &ver)?;
                let newer = |n: &&News| install && n.mark != Some(Mark::Malware) && have.iter().any(|(id, old)| *id == n.id && n.version.as_deref().and_then(version) > version(old));
                let got = news.iter().filter(newer).map(|n| (fetch_ext(&root, &n.id, &ver), n.id.clone())).collect();
                Ok((news, got))
            });
            post(move || app().got_updates(found));
        });
    }

    fn got_updates(self: &Rc<Self>, found: Outcome<Found>) {
        self.updating.set(false);
        let (news, got) = match found {
            Ok(f) => f,
            Err(e) => return self.send_pages(&json!({"type": "extsChecked", "text": e})),
        };
        let (warning, stopped) = self.mark_exts(&news);
        let (mut added, mut note) = (0, warning);
        for (r, id) in got {
            let old = self.exts.borrow().iter().find(|e| e.id == id).cloned();
            let (man, old) = match (r, old) {
                (Ok(man), Some(old)) => (man, old),
                (Ok(man), None) => {
                    wipe(&self.ext_root(), &man.dir); // removed meanwhile
                    continue;
                }
                (Err(e), old) => {
                    note.get_or_insert(format!("{} was not updated: {e}", old.map_or(id, |e| e.man.name)));
                    continue;
                }
            };
            // An update would turn it on again.
            if stopped.contains(&id) {
                wipe(&self.ext_root(), &man.dir);
                continue;
            }
            // The package decides, not what the store announced.
            if version(&man.version) <= version(&old.man.version) || man.theme.is_some() {
                wipe(&self.ext_root(), &man.dir);
                note.get_or_insert(format!("{} was not updated: the store sent version {} again", old.man.name, man.version));
            } else if crx::wants_more(&old.man.asks, &man.asks) {
                // Compared as the manifest puts it: the words for the prompt leave things out.
                note.get_or_insert("An extension update asks for more access. Choose Update to see what it wants.".into());
                self.ext_newer.borrow_mut().insert(id, man.version.clone());
                wipe(&self.ext_root(), &man.dir);
            } else {
                added += 1;
                self.add_ext(New { man, store_id: Some(id) }, |r| {
                    if let Err(e) = r {
                        eprintln!("extension update: {e}");
                    }
                });
            }
        }
        let note = note.unwrap_or_else(|| if added == 0 { "Extensions are up to date".into() } else { count(added, "extension updated", "extensions updated") });
        self.send_pages(&json!({"type": "extsChecked", "text": note}));
        self.notify("extensions");
    }

    /// Notes what the store holds against extensions and turns off the ones it warns of. Gives what to tell the user,
    /// and which they are.
    fn mark_exts(self: &Rc<Self>, news: &[News]) -> (Option<String>, Vec<String>) {
        let (mut reg, mut said, mut off, mut any) = (self.registry(), None, vec![], false);
        for n in news {
            let Some(e) = reg.get_mut(&n.id).filter(|e| e.from == "store") else { continue };
            let fresh = std::mem::replace(&mut e.mark, n.mark) != n.mark;
            any |= fresh;
            let bad = n.mark == Some(Mark::Malware);
            if !bad && (!fresh || matches!(n.mark, None | Some(Mark::Gone))) {
                continue;
            }
            if let Some(x) = self.exts.borrow().iter().find(|x| x.id == n.id && x.enabled) {
                said = Some(format!("“{}” was turned off: {}", x.man.name, if bad { "the store removed it as malware" } else { "the store warns of it" }));
                off.push(n.id.clone());
            }
        }
        if any {
            self.save_registry(&reg);
        }
        for id in &off {
            self.enable_ext(id, false);
        }
        self.refresh_exts();
        if let Some(text) = &said {
            for w in self.all_windows().iter().filter(|w| !w.private) {
                w.note(text);
            }
        }
        (said, off)
    }

    pub fn exts_json(&self) -> Vec<Value> {
        self.exts
            .borrow()
            .iter()
            .map(|e| {
                json!({"id": e.id, "name": e.man.name, "version": e.man.version, "description": e.man.description, "enabled": e.enabled,
                    "from": e.from, "popup": e.man.popup.is_some(), "options": e.man.options.is_some(), "mv": e.man.mv,
                    "newer": self.ext_newer.borrow().get(&e.id).filter(|v| version(v) > version(&e.man.version)), "mark": e.mark.map(Mark::text), "barred": e.mark == Some(Mark::Malware), "permissions": e.man.permissions, "dir": if e.from == "folder" { json!(e.man.dir) } else { Value::Null }})
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletes_only_its_own_folders() {
        let top = std::env::temp_dir().join(format!("oxide-wipe-{}", std::process::id()));
        let root = top.join("extensions");
        for d in ["extensions/a/1", "extensions-2", "mine"] {
            std::fs::create_dir_all(top.join(d)).unwrap();
        }
        for d in [root.clone(), root.join("a/../.."), root.join("a/../../mine"), top.join("extensions-2"), top.join("mine"), root.join("none")] {
            wipe(&root, &d);
        }
        assert!(top.join("mine").exists() && top.join("extensions-2").exists() && root.join("a/1").exists());
        wipe(&root, &root.join("a/1"));
        assert!(!root.join("a/1").exists() && root.exists());
        let _ = std::fs::remove_dir_all(top);
    }

    #[test]
    fn a_crash_in_a_package_is_an_error() {
        assert!(guarded(|| -> Outcome<()> { panic!("on purpose") }).unwrap_err().contains("could not be read"));
        assert_eq!(guarded(|| Ok(1)), Ok(1));
    }

    #[test]
    fn older_lists_still_load() {
        let r: Registry = serde_json::from_str(r#"{"a":{"dir":"C:\\x","from":"store"},"b":{"dir":"C:\\y","from":"store","mark":"malware"}}"#).unwrap();
        assert_eq!((r["a"].mark, r["b"].mark), (None, Some(Mark::Malware)));
    }

    #[test]
    fn long_paths_keep_both_ends() {
        assert_eq!(middle("C:\\short"), "C:\\short");
        let m = middle(&format!("C:\\{}\\end", "x".repeat(200)));
        assert!(m.chars().count() == 70 && m.starts_with("C:\\x") && m.ends_with("\\end"));
    }
}
