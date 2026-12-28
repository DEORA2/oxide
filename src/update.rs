//! New versions of Oxide.
//!
//! Every release has a note, `update.txt`, signed with a key that only its maker has. Oxide asks for the newest note
//! every few hours, checks the signature, and fetches the setup file the note describes. The next start puts the new
//! program in the place of the old one, starts it, and watches it until its window has come up. If it does not get
//! there, the old one returns and that version is left alone.
//!
//! An older Oxide must be able to go on with the profile after that. What it saved before keeps its form: new things
//! get entries of their own.

use base64::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{App, after, app, post};
use crate::crx;
use crate::guard::{test_var, testing};
use crate::util::*;

const RELEASES: &str = "https://github.com/DEORA2/oxide/releases";
/// Whose signature counts: the key that signs every release, and the spare one for the day that is lost. Without a key
/// there are no updates.
const KEYS: &[&[u8]] = &[include_bytes!("../assets/publish-key.der"), include_bytes!("../assets/update-key.der")];
const NOTE: &str = "update.txt";
const SETUP: &str = "Oxide-Setup.exe";
/// Says whose folder it is, for the day that copy is gone.
const OWNER: &str = "copy.txt";
/// No setup file is anywhere near this.
const LARGEST: u64 = 200 << 20;
/// The program, what removes it, and the licenses: what the setup file brings along.
const FILES: [&str; 3] = ["Oxide.exe", "Uninstall.exe", "Licenses.txt"];
/// A new file in the program's folder, just before it takes the place of the old one.
const FRESH: &str = "oxide-new.tmp";
/// How long a new version may take until its window is there. Filter lists are compiled anew, and a virus scanner reads it all.
const PATIENCE: u32 = 90_000;
/// The program from before, once it is not needed any more. It can go when the process that runs it has ended.
const OLD: &str = "old.exe";
/// How long another program may hold a file that has to move, before Oxide shows anything and while it is in use.
const LOCKED: (Duration, Duration) = (Duration::from_secs(5), Duration::ZERO);
/// Who closes a new version this soon has not waited for its window to fill.
const HASTY: Duration = Duration::from_secs(8);
/// How often to ask, in minutes.
const PAUSE: u32 = 240;

type Outcome<T> = Result<T, String>;

/// What a release says about itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct News {
    pub version: String,
    /// The setup file.
    size: u64,
    sha256: String,
    /// The SHA-256 of the program in it.
    exe: String,
    #[serde(default)]
    pub notes: String,
}

/// Reads a note if one of `keys` signed it. The first line holds the signatures, more than one while the key is being
/// changed. Everything after it is signed.
fn verify(note: &[u8], keys: &[Vec<u8>]) -> Option<News> {
    let at = note.iter().position(|b| *b == b'\n')?;
    let (first, body) = (std::str::from_utf8(&note[..at]).ok()?, &note[at + 1..]);
    let hash = Sha256::digest(body);
    let signed = first.split_whitespace().take(4).filter_map(|s| BASE64_STANDARD.decode(s).ok()).any(|s| keys.iter().any(|k| crx::signed_by(true, k, &s, &hash)));
    let news: News = serde_json::from_slice(body).ok().filter(|_| signed)?;
    (crx::version(&news.version).is_some() && (1..=LARGEST).contains(&news.size)).then_some(news)
}

fn keys() -> Vec<Vec<u8>> {
    match test_var("OXIDE_TEST_UPDATE_KEY") {
        Some(k) => BASE64_STANDARD.decode(k).into_iter().collect(),
        None => KEYS.iter().filter(|k| !k.is_empty()).map(|k| k.to_vec()).collect(),
    }
}
/// Where releases are. Tests bring their own place on this computer, and nothing else may replace a program under test.
fn source() -> Option<String> {
    if testing() {
        return test_var("OXIDE_TEST_UPDATE").filter(|u| is_loopback(u));
    }
    (!cfg!(debug_assertions) && !keys().is_empty()).then(|| RELEASES.into())
}
fn own() -> String {
    test_var("OXIDE_TEST_VERSION").unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())
}
fn newer(a: &str, b: &str) -> bool {
    crx::version(a) > crx::version(b)
}

