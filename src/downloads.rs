//! Downloads: live operations from WebView2 merged with the saved list.

use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, SystemTime};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{Interface, PCWSTR, w};

use crate::app::{after, app, defer, post};
use crate::scan::{self, Verdict};
use crate::tab::Tab;
use crate::util::*;
use crate::window::Window;

pub struct Download {
    /// Private downloads use negative ids and are never saved.
    pub id: i64,
    pub private: bool,
    /// The space whose sign-ins it uses.
    pub space: i64,
    /// The tab it started in, whose engine reports on it.
    tab: u32,
    url: String,
    path: String,
    at: i64,
    op: ICoreWebView2DownloadOperation,
    /// The same download before the connection was lost. Once that is released, WebView2 stops reporting on this one.
    _before: Option<Rc<Download>>,
    /// When the speed was last measured, how much had arrived by then, and the speed in bytes per second.
    pace: Cell<(i64, i64, f64)>,
    /// The file is complete although WebView2 never said so. See `watch`.
    settled: Cell<bool>,
    /// What the virus scan said, once it is done. The file counts as finished only then.
    scan: RefCell<Option<Verdict>>,
    scanning: Cell<bool>,
    /// Which file the verdict is about.
    seal: RefCell<String>,
    /// The file that had this name before the download began.
    before: String,
}

thread_local! {
    static NOTIFY_DUE: Cell<bool> = const { Cell::new(false) };
    /// Scans of private downloads. They are lost when Oxide ends, and go on when only their window is closed.
    static PRIVATE_SCANS: Cell<u32> = const { Cell::new(0) };
    /// Failed downloads being tried again: address, private or not, and the entry to replace once it works.
    static AGAIN: RefCell<Vec<(String, bool, i64)>> = const { RefCell::new(vec![]) };
    /// Closed tabs and pop-ups whose downloads go on, and how to end them. The engine would finish the file without them, but never say so.
    static KEPT: RefCell<Vec<(u32, Box<dyn FnOnce()>)>> = const { RefCell::new(vec![]) };
    /// Where the page that is being saved goes, and in which form.
    static PAGE_FILE: RefCell<Option<(PathBuf, COREWEBVIEW2_SAVE_AS_KIND)>> = const { RefCell::new(None) };
    /// Tabs with a file for which the user is choosing a place.
    static ASKING: RefCell<Vec<u32>> = const { RefCell::new(vec![]) };
}

/// Whether something this tab downloads still needs it.
pub fn busy(tab: u32) -> bool {
    ASKING.with(|a| a.borrow().contains(&tab)) || app().downloads.borrow().iter().any(|d| d.tab == tab && (d.unfinished() || d.resumable()))
}
/// Puts off the end of a closed tab, now out of sight, until its downloads are done.
pub fn keep(owner: u32, end: impl FnOnce() + 'static) {
    KEPT.with(|k| k.borrow_mut().push((owner, Box::new(end))));
}
/// Ends the kept ones that are no longer needed, or all of them.
pub fn end_kept(all: bool) {
    let done: Vec<_> = KEPT.with(|k| k.borrow_mut().extract_if(.., |t| all || !busy(t.0)).collect());
    for (_, end) in done {
        end();
    }
}

fn changed() {
    // Progress arrives many times a second; the UI needs only a few updates.
    if !NOTIFY_DUE.replace(true) {
        after(250, || {
            NOTIFY_DUE.set(false);
            for d in app().downloads.borrow().iter() {
                d.measure();
            }
            app().notify("downloads");
            end_kept(false);
            show_in_taskbar();
        });
    }
}

