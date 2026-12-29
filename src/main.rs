#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod carry;
mod crx;
mod deck;
mod default;
mod downloads;
mod ext;
mod guard;
mod import;
mod ipc;
mod keys;
mod look;
mod menus;
mod notice;
mod omnibox;
mod rules;
mod scan;
mod shield;
mod signins;
mod spaces;
mod store;
mod tab;
mod tools;
mod update;
mod util;
mod view;
mod window;

use serde_json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcess, PROCESS_SYNCHRONIZE, ReleaseMutex, TerminateProcess, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

use app::App;
use util::h;
use window::{Open, Window};

const MSG_CLASS: PCWSTR = w!("OxideMessages");

fn main() {
    guard::first();
    let args = Args::parse(std::env::args().skip(1));
    let watched = args.watched.is_some();
    let r = run(args);
    if let Err(e) = &r {
        // The version that watches this one takes over, and has a word for it in its settings.
        if !watched {
            let text = format!("Oxide could not start.\n\n{e}");
            unsafe {
                MessageBoxW(None, &h(text), w!("Oxide"), MB_OK | MB_ICONERROR);
            }
        }
    }
    if let Some(old) = update::last_try(true) {
        let text = format!("The new version of Oxide does not work here, and another program keeps the old one from coming back. If Oxide does not start next time, run its setup file again.\n\nThe old version is here:\n{}", old.display());
        unsafe {
            MessageBoxW(None, &h(text), w!("Oxide"), MB_OK | MB_ICONWARNING);
        }
    }
    // Everything is saved. The usual way out ends all other threads first and then lets each library tidy up, and now and
    // then WebView2 waits for one of those threads for ever. What is left would hold on to the program's file, and the
    // next start would wait for its answer.
    let code = u32::from(r.is_err());
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code);
    }
    std::process::exit(code as i32);
}

fn run(args: Args) -> std::result::Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let usual = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?).join("OxideBrowser");
    guard::clean_environment(args.data_dir.as_deref(), &usual);
    let dir = match args.data_dir {
        Some(d) => std::path::absolute(d)?,
        None => usual,
    };
    std::fs::create_dir_all(&dir)?;

    if let Some(pid) = args.after_crash.or(args.after_update) {
        // It still holds the profile, and would otherwise take our launch as a request to open a window.
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(p, 10_000);
                let _ = CloseHandle(p);
            }
        }
    }

    // One process per profile folder: a second launch passes its addresses on and exits.
    let name = instance_name(&dir);
    if hand_over(&name, &args.urls, args.private) {
        update::say_up(args.watched);
        return Ok(());
    }
    if guard::step_down() {
        return Ok(());
    }
    // Two starts at the same moment: the second waits here until the first can take its addresses.
    // A new version that is being tried does so in the turn of the old one.
    let turn = if args.watched.is_none() { Turn::take(&name) } else { None };
    if hand_over(&name, &args.urls, args.private) {
        update::say_up(args.watched);
        return Ok(());
    }
    if args.watched.is_none() && args.after_crash.is_none() && update::before_start(&dir) {
        return Ok(());
    }

    let settings = store::Settings::load(&dir.join("settings.json"));
    let shield = shield::Shield::start(dir.join("filters"), settings.shield_custom.clone());
    let db = store::Store::open(dir.join("browser.db"))?;
    db.close_stale_downloads();
    spaces::erase_first(&db, &dir);

    let hwnd = message_window(&name)?;
    app::set_msg_window(hwnd);
    window::register_classes()?;
    let env = create_environment(&dir.join("engine"))?;
    let a = Rc::new(App::new(env, dir, db, settings, shield));
    a.clean_staging();
    a.restarted.set(args.after_crash.map(|_| "crash"));
    a.watched.set(args.watched);
    a.watch_engine();
    app::set_app(a.clone());
    signins::stop(); // the files of an unfinished transfer from last time
    default::renew();

    downloads::finish_scans();
    let win = open_first_windows(&a, &args.urls, args.private, args.after_crash.or(args.after_update).is_some())?;
    drop(turn);

    if let Some(d) = args.extension {
        a.prepare_folder_ext(&win, &std::path::absolute(d)?); // still asks before installing
    }
    app::after(5_000, App::tick);

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    signins::stop();
    let a = app::app();
    a.unwatch_engine();
    let erase = spaces::erased(&a.store);
    a.store.finish();
    if !erase.is_empty() {
        let _ = unsafe { DestroyWindow(hwnd) }; // a start in the meantime must not wait for an answer
        spaces::erase_last(&a.dir, &erase);
    }
    if args.watched.is_some() && msg.wParam.0 != 0 {
        return Err("The engine stopped.".into()); // the version that watches this one has to hear of it
    }
    Ok(())
}