/// The mark that a version was put in place, written before that happens. A version with a mark is not touched again
/// until the user asks for it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Tried {
    version: String,
    /// Why it had to go again. Empty as long as nothing has gone wrong.
    why: String,
}

/// What one copy of Oxide keeps about its updates, and the program they are for.
#[derive(Clone)]
struct Place {
    dir: PathBuf,
    exe: PathBuf,
}
impl Place {
    /// Several copies may share a profile. Each has a folder of its own in it, so that none touches what another one
    /// needs to go back.
    fn new(profile: &Path) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        // By way of the folder: the program itself may be gone, and a shortcut may spell its path in another way.
        let full = fs::canonicalize(exe.parent()?).ok()?.join(exe.file_name()?).to_string_lossy().to_lowercase();
        Some(Place { dir: profile.join("update").join(&hex(full.as_bytes())[..12]), exe })
    }
    fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn tried(&self) -> Option<Tried> {
        serde_json::from_slice(&fs::read(self.at("tried.json")).ok()?).ok()
    }
    /// Says whether it is safely on the disk.
    fn mark(&self, version: &str, why: &str) -> bool {
        let t = Tried { version: version.into(), why: why.into() };
        let save = || {
            save(&self.at("tried.tmp"), &serde_json::to_vec(&t)?)?;
            fs::rename(self.at("tried.tmp"), self.at("tried.json"))
        };
        save().inspect_err(|e: &io::Error| eprintln!("update mark: {e}")).is_ok()
    }
    /// The version that waits for the next start.
    fn ready(&self) -> Option<News> {
        verify(&fs::read(self.at("ready")).ok()?, &keys()).filter(|n| newer(&n.version, &own()))
    }
    /// Whether the program that waits is the one the note is about.
    fn holds(&self, news: &News) -> bool {
        fs::read(self.at(FILES[0])).is_ok_and(|b| hex(&b) == news.exe)
    }
    /// The program from before is still kept, so the one in its place has not shown yet that it works.
    fn unproven(&self) -> bool {
        self.at("before.exe").exists()
    }
    /// Whether the program can be replaced: it has to be on the same drive as the profile, in a folder one may write to.
    fn swappable(&self) -> bool {
        let (a, b) = (self.at("try"), self.exe.with_file_name(FRESH));
        for f in [&a, &b] {
            let _ = fs::remove_file(f); // left over from one that was interrupted
        }
        let linked = fs::hard_link(&self.exe, &a).is_ok() || self.moves(&b);
        let made = fs::File::create_new(&b).is_ok();
        for f in [a, b] {
            let _ = fs::remove_file(f);
        }
        linked && made
    }
    /// Not every drive knows links. What counts then is that a file can go from one folder to the other.
    fn moves(&self, to: &Path) -> bool {
        let from = self.at("try");
        fs::write(&from, "").is_ok() && fs::rename(&from, to).is_ok() && fs::remove_file(to).is_ok()
    }
    fn drop(&self, names: &[&str]) {
        for n in names {
            let _ = fs::remove_file(self.at(n));
        }
    }
}

fn hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes a file and waits until it is on the disk.
fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Tries for a while: a virus scanner may be reading what was just written.
fn patient<T>(wait: Duration, mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let end = Instant::now() + wait;
    loop {
        match act() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && Instant::now() < end => std::thread::sleep(Duration::from_millis(150)),
            r => return r,
        }
    }
}

/// Copies a file to where it is needed, under another name. There it gets the permissions of that folder: moved from
/// the profile, it would keep those of the profile, and other users of this computer could not start it.
fn beside(from: &Path, to: &Path) -> io::Result<PathBuf> {
    let new = to.with_file_name(FRESH);
    let _ = fs::remove_file(&new);
    save(&new, &fs::read(from)?).inspect_err(|_| _ = fs::remove_file(&new))?;
    Ok(new)
}

