//! Brings sign-ins over from another browser on this computer: its cookies, and what sites keep in local storage.
//!
//! Firefox leaves its cookies readable for the user, so they are read from a copy of its file. The other browsers
//! lock theirs to themselves, and Oxide does not touch that lock. It gives the user a small extension (ui/helper)
//! to load over there. That browser hands the extension its cookies, and the extension passes them on by opening a
//! page that only this process serves, under an address nobody else knows, once.

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::Interface;

use crate::app::{after, app, defer, msg_window, post, random_key};
use crate::util::*;
use crate::view::View;

/// Name, folder, and the address of the page where extensions are managed.
const LOCKED: &[(&str, &str, &str)] = &[
    ("Chrome", r"Google\Chrome\User Data", "chrome://extensions"),
    ("Edge", r"Microsoft\Edge\User Data", "edge://extensions"),
    ("Brave", r"BraveSoftware\Brave-Browser\User Data", "brave://extensions"),
    ("Vivaldi", r"Vivaldi\User Data", "vivaldi://extensions"),
    ("Opera", r"Opera Software\Opera Stable", "opera://extensions"),
    ("Opera GX", r"Opera Software\Opera GX Stable", "opera://extensions"),
];
/// The folder's name is what the user looks for.
const FOLDER: &str = "Send to Oxide";
const WAIT: Duration = Duration::from_secs(15 * 60);
const LIMIT: u64 = 128 << 20;

pub struct Source {
    pub name: String,
    /// Where to load the helper. Empty if Oxide can read the cookies itself.
    pub page: String,
    dir: PathBuf,
}

/// What arrives from the other browser.
#[derive(Deserialize, Default)]
struct Parcel {
    #[serde(default)]
    cookies: Vec<Cookie>,
    #[serde(default)]
    stores: Vec<Storage>,
}
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
    http_only: bool,
    same_site: String,
    /// Seconds since 1970. None: until the browser closes.
    expiration_date: Option<f64>,
    partition_key: Option<Partition>,
}
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
struct Partition {
    top_level_site: Option<String>,
    has_cross_site_ancestor: Option<bool>,
}
#[derive(Deserialize)]
struct Storage {
    origin: String,
    items: Vec<(String, String)>,
}

/// A transfer that waits for the other browser.
struct Job {
    /// Tells its server to stop.
    end: Arc<AtomicBool>,
    name: String,
    page: String,
    space: i64,
}

thread_local! {
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
    /// Keeps the views below alive between their callbacks; WebView2 crashes if one goes while it loads.
    static WORK: RefCell<Vec<Rc<Work>>> = const { RefCell::new(vec![]) };
}

pub fn sources() -> Vec<Source> {
    let root = |k: &str| crate::guard::test_var("OXIDE_TEST_BROWSERS").map(Into::into).or_else(|| std::env::var_os(k)).map(PathBuf::from).unwrap_or_default();
    let (local, roaming) = (root("LOCALAPPDATA"), root("APPDATA"));
    let mut out: Vec<Source> = LOCKED.iter()
        .map(|(name, dir, page)| Source { name: name.to_string(), page: page.to_string(), dir: if name.starts_with("Opera") { &roaming } else { &local }.join(dir) })
        .filter(|s| s.dir.join("Local State").is_file())
        .collect();
    let mut fox: Vec<PathBuf> = std::fs::read_dir(roaming.join(r"Mozilla\Firefox\Profiles")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("cookies.sqlite").is_file()).collect();
    fox.sort();
    let many = fox.len() > 1;
    for dir in fox {
        let who = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let who = who.split_once('.').map_or(who.as_str(), |x| x.1);
        out.push(Source { name: if many { format!("Firefox ({who})") } else { "Firefox".into() }, page: String::new(), dir });
    }
    out
}