#[derive(Default)]
struct Args {
    urls: Vec<String>,
    private: bool,
    data_dir: Option<PathBuf>,
    extension: Option<PathBuf>,
    /// Set when Oxide restarts itself: the process that is about to end.
    after_crash: Option<u32>,
    /// The same, but to use a newer engine or a new version.
    after_update: Option<u32>,
    /// Set for a new version on its first start: the process of the old one, which waits to hear that it works.
    watched: Option<u32>,
}

impl Args {
    fn parse(it: impl Iterator<Item = String>) -> Self {
        let mut out = Args::default();
        let mut it = it;
        while let Some(a) = it.next() {
            if a == "--open" {
                // From Windows: one address that another program chose. Whatever follows is not an option.
                out.urls.extend(it.next());
                break;
            } else if a == "--private" {
                out.private = true;
            } else if let Some(d) = a.strip_prefix("--data-dir=") {
                out.data_dir = Some(d.into());
            } else if let Some(d) = a.strip_prefix("--load-extension=") {
                out.extension = Some(d.into());
            } else if let Some(p) = a.strip_prefix("--after-crash=") {
                out.after_crash = p.parse().ok();
            } else if let Some(p) = a.strip_prefix("--after-update=") {
                out.after_update = p.parse().ok();
            } else if let Some(p) = a.strip_prefix("--watched=") {
                out.watched = p.parse().ok();
            } else if !a.starts_with("--") {
                // A relative file name has to be resolved here, before it reaches another process.
                let full = std::path::absolute(&a).ok().filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned());
                out.urls.push(full.unwrap_or(a));
            }
        }
        out
    }
}

/// Addresses from the command line may come from other programs, so only pages may open:
/// no internal pages, and nothing that runs script.
fn external_url(text: &str) -> Option<String> {
    let t = omnibox::resolve(text, "")?;
    let ok = util::is_web(t.url()) || t.url().starts_with("file:") && !rules::remote_file(t.url());
    ok.then(|| t.url().to_string())
}

fn open_first_windows(a: &Rc<App>, urls: &[String], private: bool, again: bool) -> Result<Rc<Window>> {
    // Those that came while Oxide was restarting are older.
    let mut late: Vec<String> = vec![];
    if let Some(t) = a.store.get("late").filter(|_| !private) {
        late = serde_json::from_str(&t).unwrap_or_default();
        if !update::on_trial() {
            a.store.unset("late");
        }
    }
    let urls: Vec<String> = late.iter().chain(urls).filter_map(|u| external_url(u)).collect();
    // Something in the last session keeps bringing the engine down. Its tabs come back, but none of them loads by itself.
    let careful = a.store.get("careful_start").is_some_and(|v| v == "1");
    if careful {
        a.restarted.set(Some("careful"));
    }
    let restore = again || careful || a.settings.borrow().startup == "restore";
    let saved: Vec<Value> = a.store.get("session").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut last = None;
    if !private {
        a.session_kept.set(true); // here or in the list of closed windows, right below
        for (i, s) in saved.iter().enumerate() {
            if restore {
                let win = Window::open(false, Some(s))?;
                win.restore(s, careful);
                last = Some(win);
            } else if i == 0 {
                last = Some(Window::open(false, Some(s))?); // same place on screen, fresh tabs
            }
            if !restore && app::has_pages(s) {
                a.remember_closed(serde_json::json!({"window": s})); // one step away under "Recently closed"
            }
        }
    }
    let win = match last {
        Some(w) => w,
        None => Window::open(private, None)?,
    };
    for u in &urls {
        win.new_tab(u, Open::Front);
    }
    if win.tabs.borrow().is_empty() {
        win.new_tab("oxide://newtab/", Open::Front);
    }
    Ok(win)
}

fn create_environment(user_data: &Path) -> std::result::Result<ICoreWebView2Environment, Box<dyn std::error::Error>> {
    let options = CoreWebView2EnvironmentOptions::default();
    let scheme = CoreWebView2CustomSchemeRegistration::new("oxide".into());
    unsafe {
        scheme.set_treat_as_secure(true);
        scheme.set_has_authority_component(true); // each page gets its own origin; no site is allowed in
        options.set_scheme_registrations(vec![Some(scheme.into())]);
        options.set_are_browser_extensions_enabled(true);
        // Edge and Chrome ask before a website may reach programs on this PC or devices in the home network. WebView2
        // has the same check, but only for those who ask for it.
        options.set_additional_browser_arguments("--enable-features=msWebViewAllowLocalNetworkAccessChecks".into());
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let (tx, rx) = std::sync::mpsc::channel();
    let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, env| {
        let _ = tx.send(r.and_then(|_| env.ok_or(E_POINTER.into())));
        Ok(())
    }));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &h(user_data.to_string_lossy()), &options, &done).map_err(|e| {
            format!("The Microsoft Edge WebView2 Runtime is needed and could not be loaded. It is free from https://developer.microsoft.com/microsoft-edge/webview2/consumer/\n\n{e}")
        })?;
    }
    Ok(wait_with_pump(rx)??)
}