/// Whether another program keeps a file from being moved.
fn held(file: &Path) -> bool {
    const DELETE: u32 = 0x10000;
    fs::OpenOptions::new().access_mode(DELETE).open(file).is_err()
}

/// Puts `new` in the place of `exe`, which may be running, and keeps the old one as `keep`. With a link there is a
/// program at that place at every moment, whatever happens to the computer. If a virus scanner has taken `exe` away,
/// there is nothing to keep.
fn swap(new: &Path, exe: &Path, keep: &Path, wait: Duration) -> io::Result<()> {
    fs::metadata(new)?;
    let _ = fs::remove_file(keep);
    if fs::hard_link(exe, keep).is_ok() {
        let Err(e) = patient(wait, || fs::rename(new, exe)) else { return Ok(()) };
        let _ = fs::remove_file(keep);
        // Some versions of Windows do not put a file in the place of a running program. Two steps do it there. If
        // another program holds one of the files, they would only take the old one away.
        if held(new) || held(exe) {
            return Err(e);
        }
    }
    match patient(wait, || fs::rename(exe, keep)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    patient(wait, || fs::rename(new, exe)).inspect_err(|_| _ = patient(wait, || fs::rename(keep, exe)))
}

// ---- looking for a new version

/// What is known about new versions, for Settings and the toolbar.
#[derive(Default)]
pub struct Update {
    /// "current", "ready", "byhand" when this copy cannot be replaced, "failed" when the version did not start, or "error".
    state: Cell<&'static str>,
    news: RefCell<News>,
    text: RefCell<String>,
    busy: Cell<bool>,
    /// The user turned updates off, or asked, while the answer was on its way.
    asked: Cell<bool>,
    minutes: Cell<u32>,
}

enum Found {
    Nothing,
    /// The files are there, and the note has to be put beside them.
    Ready(News, Vec<u8>),
    ByHand(News),
    Failed(News, String),
}

/// Asks for the newest version and fetches it. Runs on a worker thread.
fn look(place: &Place, from: &str) -> Outcome<Found> {
    let text = |e: String| if e.contains("404") { "No release was found.".into() } else { e };
    let note = fetch_within(&format!("{from}/latest/download/{NOTE}"), 64 << 10, 60).map_err(text)?;
    let news = verify(&note, &keys()).ok_or("The note about the newest version is not signed by the maker of Oxide, so it was ignored.")?;
    if !newer(&news.version, &own()) {
        return Ok(Found::Nothing);
    }
    if place.unproven() {
        return Err("Oxide is still finishing the last update and tries again later.".into());
    }
    // It was put in place once, and still this is the old version.
    if let Some(t) = place.tried().filter(|t| t.version == news.version) {
        return Ok(Found::Failed(news, t.why));
    }
    let disk = |e: io::Error| format!("The new version could not be saved: {e}");
    fs::create_dir_all(&place.dir).map_err(disk)?;
    let _ = fs::write(place.at(OWNER), place.exe.to_string_lossy().as_bytes());
    if !place.swappable() {
        return Ok(Found::ByHand(news));
    }
    if place.ready().is_some_and(|r| r == news) && place.holds(&news) {
        return Ok(Found::Ready(news, note));
    }
    let setup = fetch_within(&format!("{from}/download/v{}/{SETUP}", news.version), news.size, 1800)?;
    if setup.len() as u64 != news.size || hex(&setup) != news.sha256 {
        return Err("The new version arrived damaged. Oxide tries again later.".into());
    }
    // A ZIP archive is read from its end, so the program in front of it does not matter.
    let broken = |_| "The new version's setup file cannot be read.".to_string();
    let mut zip = zip::ZipArchive::new(io::Cursor::new(setup)).map_err(broken)?;
    let mut files = vec![];
    for name in FILES {
        let mut out = vec![];
        zip.by_name(name).map_err(broken)?.take(LARGEST).read_to_end(&mut out).map_err(|_| "The new version's setup file is damaged.")?;
        if name == FILES[0] && hex(&out) != news.exe {
            return Err("The new version's program is not the one that was announced.".into());
        }
        files.push((name, out));
    }
    place.drop(&["ready"]); // an older one that waits has been good until here
    for (name, out) in files {
        save(&place.at(name), &out).map_err(disk)?;
    }
    Ok(Found::Ready(news, note))
}

impl App {
    /// Called every minute.
    pub fn update_due(self: &Rc<Self>) {
        let n = self.update.minutes.replace(self.update.minutes.get() + 1);
        // Not in the first minute, when there is enough to do.
        if n % PAUSE == u32::from(!testing()) && self.settings.borrow().updates {
            self.check_update(false);
        }
    }

    /// Looks for a new version. If the user `asked`, one that failed before gets another chance.
    pub fn check_update(self: &Rc<Self>, asked: bool) {
        let (Some(from), Some(place)) = (source(), Place::new(&self.dir)) else { return };
        if asked {
            self.update.asked.set(true);
        }
        if self.update.busy.replace(true) {
            return;
        }
        if asked && !place.unproven() {
            place.drop(&["tried.json"]);
        }
        self.notify("update");
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| look(&place, &from))).unwrap_or_else(|_| Err("The new version could not be read.".into()));
            post(move || app().looked(&place, r));
        });
    }

    fn looked(self: &Rc<Self>, place: &Place, r: Outcome<Found>) {
        let u = &self.update;
        u.busy.set(false);
        let asked = u.asked.replace(false);
        if asked && matches!(r, Ok(Found::Failed(..))) && !place.unproven() {
            return self.check_update(true); // "Try again" came while Oxide was asking of its own accord
        }
        let wanted = asked || self.settings.borrow().updates;
        if r.is_ok() {
            self.store.set("update_checked", &now_ms().to_string());
        }
        let r = r.and_then(|f| match f {
            // The note comes last. Without it the files count for nothing.
            Found::Ready(news, note) if wanted => save(&place.at("ready.tmp"), &note).and_then(|_| fs::rename(place.at("ready.tmp"), place.at("ready")))
                .map(|_| ("ready", news, String::new())).map_err(|e| format!("The new version could not be saved: {e}")),
            Found::Ready(..) => Ok(("", News::default(), String::new())), // turned off in the meantime
            Found::Nothing => {
                place.drop(&["ready"]); // one that waits has been taken back
                Ok(("current", News::default(), String::new()))
            }
            Found::ByHand(news) => Ok(("byhand", news, String::new())),
            Found::Failed(news, why) => Ok(("failed", news, why)),
        });
        match r {
            Ok((state, news, text)) => self.update_is(state, news, text),
            // One that is already here stays.
            Err(e) if u.state.get() == "ready" && place.ready().is_some() => *u.text.borrow_mut() = e,
            Err(e) => self.update_is("error", News::default(), e),
        }
        self.notify("update");
    }
    fn update_is(&self, state: &'static str, news: News, text: String) {
        self.update.state.set(state);
        *self.update.news.borrow_mut() = news;
        *self.update.text.borrow_mut() = text;
    }

    /// The user does not want updates any more, so what is waiting does not come either.
    pub fn stop_updates(&self) {
        if let Some(p) = Place::new(&self.dir) {
            p.drop(&["ready", "ready.tmp"]);
        }
        if self.update.state.get() == "ready" {
            self.update_is("", News::default(), String::new());
        }
    }

    /// Whether a new version comes with the next start.
    pub fn update_waits(&self) -> bool {
        self.update.state.get() == "ready"
    }

    /// For Settings. Nothing if this program does not know updates.
    pub fn update_json(&self) -> Value {
        if source().is_none() {
            // A profile folder named on the command line is what tests do, and they must not replace anything.
            return if testing() && !KEYS.concat().is_empty() { json!({"state": "apart", "page": format!("{RELEASES}/latest")}) } else { Value::Null };
        }
        let (u, news) = (&self.update, self.update.news.borrow());
        json!({"state": u.state.get(), "version": news.version, "notes": news.notes, "text": *u.text.borrow(), "busy": u.busy.get(), "page": format!("{RELEASES}/latest"),
            "checked": self.store.get("update_checked").and_then(|t| t.parse::<i64>().ok())})
    }
}