impl Download {
    fn state(&self) -> COREWEBVIEW2_DOWNLOAD_STATE {
        if self.settled.get() && self.refused().is_none() {
            return COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
        }
        get(|p| unsafe { self.op.State(p) })
    }
    /// The engine has judged the file itself, which it may do after the last byte has arrived.
    fn refused(&self) -> Option<&'static str> {
        let state: COREWEBVIEW2_DOWNLOAD_STATE = get(|p| unsafe { self.op.State(p) });
        match self.why() {
            _ if state != COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => None,
            COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_MALICIOUS => Some("infected"),
            COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_BLOCKED_BY_POLICY | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_SECURITY_CHECK_FAILED => Some("blocked"),
            _ => None,
        }
    }
    fn got(&self) -> i64 {
        get(|p| unsafe { self.op.BytesReceived(p) })
    }
    fn total(&self) -> i64 {
        get(|p| unsafe { self.op.TotalBytesToReceive(p) })
    }
    fn why(&self) -> COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON {
        get(|p| unsafe { self.op.InterruptReason(p) })
    }
    fn paused(&self) -> bool {
        self.state() == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && self.why() == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED
    }
    /// The connection was lost, but the engine can go on from there.
    fn resumable(&self) -> bool {
        self.state() == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && self.refused().is_none() && get_bool(|p| unsafe { self.op.CanResume(p) })
    }
    pub fn active(&self) -> bool {
        self.state() == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
    }
    /// Running or paused by the user: it is lost when Oxide ends.
    pub fn unfinished(&self) -> bool {
        self.active() || self.paused()
    }
    pub fn cancel(&self) {
        if self.unfinished() {
            let _ = unsafe { self.op.Cancel() };
        }
    }
    fn state_name(&self) -> &'static str {
        match self.state() {
            COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => self.scan.borrow().as_ref().map_or("scanning", outcome),
            COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS => "active",
            // The engine shows files to the antivirus program too, and may be the first to hear.
            _ if self.refused().is_some() => self.refused().unwrap_or("blocked"),
            _ if self.paused() => "paused",
            _ if self.why() == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => "canceled",
            _ => "failed",
        }
    }
    /// Smooths the speed over a few seconds, so the time left does not jump about.
    fn measure(&self) {
        let (now, got, (at, had, speed)) = (now_ms(), self.got(), self.pace.get());
        if now - at >= 700 {
            let fresh = (got - had).max(0) as f64 * 1000.0 / (now - at) as f64;
            self.pace.set((now, got, if speed > 0.0 { speed * 0.7 + fresh * 0.3 } else { fresh }));
        }
    }
    fn json(&self) -> Value {
        json!({"speed": if self.active() { self.pace.get().2 } else { 0.0 }, "again": again(&self.url, self.state_name()), "id": self.id, "url": self.url, "path": self.path, "name": name_of(&self.path), "at": self.at,
               "state": self.state_name(), "got": self.got(), "size": self.total(), "scan": self.scan.borrow().as_ref().map(said).unwrap_or_default(), "seal": *self.seal.borrow()})
    }
}

/// How a download ends up after its scan.
fn outcome(v: &Verdict) -> &'static str {
    if matches!(v, Verdict::Virus(_)) { "infected" } else { "done" }
}
/// The words for it in the saved list.
fn said(v: &Verdict) -> String {
    match v {
        Verdict::Clean => "clean".into(),
        Verdict::Virus(name) => format!("virus:{name}"),
        Verdict::Unknown(why) => format!("unknown:{why}"),
    }
}

type Scan = Box<dyn FnOnce() + Send>;
/// Two scans at a time: a page that starts fifty downloads must not start fifty scanners. Large files wait for each
/// other in a line of their own, so that small ones need not wait for them.
fn in_turn(path: &Path, job: Scan) {
    static QUEUES: [OnceLock<Mutex<mpsc::Sender<Scan>>>; 2] = [const { OnceLock::new() }; 2];
    let large = std::fs::metadata(path).is_ok_and(|m| m.len() > 100 << 20);
    let q = QUEUES[usize::from(large)].get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Scan>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..if large { 1 } else { 2 } {
            let rx = rx.clone();
            std::thread::spawn(move || {
                loop {
                    let next = rx.lock().ok().and_then(|r| r.recv().ok());
                    let Some(job) = next else { return };
                    job();
                }
            });
        }
        Mutex::new(tx)
    });
    if let Ok(q) = q.lock() {
        let _ = q.send(job);
    }
}

/// Whether a private download is being looked at, also after its window was closed.
pub fn private_scans() -> bool {
    PRIVATE_SCANS.get() > 0
}
/// Instead of a seal: the file with the virus was removed. One that has its name now is another.
const REMOVED: &str = "removed";