/// Begins. The answer tells the page what the user has to do next, if anything.
pub fn start(index: usize, space: i64) -> Value {
    stop();
    let Some(from) = sources().into_iter().nth(index) else { return json!({"error": "That browser is no longer there"}) };
    if from.page.is_empty() {
        let temp = app().dir.join(format!("import-{}.db", now_ms()));
        std::thread::spawn(move || {
            let r = read_firefox(&from.dir, &temp);
            for end in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{end}", temp.display()));
            }
            post(move || match r {
                Ok(cookies) => store(Parcel { cookies, stores: vec![] }, space),
                Err(e) => tell(json!({"error": e})),
            });
        });
        return json!({"name": from.name});
    }
    match offer(&from, space) {
        Ok(()) => state(),
        Err(e) => json!({"error": format!("Could not prepare the helper: {e}")}),
    }
}

/// The transfer that waits for the other browser, or null.
pub fn state() -> Value {
    JOB.with(|j| j.borrow().as_ref().filter(|j| !j.end.load(Ordering::Relaxed)).map_or(Value::Null, |j| json!({"name": j.name, "page": j.page, "folder": FOLDER, "space": named(j.space)})))
}
/// The space the sign-ins go to, if there is more than one: any page may show the transfer.
fn named(space: i64) -> Option<String> {
    app().space(space).filter(|_| app().usable_spaces().len() > 1).map(|s| s.name)
}
/// A space is being deleted, and a transfer into it makes no sense any more.
pub fn space_ends(space: i64) {
    if JOB.with(|j| j.borrow().as_ref().is_some_and(|j| j.space == space)) {
        stop();
    }
}

/// Ends the transfer that is under way, if any, and removes the helper's files. A helper that is loaded already
/// notices that its files are gone and removes itself.
pub fn stop() {
    if let Some(j) = JOB.with(|j| j.borrow_mut().take()) {
        if !j.end.swap(true, Ordering::Relaxed) {
            tell(json!({"ended": true}));
        }
    }
    let _ = std::fs::remove_dir_all(app().dir.join(FOLDER));
}

pub fn show_folder() {
    crate::downloads::show(&app().dir.join(FOLDER).to_string_lossy());
}
pub fn copy_page() {
    if let Some(p) = JOB.with(|j| j.borrow().as_ref().map(|j| j.page.clone())) {
        crate::tools::write_clipboard(&p);
    }
}

fn tell(mut m: Value) {
    m["type"] = json!("signins");
    app().send_pages(&m);
}

// ---- the helper

fn offer(from: &Source, space: i64) -> std::io::Result<()> {
    let server = TcpListener::bind(("127.0.0.1", 0))?;
    server.set_nonblocking(true)?;
    let key = random_key();
    let to = json!({"url": format!("http://127.0.0.1:{}/{key}", server.local_addr()?.port()), "browser": from.name});
    let dir = app().dir.join(FOLDER);
    std::fs::create_dir_all(&dir)?;
    for (name, body) in crate::view::helper() {
        std::fs::write(dir.join(name), body)?;
    }
    std::fs::write(dir.join("to.json"), to.to_string())?;
    let end = Arc::new(AtomicBool::new(false));
    JOB.with(|j| *j.borrow_mut() = Some(Job { end: end.clone(), name: from.name.clone(), page: from.page.clone(), space }));
    std::thread::spawn(move || {
        let until = Instant::now() + WAIT;
        while !end.load(Ordering::Relaxed) {
            if Instant::now() > until {
                end.store(true, Ordering::Relaxed);
                post(|| {
                    stop();
                    tell(json!({"error": "Nothing arrived in 15 minutes, so Oxide stopped waiting"}));
                });
            } else if let Ok((s, _)) = server.accept() {
                // Browsers open spare connections that stay silent; each gets a thread, so that none holds up the others.
                let (key, end) = (key.clone(), end.clone());
                std::thread::spawn(move || _ = answer(s, &key, &end, space));
            } else {
                std::thread::sleep(Duration::from_millis(80));
            }
        }
    });
    Ok(())
}