// ---- the start

/// Puts a waiting version in its place and starts it. True if it runs, and this process has nothing more to do.
/// No other Oxide starts with this profile in the meantime.
pub fn before_start(profile: &Path) -> bool {
    let Some(p) = Place::new(profile).filter(|p| source().is_some() && p.dir.is_dir()) else { return false };
    let tried = p.tried();
    // The computer was switched off, or Oxide ended, before the program in place had shown that it works. This is it.
    if p.unproven() && tried.as_ref().is_none_or(|t| t.why.is_empty()) {
        let Some(watch) = Watch::new() else { return false };
        return match watch.start(&p, false) {
            Ok(()) => true,
            // If the old one cannot come back now, this one goes on, and the next start watches again.
            Err(why) => go_back(&p, &tried.map_or_else(own, |t| t.version), &why, LOCKED.0) && Command::new(&p.exe).args(std::env::args_os().skip(1)).spawn().is_ok(),
        };
    }
    let Some(news) = p.ready().filter(|n| tried.is_none_or(|t| t.version != n.version) && p.swappable()) else { return false };
    let failed = |why: &str| {
        p.mark(&news.version, why);
        p.drop(&["ready"]);
        false
    };
    if !p.holds(&news) {
        return failed("Its program was removed or changed on this computer, perhaps by a virus scanner.");
    }
    let Some(watch) = Watch::new() else { return false };
    let blocked = |e: io::Error| format!("It could not take the place of the old version: {e}");
    // This takes a while. If the computer is switched off meanwhile, nothing has happened yet.
    let new = match beside(&p.at(FILES[0]), &p.exe) {
        Ok(new) => new,
        Err(e) => return failed(&blocked(e)),
    };
    // Whatever happens from here on, this version is not put in place a second time.
    if !p.mark(&news.version, "") {
        let _ = fs::remove_file(&new);
        return false;
    }
    p.drop(&["ready"]);
    if let Err(e) = swap(&new, &p.exe, &p.at("before.exe"), LOCKED.0) {
        let _ = fs::remove_file(&new);
        if p.exe.exists() {
            return failed(&blocked(e));
        }
        STUCK.set(Some((p, news.version, blocked(e))));
        return false;
    }
    if let Err(why) = watch.start(&p, true) {
        if !go_back(&p, &news.version, &why, LOCKED.0) {
            STUCK.set(Some((p, news.version, why)));
        }
        return false; // this process is the old version
    }
    true
}