/// Scans a file and writes down the result. `open` is the window that wants to open it afterwards.
fn examine(id: i64, path: String, url: String, open: Option<isize>) {
    if id > 0 {
        app().store.scanned(id, "scanning", "", "");
    } else {
        PRIVATE_SCANS.set(PRIVATE_SCANS.get() + 1);
    }
    if let Some(d) = app().downloads.borrow().iter().find(|d| d.id == id) {
        *d.scan.borrow_mut() = None;
    }
    changed();
    let source = if id > 0 { url } else { String::new() };
    in_turn(Path::new(&path.clone()), Box::new(move || {
        let file = Path::new(&path);
        let (verdict, mut seal) = scan::check(file, &source);
        let stays = matches!(verdict, Verdict::Virus(_)) && !scan::remove(file);
        if matches!(verdict, Verdict::Virus(_)) && !stays {
            seal = REMOVED.into();
        }
        post(move || {
            let a = app();
            if id < 0 {
                PRIVATE_SCANS.set(PRIVATE_SCANS.get().saturating_sub(1));
            }
            let refused = a.downloads.borrow().iter().find(|d| d.id == id).and_then(|d| d.refused());
            if id > 0 {
                a.store.scanned(id, refused.unwrap_or(outcome(&verdict)), &said(&verdict), &seal);
            }
            if let Verdict::Virus(name) = &verdict {
                let left = if stays { "It could not be removed. Do not open it." } else { "The file was removed." };
                let text = format!("Virus found in \u{201c}{}\u{201d}{}. {left}", name_of(&path), if name.is_empty() { String::new() } else { format!(" ({name})") });
                for w in a.all_windows().into_iter().filter(|w| w.private == (id < 0)) {
                    w.note(&text);
                }
                if stays && id < 0 && !a.all_windows().iter().any(|w| w.private) {
                    for w in a.all_windows() {
                        w.note("A file downloaded in a private window contains a virus and could not be removed. Look for it in your Downloads folder.");
                    }
                }
            }
            if let Some(d) = a.downloads.borrow().iter().find(|d| d.id == id) {
                *d.scan.borrow_mut() = Some(verdict);
                *d.seal.borrow_mut() = seal;
            }
            changed();
            if let Some(w) = open.and_then(|o| a.all_windows().into_iter().find(|w| w.hwnd.0 as isize == o)) {
                open_entry(&w, id, true);
            }
        });
    }));
}

/// Goes on with the scans that were cut short when Oxide last ended.
pub fn finish_scans() {
    for d in app().store.downloads().into_iter().filter(|d| d["state"] == "scanning") {
        let text = |k: &str| d[k].as_str().unwrap_or("").to_string();
        examine(d["id"].as_i64().unwrap_or(0), text("path"), text("url"), None);
    }
}

/// Every byte of a file has arrived. Reported more than once for some.
fn arrived(d: &Download) {
    if d.scanning.replace(true) {
        // `watch` may have taken a file for complete that the engine has now replaced by another.
        let now = scan::seal(Path::new(&d.path));
        if d.scan.borrow().is_none() || now.is_empty() || *d.seal.borrow() == now {
            return;
        }
    }
    if !d.private {
        app().store.finish_download(d.id, d.got(), "scanning");
    }
    examine(d.id, d.path.clone(), d.url.clone(), None);
}

/// WebView2 can lose the "completed" event of a small download that starts in a new tab, and then reports
/// it as running for good. The engine writes to a temporary name and renames at the end, so a file of the
/// right size under the final name, unchanged since the last look, is complete.
fn watch(d: Weak<Download>, last: i64) {
    after(1000, move || {
        let Some(it) = d.upgrade().filter(|d| d.active() || d.resumable()) else { return };
        let (got, total) = (it.got(), it.total());
        let whole = got > 0 && got == last && (total <= 0 || got == total);
        let there = || std::fs::metadata(&it.path).is_ok_and(|m| m.len() == got as u64) && scan::seal(Path::new(&it.path)) != it.before;
        if it.active() && whole && there() {
            it.settled.set(true);
            arrived(&it);
        } else {
            watch(d, got);
        }
    });
}

/// Whether a download can be started once more from its address.
fn again(url: &str, state: &str) -> bool {
    is_web(url) && matches!(state, "failed" | "canceled")
}