fn answer(mut s: TcpStream, key: &str, end: &AtomicBool, space: i64) -> std::io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    let (code, title, text) = match read_parcel(&s, key) {
        Err(e) => return Err(e),
        Ok(None) => ("404 Not Found", "Not found", String::new()),
        Ok(Some(None)) => ("400 Bad Request", "Not understood", "Oxide could not read what arrived. Close this page and press Send to Oxide once more.".into()),
        // Only the first one counts.
        Ok(Some(Some(_))) if end.swap(true, Ordering::Relaxed) => ("410 Gone", "Too late", "Oxide is no longer waiting for this.".into()),
        Ok(Some(Some(p))) => {
            let text = format!("Oxide has received {} cookies. You can close this page. The helper removes itself.", p.cookies.len());
            post(move || {
                store(p, space);
                after(20_000, || {
                    // The other browser reads the helper's files until it is gone. A new transfer has files of its own.
                    if JOB.with(|j| j.borrow().as_ref().is_none_or(|j| j.end.load(Ordering::Relaxed))) {
                        stop();
                    }
                });
            });
            ("200 OK", "Sent to Oxide", text)
        }
    };
    let body = format!("<!doctype html><html lang=en><meta charset=utf-8><title>{title}</title><style>:root{{color-scheme:light dark;font:16px/1.5 'Segoe UI',sans-serif}}body{{max-width:34em;margin:12vh auto;padding:0 24px}}</style><h1>{title}</h1><p>{text}</p>");
    write!(s, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{body}", body.len())?;
    s.flush()
}

/// None if this is not the request Oxide waits for, Some(None) if it cannot be read.
fn read_parcel(s: impl Read, key: &str) -> std::io::Result<Option<Option<Parcel>>> {
    let mut r = BufReader::new(s);
    let mut head = String::new();
    // Header lines end with an empty one. 64 KB are more than any browser sends.
    while !head.ends_with("\r\n\r\n") {
        if (&mut r).take(64 << 10).read_line(&mut head)? == 0 || head.len() > 64 << 10 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
    let mut lines = head.lines();
    if lines.next().and_then(|l| l.strip_suffix(" HTTP/1.1")) != Some(&format!("POST /{key}")) {
        return Ok(None);
    }
    let length = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<u64>().ok());
    let Some(n) = length.filter(|n| *n <= LIMIT) else { return Ok(Some(None)) };
    let mut body = Vec::new();
    r.take(n).read_to_end(&mut body)?;
    // A plain-text form: "data=…" and a line break.
    let data = body.strip_prefix(b"data=").unwrap_or(&body);
    Ok(Some(serde_json::from_slice(data.trim_ascii_end()).ok()))
}

// ---- Firefox