/// Puts the old version back, and only then notes why. Until it is back, every start watches the new one again.
fn go_back(p: &Place, version: &str, why: &str, wait: Duration) -> bool {
    eprintln!("update to {version}: {why}");
    let back = swap(&p.at("before.exe"), &p.exe, &p.at("bad.exe"), wait).inspect_err(|e| eprintln!("going back: {e}")).is_ok();
    if back {
        p.mark(version, why);
    }
    back
}
thread_local! {
    /// This process is the old version, and its program could not get back to its place yet: which version is there, and
    /// what was wrong with it.
    static STUCK: RefCell<Option<(Place, String, String)>> = const { RefCell::new(None) };
    /// The first toolbar has come up.
    static UP: Cell<bool> = const { Cell::new(false) };
}
/// Tries the way back once more if it is still blocked. Gives the place of the old program if that does not help.
pub fn last_try(patient: bool) -> Option<PathBuf> {
    let (p, version, why) = STUCK.take()?;
    if go_back(&p, &version, &why, if patient { LOCKED.0 } else { LOCKED.1 }) {
        return None;
    }
    let old = p.at("before.exe");
    STUCK.set(Some((p, version, why)));
    Some(old)
}
/// Whether this is a new version that has not come up yet. If it cannot, it has to end with an error and nothing else,
/// so that the one that watches it goes back.
pub fn on_trial() -> bool {
    app().watched.get().is_some() && !UP.get()
}