/// Shows the progress of all downloads on the window's button in the taskbar.
fn show_in_taskbar() {
    thread_local!(static BAR: Option<ITaskbarList3> = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok());
    BAR.with(|b| {
        let Some(b) = b else { return };
        for w in app().all_windows() {
            let s = summary(w.private);
            let p = s["progress"].as_f64().unwrap_or(0.0);
            unsafe {
                if s["active"] == 0 {
                    let _ = b.SetProgressState(w.hwnd, TBPF_NOPROGRESS);
                } else if p > 0.0 {
                    let _ = b.SetProgressValue(w.hwnd, (p * 1000.0) as u64, 1000);
                } else {
                    let _ = b.SetProgressState(w.hwnd, TBPF_INDETERMINATE);
                }
            }
        }
    });
}

fn name_of(path: &str) -> String {
    Path::new(path).file_name().map(|n| plain(&n.to_string_lossy())).unwrap_or_default()
}

/// Whether a path is on another computer.
pub fn remote(p: &Path) -> bool {
    let text = p.to_string_lossy();
    text.starts_with(r"\\") || text.get(..3).is_some_and(|root| unsafe { GetDriveTypeW(&h(root)) } == 4)
}

/// Whether a folder exists. Asking a computer that is not there takes many seconds, so that happens on another
/// thread. Until the answer comes, the folder counts as there.
fn there(p: &Path) -> bool {
    if !remote(p) {
        return p.is_dir();
    }
    thread_local!(static KNOWN: RefCell<HashMap<PathBuf, (bool, i64)>> = RefCell::default());
    let (was, at) = KNOWN.with(|k| k.borrow().get(p).copied()).unwrap_or((true, 0));
    if now_ms() - at > 30_000 {
        KNOWN.with(|k| k.borrow_mut().insert(p.into(), (was, now_ms())));
        let p = p.to_path_buf();
        std::thread::spawn(move || {
            let is = p.is_dir();
            post(move || {
                KNOWN.with(|k| k.borrow_mut().insert(p, (is, now_ms())));
                if is != was {
                    for t in app().all_tabs() {
                        t.apply_settings();
                    }
                }
            });
        });
    }
    was
}

/// Where files go: the chosen folder while it exists, otherwise the Windows Downloads folder.
pub fn folder() -> PathBuf {
    let chosen = PathBuf::from(&app().settings.borrow().download_dir);
    if chosen.is_absolute() && there(&chosen) {
        return chosen;
    }
    unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }.map(|p| PathBuf::from(take_pwstr(p))).unwrap_or(chosen)
}

/// Called from DownloadStarting.
pub fn start(win: &Rc<Window>, tab: u32, space: i64, private: bool, args: ICoreWebView2DownloadStartingEventArgs) -> windows::core::Result<()> {
    unsafe {
        args.SetHandled(true)?; // hides WebView2's own download bubble
        let op = args.DownloadOperation()?;
        let same = continued(space, private, &get_str(|p| op.Uri(p)), &get_str(|p| args.ResultFilePath(p)));
        if let Some(d) = &same {
            args.SetResultFilePath(&h(&d.path))?; // the engine takes its own unfinished file for another one
        }
        // Programs load some kinds of file from the folder they are in, without anybody opening them.
        let planted = scan::loads_by_itself(&get_str(|p| args.ResultFilePath(p)));
        if same.is_some() || !(planted || app().settings.borrow().ask_download) {
            return track(win, tab, space, private, &args);
        }
        // The dialog runs its own message loop, so it cannot open inside the event.
        let wait = args.GetDeferral()?;
        let win = win.clone();
        ASKING.with(|a| a.borrow_mut().push(tab));
        defer(move || {
            let suggested = get_str(|p| args.ResultFilePath(p));
            match save_dialog(win.hwnd, &suggested) {
                Some(p) => {
                    let _ = args.SetResultFilePath(&h(p.to_string_lossy()));
                    let _ = track(&win, tab, space, private, &args);
                }
                None => {
                    let _ = args.SetCancel(true);
                }
            }
            let _ = wait.Complete();
            ASKING.with(|a| a.borrow_mut().retain(|t| *t != tab));
            changed();
        });
        Ok(())
    }
}