fn instance_name(dir: &Path) -> String {
    let mut s = DefaultHasher::new();
    dir.to_string_lossy().to_lowercase().hash(&mut s);
    format!("oxide-{:016x}", s.finish())
}

fn message_window(name: &str) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpszClassName: MSG_CLASS, lpfnWndProc: Some(message_proc), hInstance: inst, ..Default::default() };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        CreateWindowExW(WINDOW_EX_STYLE(0), MSG_CLASS, &h(name), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(inst), None)
    }
}

/// The right to start with a profile, which one process has at a time.
struct Turn(HANDLE);
impl Turn {
    fn take(name: &str) -> Option<Self> {
        unsafe {
            let m = CreateMutexW(None, false, &h(format!("Local\\{name}-start"))).ok()?;
            let turn = WaitForSingleObject(m, 120_000);
            if turn == WAIT_OBJECT_0 || turn == WAIT_ABANDONED {
                return Some(Turn(m));
            }
            let _ = CloseHandle(m);
        }
        None
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

const COPY_URLS: usize = 0x0F1D;

fn hand_over(name: &str, urls: &[String], private: bool) -> bool {
    unsafe {
        let Ok(other) = FindWindowExW(Some(HWND_MESSAGE), None, MSG_CLASS, &h(name)) else { return false };
        let body = serde_json::json!({"urls": urls, "private": private}).to_string();
        let data = COPYDATASTRUCT { dwData: COPY_URLS, cbData: body.len() as u32, lpData: body.as_ptr() as *mut _ };
        // Let the running copy come to the front; Windows otherwise only flashes its button.
        let mut pid = 0;
        GetWindowThreadProcessId(other, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        // The answer is 0 while the running copy is still starting, and cannot take anything yet.
        let mut answer = 0;
        let sent = SendMessageTimeoutW(other, WM_COPYDATA, WPARAM(0), LPARAM(&raw const data as isize), SMTO_ABORTIFHUNG, 5000, Some(&mut answer));
        sent.0 != 0 && answer == 1
    }
}

fn received(body: &[u8]) {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return };
    let private = v["private"] == true;
    app::defer(move || {
        let a = app::app();
        // The windows are closed already, and the copy that is about to start opens these. Or this version is on trial, and
        // if it has to go, the one before it opens them.
        if !private && (a.leaving.get() || update::on_trial()) {
            let mut late: Vec<Value> = a.store.get("late").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            late.extend(v["urls"].as_array().into_iter().flatten().cloned());
            a.store.set("late", &Value::Array(late).to_string());
        }
        if a.leaving.get() {
            return;
        }
        let found = a.all_windows().into_iter().rev().find(|w| w.private == private);
        let urls: Vec<String> = v["urls"].as_array().into_iter().flatten().filter_map(|u| external_url(u.as_str()?)).collect();
        let (win, fresh) = match found {
            Some(w) => (w, false),
            None => match Window::open(private, None) {
                Ok(w) => (w, true),
                Err(_) => return,
            },
        };
        for u in &urls {
            win.new_tab(u, Open::Front);
        }
        if urls.is_empty() {
            if fresh { win.new_tab("oxide://newtab/", Open::Front) } else { return win.front() };
        }
        win.front();
    });
}

extern "system" fn message_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        app::WM_JOBS => app::run_jobs(),
        WM_TIMER => app::run_timer(wp.0),
        WM_COPYDATA => unsafe {
            let d = &*(lp.0 as *const COPYDATASTRUCT);
            if d.dwData != COPY_URLS || app::try_app().is_none() {
                return LRESULT(0);
            }
            if !d.lpData.is_null() && d.cbData < 1 << 20 {
                received(std::slice::from_raw_parts(d.lpData.cast(), d.cbData as usize));
            }
            return LRESULT(1);
        },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_programs_can_only_open_pages() {
        assert_eq!(external_url("https://a.com/x").as_deref(), Some("https://a.com/x"));
        assert_eq!(external_url("oxide://settings"), None);
        assert_eq!(external_url("javascript:alert(1)"), None);
        assert_eq!(external_url("data:text/html,x"), None);
    }

    #[test]
    fn arguments() {
        let a = Args::parse(["--private", "--data-dir=C:\\x", "a.com", "--unknown"].into_iter().map(String::from));
        assert!(a.private && a.urls == ["a.com"] && a.data_dir == Some("C:\\x".into()));
        // A link from another program must not be able to bring options along.
        let a = Args::parse(["--open", "https://x.example/", "--data-dir=C:\\evil", "--load-extension=C:\\evil"].into_iter().map(String::from));
        assert!(a.urls == ["https://x.example/"] && a.data_dir.is_none() && a.extension.is_none());
        let a = Args::parse(["--open", "https://x.example/", "--watched=5"].into_iter().map(String::from));
        assert!(a.watched.is_none());
        let a = Args::parse(["--open", "--private"].into_iter().map(String::from));
        assert!(!a.private);
    }
}