fn read_firefox(dir: &Path, temp: &Path) -> std::result::Result<Vec<Cookie>, String> {
    let fail = |_| "Its cookies are in use. Close Firefox and try again.".to_string();
    std::fs::copy(dir.join("cookies.sqlite"), temp).map_err(|_| fail(()))?;
    let _ = std::fs::copy(dir.join("cookies.sqlite-wal"), format!("{}-wal", temp.display())); // the newest changes
    let read = || -> rusqlite::Result<Vec<Cookie>> {
        let db = Connection::open_with_flags(temp, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        // Other attributes belong to containers and to cookies kept apart by site.
        let mut st = db.prepare("SELECT name,value,host,path,expiry,isSecure,isHttpOnly,sameSite FROM moz_cookies WHERE originAttributes=''")?;
        let rows = st.query_map([], |r| {
            let (domain, secure, expiry): (String, bool, i64) = (r.get(2)?, r.get(5)?, r.get(4)?);
            let same_site = match r.get::<_, i64>(7)? {
                0 if secure => "no_restriction",
                1 => "lax",
                2 => "strict",
                _ => "unspecified",
            };
            Ok(Cookie {
                name: r.get(0)?,
                value: r.get(1)?,
                host_only: !domain.starts_with('.'),
                domain,
                path: r.get(3)?,
                secure,
                http_only: r.get(6)?,
                same_site: same_site.into(),
                // Newer versions count in milliseconds.
                expiration_date: Some(if expiry > 100_000_000_000 { expiry / 1000 } else { expiry } as f64),
                partition_key: None,
            })
        })?;
        rows.collect()
    };
    read().map_err(|_| fail(()))
}

// ---- storing

/// A cookie as Chromium's own interface takes it, or None if it is of no use.
fn param(c: &Cookie, now: f64) -> Option<Value> {
    let host = c.domain.trim_start_matches('.');
    let path = if c.path.starts_with('/') { &c.path } else { "/" };
    let url = format!("{}://{host}/", if c.secure { "https" } else { "http" });
    if host.is_empty() || url::Url::parse(&url).is_err() || c.expiration_date.is_some_and(|t| t <= now) {
        return None;
    }
    let mut p = json!({"name": c.name, "value": c.value, "url": url, "path": path, "secure": c.secure, "httpOnly": c.http_only});
    if !c.host_only {
        p["domain"] = json!(format!(".{host}"));
    }
    if let Some(t) = c.expiration_date {
        p["expires"] = json!(t);
    }
    match c.same_site.as_str() {
        "no_restriction" if c.secure => p["sameSite"] = json!("None"),
        "lax" => p["sameSite"] = json!("Lax"),
        "strict" => p["sameSite"] = json!("Strict"),
        _ => {}
    }
    if let Some(k) = &c.partition_key {
        let site = k.top_level_site.as_ref()?;
        p["partitionKey"] = json!({"topLevelSite": site, "hasCrossSiteAncestor": k.has_cross_site_ancestor.unwrap_or(true)});
    }
    Some(p)
}

struct Work {
    view: View,
    space: i64,
    cookies: RefCell<VecDeque<Value>>,
    stores: RefCell<VecDeque<Storage>>,
    set: Cell<usize>,
    sites: usize,
    ads: usize,
    filled: Cell<usize>,
    /// Waiting for the page of the first entry in `stores`.
    loading: Cell<bool>,
}

/// Fills the profile of the space in which the user asked for it.
fn store(p: Parcel, space: i64) {
    let now = now_ms() as f64 / 1000.0;
    let a = app();
    if a.space(space).is_none() {
        return tell(json!({"error": "The space they were meant for is gone"}));
    }
    // An ad blocker has no use for the cookies of ad servers.
    let (ads, rest): (Vec<_>, Vec<_>) = p.cookies.into_iter().partition(|c| a.shield.ad_host(c.domain.trim_start_matches('.')));
    let mut hosts = HashSet::new();
    let cookies: VecDeque<Value> = rest.iter().filter_map(|c| {
        let v = param(c, now)?;
        hosts.insert(c.domain.trim_start_matches('.').trim_start_matches("www.").to_string());
        Some(v)
    }).collect();
    let stores: VecDeque<Storage> = p.stores.into_iter().filter(|s| url::Url::parse(&s.origin).is_ok_and(|u| is_web(&s.origin) && u.origin().ascii_serialization() == s.origin)).collect();
    // A view of its own: the tabs stay as they are, and private windows have nothing to do with it.
    View::create(msg_window(), space, false, move |v| {
        let Ok(view) = v else { return tell(json!({"error": "The engine did not answer"})) };
        view.show(false);
        let w = Rc::new(Work { view, space, cookies: RefCell::new(cookies), stores: RefCell::new(stores), set: Cell::new(0), sites: hosts.len(), ads: ads.len(), filled: Cell::new(0), loading: Cell::new(false) });
        WORK.with(|a| a.borrow_mut().push(w.clone()));
        let any = !w.stores.borrow().is_empty();
        if any && prepare(&w).is_err() {
            w.stores.borrow_mut().clear();
        }
        let me = Rc::downgrade(&w);
        after(120_000, move || _ = me.upgrade().map(finish)); // should a page never answer
        next(w);
    });
}

const BATCH: usize = 50;

fn next(w: Rc<Work>) {
    let batch: Vec<Value> = {
        let mut c = w.cookies.borrow_mut();
        let n = c.len().min(BATCH);
        c.drain(..n).collect()
    };
    if batch.is_empty() {
        return defer(move || next_store(w));
    }
    let (view, n) = (w.view.clone(), batch.len());
    let all = json!({"cookies": batch});
    view.cdp("Network.setCookies", &all, move |ok| {
        if ok.is_some() {
            w.set.set(w.set.get() + n);
            return next(w);
        }
        // One bad cookie spoils its batch, so these go one by one.
        let left = Rc::new(Cell::new(n));
        for c in &batch {
            let (w, left) = (w.clone(), left.clone());
            w.view.clone().cdp("Network.setCookie", c, move |r| {
                if r.is_some_and(|r| r["success"] == true) {
                    w.set.set(w.set.get() + 1);
                }
                left.set(left.get() - 1);
                if left.get() == 0 {
                    next(w);
                }
            });
        }
    });
}

/// Local storage belongs to a site and can only be filled from a page there. This view gets an empty page for every
/// address, so nothing is loaded from the network.
fn prepare(w: &Rc<Work>) -> windows::core::Result<()> {
    let web = &w.view.web;
    let mut token = 0;
    w.view.cdp("Network.enable", &json!({}), |_| {});
    w.view.cdp("Network.setBypassServiceWorker", &json!({"bypass": true}), |_| {});
    unsafe {
        web.cast::<ICoreWebView2_22>()?.AddWebResourceRequestedFilterWithRequestSourceKinds(&h("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT)?; // not the workers of open tabs
        web.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                let body = SHCreateMemStream(Some(b"<!doctype html><title>Oxide</title>"));
                args.SetResponse(&app().env.CreateWebResourceResponse(body.as_ref(), 200, &h("OK"), &h("Content-Type: text/html\r\nCache-Control: no-store"))?)?;
            }
            Ok(())
        })), &mut token)?;
        let me = Rc::downgrade(w);
        web.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, _| {
            let Some(w) = me.upgrade().filter(|w| w.loading.replace(false)) else { return Ok(()) };
            let Some(s) = w.stores.borrow_mut().pop_front() else { return Ok(()) };
            let js = format!("(()=>{{let n=0;if(location.origin==={})for(const [k,v] of {})try{{localStorage.setItem(k,v);n++}}catch{{}}return n}})()", json!(s.origin), json!(s.items));
            let view = w.view.clone();
            view.eval(&js, move |n| {
                if n.parse::<usize>().is_ok_and(|n| n > 0) {
                    w.filled.set(w.filled.get() + 1);
                }
                defer(move || next_store(w));
            });
            Ok(())
        })), &mut token)
    }
}