/// After a lost connection the engine picks a download up again by itself and reports it as a new one. This finds
/// what it was before. One that merely has the same address has never been interrupted.
fn continued(space: i64, private: bool, url: &str, path: &str) -> Option<Rc<Download>> {
    let a = app();
    let all = a.downloads.borrow();
    let broke = |d: &Download| d.state() == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS && get::<COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON>(|p| unsafe { d.op.InterruptReason(p) }) != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
    all.iter()
        .filter(|d| d.private == private && d.space == space && d.url == url && d.state() != COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED && (d.path == path || broke(d)))
        .min_by_key(|d| (d.path != path, d.at))
        .cloned()
}

/// `private` is the tab's: the window may be another one if the tab's own is closed already.
unsafe fn track(win: &Rc<Window>, tab: u32, space: i64, private: bool, args: &ICoreWebView2DownloadStartingEventArgs) -> windows::core::Result<()> {
    unsafe {
        let a = app();
        let op = args.DownloadOperation()?;
        let (url, path) = (get_str(|p| op.Uri(p)), get_str(|p| args.ResultFilePath(p)));
        let old = continued(space, private, &url, &path);
        if let Some(o) = &old {
            a.downloads.borrow_mut().retain(|d| !Rc::ptr_eq(d, o));
        }
        let fresh = old.is_none();
        if let Some(first) = AGAIN.with(|l| { let mut l = l.borrow_mut(); let i = l.iter().position(|(u, p, _)| *u == url && *p == private)?; Some(l.remove(i).2) }) {
            if old.as_ref().is_none_or(|d| d.id != first) {
                act(win, first, "forget"); // this one takes its place
            }
        }
        let id = old.as_ref().map(|d| d.id).unwrap_or_else(|| if private { -i64::from(a.next_id()) } else { a.store.add_download(&url, &path) });
        let before = old.as_ref().map(|d| d.before.clone()).unwrap_or_else(|| scan::seal(Path::new(&path)));
        let d = Rc::new(Download { before, seal: RefCell::default(), id, private, space, tab, url, path, at: now_ms(), op: op.clone(), _before: old, pace: Cell::new((now_ms(), 0, 0.0)), settled: Cell::new(false), scan: RefCell::default(), scanning: Cell::new(false) });
        let mut token = 0;
        op.add_BytesReceivedChanged(&BytesReceivedChangedEventHandler::create(Box::new(|_, _| {
            changed();
            Ok(())
        })), &mut token)?;
        let me = Rc::downgrade(&d);
        op.add_StateChanged(&StateChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(d) = me.upgrade() {
                if d.state() == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                    arrived(&d);
                } else if !d.private {
                    app().store.finish_download(d.id, d.got(), d.state_name());
                }
            }
            changed();
            Ok(())
        })), &mut token)?;
        watch(Rc::downgrade(&d), 0);
        a.downloads.borrow_mut().insert(0, d);
        if fresh && win.private == private {
            win.flash_downloads();
        }
        changed();
        Ok(())
    }
}

pub fn list(private: bool) -> Vec<Value> {
    let a = app();
    let live = a.downloads.borrow();
    let mut out: Vec<Value> = live.iter().filter(|d| d.private == private).map(|d| d.json()).collect();
    if !private {
        for mut v in a.store.downloads() {
            if live.iter().any(|d| Some(d.id) == v["id"].as_i64()) {
                continue;
            }
            let path = v["path"].as_str().unwrap_or("").to_string();
            v["name"] = json!(name_of(&path));
            v["again"] = json!(again(v["url"].as_str().unwrap_or(""), v["state"].as_str().unwrap_or("")));
            v["got"] = v["size"].clone();
            out.push(v);
        }
    }
    let mut names = std::collections::HashSet::new();
    for v in &mut out {
        let path = v["path"].as_str().unwrap_or("");
        // The newest come first. A file under the name of an older one has taken its place.
        let taken = names.contains(&path.to_lowercase());
        if !matches!(v["state"].as_str(), Some("failed" | "canceled")) {
            names.insert(path.to_lowercase());
        }
        let far = remote(Path::new(path)); // asking there may take many seconds
        let gone = taken || !far && !Path::new(path).exists();
        // What the scan said is about one file, not about another that has its name by now.
        let seal = v["seal"].as_str().unwrap_or("");
        let other = !seal.is_empty() && !far && !gone && scan::seal(Path::new(path)) != seal;
        let left = !gone && !other && seal != REMOVED;
        if v["state"] == "done" && other {
            v["scan"] = json!("");
        }
        v["missing"] = json!(v["state"] == "done" && gone);
        v["left"] = json!(v["state"] == "infected" && left);
    }
    out
}