fn signal(pid: u32) -> windows::core::HSTRING {
    h(format!("Local\\oxide-up-{pid}"))
}

/// Waits for a sign from the new version.
struct Watch(HANDLE);
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
impl Watch {
    fn new() -> Option<Self> {
        unsafe { CreateEventW(None, true, false, &signal(std::process::id())) }.ok().map(Watch)
    }

    /// Starts the program with what this process was started with. An error says why it does not work. `first` if it has
    /// never been started before.
    fn start(&self, p: &Place, first: bool) -> Outcome<()> {
        let mut c = Command::new(&p.exe);
        c.arg(format!("--watched={}", std::process::id())).args(std::env::args_os().skip(1)).env_remove("OXIDE_TEST_VERSION");
        let mut child = c.spawn().map_err(|e| format!("Windows did not start it: {e}"))?;
        unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        }
        let time = test_var("OXIDE_TEST_PATIENCE").and_then(|t| t.parse().ok()).unwrap_or(PATIENCE);
        let why = match self.wait(&mut child, time, first) {
            None => return Ok(()),
            // Windows is shutting down and ends everything. That says nothing about the new version.
            Some(_) if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 => return Ok(()),
            Some(why) => why,
        };
        let _ = child.kill();
        let _ = child.wait();
        Err(why)
    }

    /// None if the new version is up. Whoever closes its window right away has not seen whether it works, which the next
    /// start will show. But an empty window gets closed too, and that must not go on for ever.
    fn wait(&self, child: &mut Child, ms: u32, first: bool) -> Option<String> {
        let begun = Instant::now();
        let end = begun + Duration::from_millis(ms.into());
        loop {
            if unsafe { WaitForSingleObject(self.0, 50) } == WAIT_OBJECT_0 {
                return None;
            }
            match child.try_wait() {
                Ok(Some(s)) if s.success() => {
                    let up = unsafe { WaitForSingleObject(self.0, 0) } == WAIT_OBJECT_0;
                    return (!up && !(first && begun.elapsed() < HASTY)).then(|| "Its window stayed empty and was closed.".into());
                }
                Ok(Some(s)) => return Some(format!("It ended right after it was started ({s}).")),
                _ if Instant::now() >= end => return Some("Its window did not come up.".into()),
                _ => {}
            }
            // Windows sends messages to every thread that may have windows, and other programs wait for the answer.
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

/// The first toolbar is there, so this version works. `watched` is the process that waits to hear it.
pub fn up(watched: Option<u32>) {
    if UP.replace(true) {
        return;
    }
    let a = app();
    a.store.set("careful_start", "");
    if watched.is_some() {
        // Nothing was saved until now, and what the old version would have needed was left in its place.
        a.save_closed();
        a.session_changed();
        if a.all_windows().iter().any(|w| !w.private) {
            a.store.unset("late");
        }
    }
    say_up(watched);
    after(if testing() { 1000 } else { 5000 }, settle);
}
/// Also when a running Oxide has taken over what this one was started for.
pub fn say_up(watched: Option<u32>) {
    if let Some(pid) = watched {
        unsafe {
            if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &signal(pid)) {
                let _ = SetEvent(e);
                let _ = CloseHandle(e);
            }
        }
    }
}

/// Finishes an update that worked, and tidies up.
fn settle() {
    let a = app();
    if a.update.busy.get() {
        return after(1000, settle); // files are arriving in the folder
    }
    let Some(p) = Place::new(&a.dir).filter(|p| source().is_some() && p.dir.is_dir()) else { return };
    if last_try(false).is_some() {
        return after(10_000, settle); // the way back is still blocked, and before.exe is the only good copy
    }
    let tried = p.tried();
    if p.unproven() && tried.as_ref().is_some_and(|t| t.version == own() && t.why.is_empty()) {
        // Only where Setup has put Oxide. Another copy came without them.
        if p.exe.with_file_name(FILES[1]).is_file() {
            for name in &FILES[1..] {
                let to = p.exe.with_file_name(name);
                let _ = beside(&p.at(name), &to).and_then(|new| patient(Duration::from_secs(1), || fs::rename(&new, &to)));
            }
            crate::default::listed_as(&own(), &p.exe);
        }
        if let Some(w) = a.all_windows().first() {
            w.note(&format!("Oxide is now version {}", own()));
        }
    }
    // One that is ready now came back from a crash, and those do not mix with updates.
    let waits = p.ready().filter(|n| p.swappable() && p.holds(n));
    let _ = fs::rename(p.at("before.exe"), p.at(OLD));
    p.drop(&["before.exe", "bad.exe", "try", "ready.tmp", "tried.tmp"]);
    let _ = fs::remove_file(p.exe.with_file_name(FRESH));
    if waits.is_none() {
        p.drop(&["ready"]);
        p.drop(&FILES);
    }
    match tried {
        Some(t) if newer(&t.version, &own()) => {
            let why = if t.why.is_empty() { "The update was interrupted.".into() } else { t.why };
            a.update_is("failed", News { version: t.version, ..News::default() }, why);
        }
        _ => p.drop(&["tried.json"]),
    }
    if let Some(n) = waits.filter(|_| a.update.state.get().is_empty()) {
        a.update_is("ready", n, String::new());
    }
    a.notify("update");
    sweep();
}

/// Deletes the old program as soon as that is possible.
fn sweep() {
    let Some(p) = Place::new(&app().dir) else { return };
    p.drop(&[OLD]);
    if p.at(OLD).exists() {
        after(if testing() { 1000 } else { 10_000 }, sweep);
    }
    tidy(&p);
}

/// Removes the folder if nothing is left in it, and those of copies that are gone together with their folder.
fn tidy(p: &Place) {
    let names = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.file_name()).collect::<Vec<_>>();
    if names(&p.dir) == [OWNER] {
        p.drop(&[OWNER]);
    }
    let _ = fs::remove_dir(&p.dir);
    let Some(all) = p.dir.parent() else { return };
    for d in names(all).into_iter().map(|n| all.join(n)).filter(|d| *d != p.dir) {
        if fs::read_to_string(d.join(OWNER)).is_ok_and(|exe| Path::new(&exe).parent().is_some_and(|f| !f.exists())) {
            let _ = fs::remove_dir_all(d);
        }
    }
    let _ = fs::remove_dir(all);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crx::tests::Signer;

    fn note(body: &str, by: &[&Signer]) -> Vec<u8> {
        let hash = Sha256::digest(body);
        let signs: Vec<_> = by.iter().map(|s| BASE64_STANDARD.encode(s.sign(&hash))).collect();
        format!("{}\n{body}", signs.join(" ")).into_bytes()
    }
    fn body(version: &str) -> String {
        json!({"version": version, "size": 5, "sha256": "x", "exe": "y", "notes": "Line one\nline two"}).to_string()
    }

    #[test]
    fn only_a_signed_note_counts() {
        let (a, b, c) = (Signer::new(true), Signer::new(true), Signer::new(true));
        let (ka, kb) = (vec![a.key.clone()], vec![b.key.clone()]);
        let good = note(&body("1.2.3"), &[&a]);
        assert_eq!(verify(&good, &ka).unwrap().version, "1.2.3");
        assert!(verify(&good, &kb).is_none() && verify(&good, &[]).is_none() && verify(&good, &[vec![]]).is_none());
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 1;
            // Every bit counts, but for the ends of the signature's text, which say the same in several ways.
            let news = verify(&bad, &ka);
            assert!(news.is_none() || news == verify(&good, &ka) && i < good.iter().position(|b| *b == b'\n').unwrap(), "{i}");
        }
        assert!(verify(&good[..good.len() - 1], &ka).is_none());
        // While the key is being changed, one of two signatures is enough, and so is one of two keys.
        let two = note(&body("1.2.3"), &[&a, &b]);
        assert!(verify(&two, &ka).is_some() && verify(&two, &kb).is_some() && verify(&two, &[c.key.clone()]).is_none());
        assert!(verify(&good, &[c.key.clone(), a.key.clone()]).is_some());
        assert!(verify(b"", &ka).is_none() && verify(b"abc", &ka).is_none() && verify(b"\n", &ka).is_none());
    }

    #[test]
    fn a_signed_note_must_make_sense() {
        let a = Signer::new(true);
        let keys = [a.key.clone()];
        for bad in ["1.2.3-beta", "", "1.2.3.4.5", "../1", "1..2", "v1.2"] {
            assert!(verify(&note(&body(bad), &[&a]), &keys).is_none(), "{bad}");
        }
        for bad in ["{}", "[]", "x", r#"{"version":"1.0","size":0,"sha256":"","exe":""}"#, r#"{"version":"1.0","size":999999999999,"sha256":"","exe":""}"#] {
            assert!(verify(&note(bad, &[&a]), &keys).is_none(), "{bad}");
        }
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0", "0.9.9") && !newer("0.4.0", "0.4.0") && !newer("0.4", "0.4.0") && !newer("0.3.9", "0.4.0"));
    }

    #[test]
    fn a_running_program_changes_places_and_back() {
        let dir = std::env::temp_dir().join(format!("oxide-swap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
        let [exe, new, keep, bad] = ["a.exe", "new.exe", "keep.exe", "bad.exe"].map(|n| dir.join(n));
        fs::copy(&ping, &exe).unwrap();
        fs::write(&new, "the new one").unwrap();
        let mut c = Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        swap(&new, &exe, &keep, LOCKED.1).unwrap();
        assert!(fs::read(&exe).unwrap() == b"the new one" && fs::read(&keep).unwrap() == fs::read(&ping).unwrap() && !new.exists());
        assert!(c.try_wait().unwrap().is_none());
        swap(&keep, &exe, &bad, LOCKED.1).unwrap();
        assert!(fs::read(&exe).unwrap() == fs::read(&ping).unwrap() && fs::read(&bad).unwrap() == b"the new one" && !keep.exists());
        // A virus scanner has taken the new one away.
        fs::rename(&exe, &new).unwrap();
        fs::rename(&bad, &keep).unwrap();
        swap(&keep, &exe, &bad, LOCKED.1).unwrap();
        assert!(fs::read(&exe).unwrap() == b"the new one" && !keep.exists() && !bad.exists());
        let same = beside(&new, &exe).unwrap();
        swap(&same, &exe, &keep, LOCKED.1).unwrap();
        fs::remove_file(&keep).unwrap();
        // Without a new file nothing happens to the old one.
        assert!(swap(&dir.join("none"), &exe, &keep, LOCKED.1).is_err());
        assert!(fs::read(&exe).unwrap() == fs::read(&ping).unwrap() && !keep.exists());
        // Nor while another program holds one of the two.
        let new = dir.join("next.exe");
        fs::write(&new, "the new one").unwrap();
        for f in [&new, &exe] {
            let hold = patient(LOCKED.0, || fs::OpenOptions::new().read(true).share_mode(1).open(f)).unwrap();
            assert!(swap(&new, &exe, &keep, LOCKED.1).is_err());
            assert!(fs::read(&exe).unwrap() == fs::read(&ping).unwrap() && new.exists() && !keep.exists());
            drop(hold);
        }
        swap(&new, &exe, &keep, LOCKED.1).unwrap();
        assert!(fs::read(&exe).unwrap() == b"the new one");
        c.kill().unwrap();
        c.wait().unwrap();
        patient(LOCKED.0, || fs::remove_dir_all(&dir)).unwrap();
    }
}