fn next_store(w: Rc<Work>) {
    let to = w.stores.borrow().front().map(|s| s.origin.clone());
    match to {
        Some(o) => {
            w.loading.set(true);
            w.view.navigate(&format!("{o}/"));
        }
        None => finish(w),
    }
}

/// Never called from inside one of the view's own callbacks, where closing it would crash.
fn finish(w: Rc<Work>) {
    let mine = WORK.with(|a| {
        let mut a = a.borrow_mut();
        a.iter().position(|x| Rc::ptr_eq(x, &w)).map(|i| a.remove(i))
    });
    if mine.is_some() {
        tell(json!({"cookies": w.set.get(), "sites": w.sites, "ads": w.ads, "stores": w.filled.get(), "space": named(w.space)}));
        let _ = unsafe { w.view.ctl.Close() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(v: Value) -> Cookie {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn cookies_keep_their_limits() {
        let c = cookie(json!({"name": "a", "value": "1", "domain": "www.x.com", "hostOnly": true, "path": "/in", "secure": true, "httpOnly": true, "sameSite": "strict", "expirationDate": 2000.5, "session": false, "storeId": "0"}));
        let p = param(&c, 1000.0).unwrap();
        assert_eq!(p, json!({"name": "a", "value": "1", "url": "https://www.x.com/", "path": "/in", "secure": true, "httpOnly": true, "sameSite": "Strict", "expires": 2000.5}));
        assert!(param(&c, 3000.0).is_none(), "over");
        let p = param(&cookie(json!({"name": "s", "value": "", "domain": ".x.com", "path": "/", "sameSite": "no_restriction"})), 0.0).unwrap();
        assert_eq!(p, json!({"name": "s", "value": "", "url": "http://x.com/", "domain": ".x.com", "path": "/", "secure": false, "httpOnly": false}));
        let p = param(&cookie(json!({"name": "p", "domain": "f.com", "secure": true, "partitionKey": {"topLevelSite": "https://x.com", "hasCrossSiteAncestor": true}})), 0.0).unwrap();
        assert_eq!(p["partitionKey"], json!({"topLevelSite": "https://x.com", "hasCrossSiteAncestor": true}));
        for bad in ["", ".", "a b/c", "x.com/y@z"] {
            let _ = param(&cookie(json!({"name": "a", "domain": bad})), 0.0); // must not panic
        }
        assert!(param(&cookie(json!({"name": "a", "domain": "."})), 0.0).is_none());
    }

    #[test]
    fn only_the_right_request_counts() {
        let ask = |head: &str, body: &str| read_parcel(format!("{head}\r\nHost: 127.0.0.1\r\ncontent-length: {}\r\n\r\n{body}", body.len()).as_bytes(), "k1");
        let good = r#"data={"cookies":[{"name":"a","value":"ü=1","domain":"x.com"}],"stores":[{"origin":"https://x.com","items":[["k","v"]]}]}"#;
        let p = ask("POST /k1 HTTP/1.1", &format!("{good}\r\n")).unwrap().unwrap().unwrap();
        assert!(p.cookies.len() == 1 && p.cookies[0].value == "ü=1" && p.stores[0].items == [("k".to_string(), "v".to_string())]);
        for head in ["POST /k2 HTTP/1.1", "GET /k1 HTTP/1.1", "POST /k1x HTTP/1.1", "POST / HTTP/1.1", "OPTIONS /k1 HTTP/1.1"] {
            assert!(ask(head, good).unwrap().is_none(), "{head}");
        }
        assert!(ask("POST /k1 HTTP/1.1", "data={").unwrap().unwrap().is_none());
        assert!(read_parcel(&b"POST /k1 HTTP/1.1\r\nHost: x"[..], "k1").is_err());
        assert!(read_parcel(&vec![b'a'; 1 << 20][..], "k1").is_err());
        let huge = format!("POST /k1 HTTP/1.1\r\nContent-Length: {}\r\n\r\n", u64::MAX);
        assert!(read_parcel(huge.as_bytes(), "k1").unwrap().unwrap().is_none());
    }

    #[test]
    fn reads_firefox() {
        let d = std::env::temp_dir().join(format!("oxide-fox-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let db = Connection::open(d.join("cookies.sqlite")).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE moz_cookies(id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL DEFAULT '', name TEXT, value TEXT, host TEXT, path TEXT, expiry INTEGER, isSecure INTEGER, isHttpOnly INTEGER, sameSite INTEGER);
            INSERT INTO moz_cookies(originAttributes,name,value,host,path,expiry,isSecure,isHttpOnly,sameSite) VALUES ('','a','1','.x.com','/',2000000000,1,1,0),('','b','2','y.com','/p',2000000000000,0,0,1),('^userContextId=2','c','3','z.com','/',2000000000,1,0,0);").unwrap();
        // Firefox is still running: its newest changes are in the second file only.
        let got = read_firefox(&d, &d.join("copy.db")).unwrap();
        assert_eq!(got.iter().map(|c| (c.name.as_str(), c.host_only, c.same_site.as_str(), c.expiration_date)).collect::<Vec<_>>(),
            [("a", false, "no_restriction", Some(2e9)), ("b", true, "lax", Some(2e9))]);
        assert!(read_firefox(&d.join("nothing"), &d.join("copy2.db")).is_err());
        drop(db);
        let _ = std::fs::remove_dir_all(d);
    }
}