/// Number of running downloads and their overall progress from 0 to 1.
pub fn summary(private: bool) -> Value {
    let a = app();
    let (mut n, mut got, mut total) = (0, 0i64, 0i64);
    for d in a.downloads.borrow().iter().filter(|d| d.private == private && d.active()) {
        n += 1;
        got += d.got();
        total += d.total().max(d.got());
    }
    json!({"active": n, "progress": if total > 0 { got as f64 / total as f64 } else { 0.0 }})
}

/// Pages refer to a download by id only, never by path, so they cannot open arbitrary files.
pub fn act(win: &Rc<Window>, id: i64, what: &str) {
    let a = app();
    let live = a.downloads.borrow().iter().find(|d| d.id == id && d.private == win.private).cloned();
    let path = live.as_ref().map(|d| d.path.clone()).or_else(|| if win.private { None } else { a.store.download_path(id) });
    unsafe {
        match (what, &live) {
            ("folder", _) => _ = ShellExecuteW(Some(win.hwnd), &h("open"), &h(folder().to_string_lossy()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL),
            ("retry", Some(d)) if d.resumable() => _ = d.op.Resume(),
            ("retry", _) => {
                let url = list(win.private).into_iter().find(|d| d["id"] == id && d["again"] == true).and_then(|d| d["url"].as_str().map(str::to_string));
                if let Some(u) = url {
                    AGAIN.with(|l| {
                        let mut l = l.borrow_mut();
                        l.retain(|x| x.2 != id);
                        l.push((u.clone(), win.private, id));
                    });
                    // It closes itself once the file arrives. The site may want the sign-in of last time.
                    win.new_tab_in(live.as_ref().map_or(win.space.get(), |d| d.space), &u, crate::window::Open::Back);
                }
            }
            ("pause", Some(d)) => _ = d.op.Pause(),
            ("resume", Some(d)) => _ = d.op.Resume(),
            ("cancel", Some(d)) => _ = d.op.Cancel(),
            ("open", _) => return open_entry(win, id, false),
            ("show", _) => {
                if let Some(p) = path {
                    show_in_folder(&p);
                }
            }
            ("forget", _) => {
                if live.as_ref().is_some_and(|d| d.active()) {
                    return;
                }
                a.downloads.borrow_mut().retain(|d| d.id != id);
                if !win.private {
                    a.store.remove_download(id);
                }
            }
            _ => {}
        }
    }
    changed();
}

/// Opens a file from the list. `fresh`: it has just been scanned for this.
fn open_entry(win: &Rc<Window>, id: i64, fresh: bool) {
    let Some(d) = list(win.private).into_iter().find(|d| d["id"] == id && d["state"] == "done") else { return };
    let text = |k: &str| d[k].as_str().unwrap_or("").to_string();
    let (path, url, scan) = (text("path"), text("url"), text("scan"));
    if !Path::new(&path).is_file() {
        return changed(); // the list says so then
    }
    // The verdict is about one file. Another one may lie under its name by now, and older entries have no verdict.
    if !fresh && scan != "own" && (scan.is_empty() || text("seal") != scan::seal(Path::new(&path))) {
        return examine(id, path, url, Some(win.hwnd.0 as isize));
    }
    let win = win.clone();
    defer(move || open_file(&win, &path, &url, &scan));
}

/// Opens a downloaded file with its program. What could run something itself is asked about first, in a window of
/// Windows' own that no page can press the buttons of.
fn open_file(win: &Rc<Window>, path: &str, url: &str, scan: &str) {
    let unknown = scan.strip_prefix("unknown:");
    if scan != "own" && (scan::risky(path) || unknown.is_some()) {
        let host = host_of(url);
        let from = if host.is_empty() { "the internet".into() } else { plain(&host) };
        let checked = match unknown {
            Some(_) => "It could not be checked for viruses.",
            None => "The virus scan found nothing, but no scan knows every virus.",
        };
        let can = if scan::risky(path) { " and can run programs or change settings on this PC" } else { "" };
        let text = format!("Open \u{201c}{}\u{201d}?\n\nThis file is from {from}{can}. {checked} Open it only if you trust where it came from.", name_of(path));
        let r = unsafe { MessageBoxW(Some(win.hwnd), &h(text), w!("Oxide"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) };
        if r != IDYES {
            return;
        }
    }
    unsafe {
        ShellExecuteW(Some(win.hwnd), &h("open"), &h(path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Opens the folder something is in, with it selected.
pub fn show(path: &str) {
    unsafe { show_in_folder(path) }
}
unsafe fn show_in_folder(path: &str) {
    unsafe {
        let item = ILCreateFromPathW(&h(path));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        } else if let Some(dir) = Path::new(path).parent().filter(|d| d.is_dir()) {
            ShellExecuteW(None, &h("open"), &h(dir.to_string_lossy()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        }
    }
}

unsafe fn dialog_path(d: &IFileDialog, owner: HWND) -> Option<PathBuf> {
    unsafe {
        d.Show(Some(owner)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        Some(PathBuf::from(take_pwstr(p)))
    }
}

/// "Save page as". The engine's own dialog never says which place was chosen, so Oxide asks, and a saved page is
/// checked like any other download.
pub fn save_page(win: &Rc<Window>, tab: &Rc<Tab>) {
    let Some(v) = tab.view() else { return };
    let (win, tab) = (win.clone(), tab.clone());
    v.clone().eval("[document.contentType,document.title]", move |out| {
        defer(move || {
            let [kind, title]: [String; 2] = serde_json::from_str(&out).unwrap_or_default();
            let url = tab.url.borrow().clone();
            let html = kind.contains("html");
            let last = url::Url::parse(&url).ok().and_then(|u| u.path_segments()?.next_back().map(str::to_string)).unwrap_or_default();
            let name: String = plain(if html { &title } else { &last }).chars().map(|c| if "\\/:*?\"<>|".contains(c) { ' ' } else { c }).take(120).collect();
            let name = if name.trim().is_empty() { host_of(&url) } else { name.trim().to_string() };
            let suggested = folder().join(if html { name + ".mhtml" } else { name });
            let Some(path) = save_dialog(win.hwnd, &suggested.to_string_lossy()) else { return };
            let single = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mhtml") || e.eq_ignore_ascii_case("mht"));
            let how = if !html { COREWEBVIEW2_SAVE_AS_KIND_DEFAULT } else if single { COREWEBVIEW2_SAVE_AS_KIND_SINGLE_FILE } else { COREWEBVIEW2_SAVE_AS_KIND_COMPLETE };
            let source = if tab.private || !is_web(&url) { String::new() } else { url };
            let hwnd = win.hwnd.0 as isize;
            // A folder of this name may be there already and hold files of the user's own.
            let since = SystemTime::now() - Duration::from_secs(2);
            let parts = (how == COREWEBVIEW2_SAVE_AS_KIND_COMPLETE).then(|| path.with_file_name(format!("{}_files", path.file_stem().unwrap_or_default().to_string_lossy())));
            let parts = parts.map(|p| (p.exists().then_some(since), p));
            // After the engine has saved a page by itself, that tab can never fill the screen again. For the usual
            // single file there is another way.
            if html && single {
                let Some(v) = tab.view() else { return };
                return v.cdp("Page.captureSnapshot", &json!({"format": "mhtml"}), move |r| {
                    let data = r.and_then(|r| r["data"].as_str().map(str::to_string));
                    // Written at once: a scan of something else may take minutes.
                    std::thread::spawn(move || {
                        let part = path.with_file_name(format!("{}.oxide-part", path.file_name().unwrap_or_default().to_string_lossy()));
                        let ok = data.is_some_and(|d| std::fs::write(&part, d).and_then(|_| std::fs::rename(&part, &path)).is_ok());
                        if !ok {
                            let _ = std::fs::remove_file(&part);
                        }
                        in_turn(&path.clone(), Box::new(move || page_saved(&path, &source, hwnd, ok, None)));
                    });
                });
            }
            PAGE_FILE.with(|f| *f.borrow_mut() = Some((path.clone(), how)));
            let saved = ShowSaveAsUICompletedHandler::create(Box::new(move |_, result| {
                PAGE_FILE.with(|p| p.take());
                in_turn(&path.clone(), Box::new(move || page_saved(&path, &source, hwnd, result == COREWEBVIEW2_SAVE_AS_UI_RESULT_SUCCESS, parts)));
                Ok(())
            }));
            if let Some(w) = tab.view().and_then(|v| v.web.cast::<ICoreWebView2_25>().ok()) {
                let _ = unsafe { w.ShowSaveAsUI(&saved) };
            }
        });
    });
}
/// Runs on a worker thread. A page in several parts has its pictures and scripts in a folder beside it: `parts`, with
/// the time when saving began if the folder is older than that.
fn page_saved(path: &Path, source: &str, hwnd: isize, ok: bool, parts: Option<(Option<SystemTime>, PathBuf)>) {
    let mut says = if ok { "Page saved." } else { "The page could not be saved." };
    if ok {
        // Each with whether a file with a virus is still there.
        let verdict = scan::check(path, source).0;
        let mut all = vec![(matches!(verdict, Verdict::Virus(_)) && !scan::remove(path), verdict)];
        match parts.filter(|p| p.1.is_dir()) {
            Some((None, dir)) => {
                let verdict = scan::check_folder(&dir);
                all.push((matches!(verdict, Verdict::Virus(_)) && !scan::remove(&dir), verdict));
            }
            Some((Some(since), dir)) => {
                let (verdict, left) = scan::check_added(&dir, source, since);
                all.push((left, verdict));
            }
            None => {}
        }
        for (left, verdict) in all {
            match verdict {
                Verdict::Virus(_) if !left => says = "The saved page contained a virus, which was removed.",
                Verdict::Virus(_) => {
                    says = "The saved page contains a virus and could not be removed. Do not open it.";
                    break;
                }
                Verdict::Unknown(_) if says == "Page saved." => says = "Page saved. It could not be checked for viruses.",
                _ => {}
            }
        }
    }
    post(move || {
        if let Some(w) = app().all_windows().into_iter().find(|w| w.hwnd.0 as isize == hwnd) {
            w.note(says);
        }
    });
}

/// The engine is about to save a page.
pub fn choose_page_file(win: &Rc<Window>, tab: &Rc<Tab>, args: &ICoreWebView2SaveAsUIShowingEventArgs) -> windows::core::Result<()> {
    unsafe {
        args.SetSuppressDefaultDialog(true)?;
        let Some((path, how)) = PAGE_FILE.with(|p| p.take()) else {
            let (win, tab) = (win.clone(), tab.clone());
            defer(move || save_page(&win, &tab)); // it began somewhere in the engine
            return args.SetCancel(true);
        };
        args.SetSaveAsFilePath(&h(path.to_string_lossy()))?;
        args.SetAllowReplace(true)?; // the dialog has asked
        args.SetKind(how)
    }
}

fn save_dialog(owner: HWND, suggested: &str) -> Option<PathBuf> {
    if let Some(name) = crate::guard::test_var("OXIDE_TEST_SAVE") {
        return Some(folder().join(name)); // nobody is there to answer
    }
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let p = Path::new(suggested);
        let _ = d.SetFileName(&h(name_of(suggested)));
        if let Some(e) = p.extension() {
            let e = e.to_string_lossy();
            let (name, pattern) = (h(format!("{} file", e.to_uppercase())), h(format!("*.{e}")));
            let types = [
                Common::COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) },
                Common::COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
            ];
            let _ = d.SetFileTypes(&types);
            let _ = d.SetDefaultExtension(&h(e));
        }
        if let Some(dir) = p.parent() {
            if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&h(dir.to_string_lossy()), None) {
                let _ = d.SetDefaultFolder(&i);
            }
        }
        dialog_path(&d.into(), owner)
    }
}

pub fn pick_folder(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog_path(&d.into(), owner)
    }
}
