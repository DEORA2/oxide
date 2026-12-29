//! Creating WebView2 instances and serving the browser's own `oxide://` pages to them.

use std::cell::Cell;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Interface, Result};

use crate::app::{app, defer};
use crate::util::*;
use crate::{look, spaces};

#[derive(Clone)]
pub struct View {
    pub ctl: ICoreWebView2Controller,
    pub web: ICoreWebView2,
}

impl View {
    /// Creation is asynchronous: `done` runs later on the UI thread, also when it fails. `space` says whose sign-ins
    /// the pages in it have.
    pub fn create(parent: HWND, space: i64, private: bool, done: impl FnOnce(Result<View>) + 'static) {
        let done = Rc::new(Cell::new(Some(done)));
        let tell = done.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, ctl| {
            if let Some(done) = tell.take() {
                done(r.and_then(|_| {
                    let ctl = ctl.ok_or(E_POINTER)?;
                    let web = unsafe { ctl.CoreWebView2()? };
                    Ok(View { ctl, web })
                }));
            }
            Ok(())
        }));
        let go = || -> Result<()> {
            unsafe {
                let env: ICoreWebView2Environment10 = app().env.cast()?;
                let o = env.CreateCoreWebView2ControllerOptions()?;
                o.SetProfileName(&h(spaces::profile_name(space)))?;
                o.SetIsInPrivateModeEnabled(private)?;
                env.CreateCoreWebView2ControllerWithOptions(parent, &o, &handler)
            }
        };
        if let Err(e) = go() {
            eprintln!("create view: {e}");
            defer(move || _ = done.take().map(|done| done(Err(e))));
        }
    }

    pub fn navigate(&self, url: &str) {
        if let Err(e) = unsafe { self.web.Navigate(&h(url)) } {
            eprintln!("navigate {url}: {e}");
        }
    }

    pub fn send(&self, msg: &serde_json::Value) {
        let _ = unsafe { self.web.PostWebMessageAsJson(&h(msg.to_string())) };
    }

    /// Runs a script in the page and gives its value as JSON, "null" if there is none.
    ///
    /// Not by `ExecuteScript`: the engine takes that for a click of the user, and every page that waits for one could
    /// then open tabs.
    pub fn eval(&self, js: &str, done: impl FnOnce(String) + 'static) {
        self.cdp("Runtime.evaluate", &serde_json::json!({"expression": js, "returnByValue": true, "userGesture": false}), move |r| {
            done(r.map_or("null".into(), |r| r["result"]["value"].to_string()));
        });
    }

    /// Calls the engine's own debugging interface. `done` gets None if it refused.
    pub fn cdp(&self, method: &str, params: &serde_json::Value, done: impl FnOnce(Option<serde_json::Value>) + 'static) {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, out| {
            done(r.ok().and_then(|_| serde_json::from_str(&out).ok()));
            Ok(())
        }));
        let _ = unsafe { self.web.CallDevToolsProtocolMethod(&h(method), &h(params.to_string()), &handler) };
    }

    pub fn show(&self, on: bool) {
        let _ = unsafe { self.ctl.SetIsVisible(on) };
    }

    pub fn focus(&self) {
        let _ = unsafe { self.ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }

    /// Puts it into another window, with its page as it is.
    pub fn move_to(&self, parent: HWND) {
        unsafe {
            if let Err(e) = self.ctl.SetParentWindow(parent) {
                eprintln!("moving a page: {e}");
            }
            let _ = self.ctl.NotifyParentWindowPositionChanged();
        }
    }

    pub fn bounds(&self, r: RECT) {
        let _ = unsafe { self.ctl.SetBounds(r) };
    }

    /// What shows where a page paints nothing. `None` is see-through.
    pub fn background(&self, color: Option<look::Rgb>) {
        if let Ok(c) = self.ctl.cast::<ICoreWebView2Controller2>() {
            let [r, g, b] = color.unwrap_or_default();
            let _ = unsafe { c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: if color.is_some() { 255 } else { 0 }, R: r, G: g, B: b }) };
        }
    }

    pub fn zoom(&self, factor: f64) {
        let _ = unsafe { self.ctl.SetZoomFactor(factor) };
    }

    pub fn profile(&self) -> Option<ICoreWebView2Profile> {
        unsafe { self.web.cast::<ICoreWebView2_13>().ok()?.Profile().ok() }
    }

    /// Settings for the browser's own toolbar and menus, which should not act like a web page.
    /// Only the page at `only` may ever load here, whatever happens.
    pub fn lock_down(&self, private: bool, only: &'static str) -> Result<()> {
        unsafe {
            let s = self.web.Settings()?;
            s.SetIsStatusBarEnabled(false)?;
            s.SetIsZoomControlEnabled(false)?;
            s.SetAreDefaultContextMenusEnabled(false)?;
            s.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
            s.SetAreHostObjectsAllowed(false)?;
            if let Ok(s) = s.cast::<ICoreWebView2Settings3>() {
                s.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            if let Ok(s) = s.cast::<ICoreWebView2Settings9>() {
                s.SetIsNonClientRegionSupportEnabled(true)?; // lets CSS mark draggable title bar areas
            }
            let mut token = 0;
            self.web.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    if no_fragment(&get_str(|p| args.Uri(p))) != only {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })), &mut token)?;
            // These pages open nothing themselves. But the engine hands over what an extension opens to the view that has
            // the focus, whichever that is.
            self.web.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?;
                let url = get_str(|p| args.Uri(p));
                if is_web(&url) || url.starts_with("chrome-extension://") || url == "oxide://newtab/" {
                    defer(move || crate::ext::open_tab(&url, spaces::FIRST)); // these views are in its profile
                }
                Ok(())
            })), &mut token)?;
            // If the toolbar or menu process dies, start its page again; it then asks for its state.
            let me = self.clone();
            self.web.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let kind: COREWEBVIEW2_PROCESS_FAILED_KIND = args.map(|a| get(|p| a.ProcessFailedKind(p))).unwrap_or_default();
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                    let v = me.clone();
                    defer(move || v.navigate(only));
                }
                Ok(())
            })), &mut token)?;
            self.web.AddWebResourceRequestedFilter(&h("oxide://*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            self.web.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let uri = get_str(|p| args.Request().and_then(|r| r.Uri(p)));
                    if uri.starts_with("oxide://") {
                        serve(&args, &uri, private)?;
                    }
                }
                Ok(())
            })), &mut token)
        }
    }
}

pub fn read_stream(s: &IStream, limit: usize) -> Vec<u8> {
    let mut out = vec![];
    let mut buf = [0u8; 16384];
    unsafe {
        let _ = s.Seek(0, STREAM_SEEK_SET, None);
        loop {
            let mut n = 0u32;
            let r = s.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n));
            if r.is_err() || n == 0 || out.len() > limit {
                return out;
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
    }
}

macro_rules! ui {
    ($name:literal) => {
        // Debug builds read the files from disk, so UI edits need only a reload.
        if cfg!(debug_assertions) {
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/", $name)).unwrap_or_default()
        } else {
            include_bytes!(concat!("../ui/", $name)).to_vec()
        }
    };
}

pub fn zap_script() -> Vec<u8> {
    ui!("zap.js")
}

/// The extension that hands another browser's sign-ins to Oxide. See signins.rs.
pub fn helper() -> [(&'static str, Vec<u8>); 5] {
    [("manifest.json", ui!("helper/manifest.json")), ("work.js", ui!("helper/work.js")), ("send.html", ui!("helper/send.html")), ("send.js", ui!("helper/send.js")), ("icon.png", ui!("helper/icon.png"))]
}

/// What runs in web pages before their own scripts. Each part checks for itself whether it is wanted.
/// `key` is how the click script proves to Oxide, and to itself in other frames, who is talking.
pub fn page_script(private: bool, key: &str) -> String {
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap_or_default();
    let a = app();
    let st = a.settings.borrow();
    let mut js = String::new();
    if st.shield && st.click_ads != "off" {
        let allow = a.with_settings(private, |s| [&s.shield_allow[..], &s.popup_allow[..]].concat());
        let cfg = serde_json::json!({"key": key, "strict": st.click_ads == "strict", "allow": allow, "signIn": crate::tab::SIGN_IN});
        js += &text(ui!("clicks.js")).replacen("__CONFIG__", &cfg.to_string(), 1);
    }
    if st.cookie_notices {
        let off = a.with_settings(private, |s| s.cookie_off.clone());
        js += &text(ui!("notices.js")).replacen("__CONFIG__", &serde_json::json!({"off": off}).to_string(), 1);
    }
    if !private {
        js += &text(ui!("store.js")); // extensions are off in private windows
    }
    if st.dark_pages {
        js += &boxes_script();
    }
    js
}
/// Keeps text boxes readable on pages that Chromium darkens.
pub fn boxes_script() -> String {
    String::from_utf8(ui!("boxes.js")).unwrap_or_default()
}
/// Finds the article of a page. `what` is "check" or "read".
pub fn extract_script(what: &str) -> String {
    String::from_utf8(ui!("extract.js")).unwrap_or_default().replacen("__WHAT__", &serde_json::json!(what).to_string(), 1)
}
/// Makes everything in a tab as loud as `percent` says. `key` is how a later run proves to the first one that it is
/// Oxide who calls.
pub fn volume_script(percent: u32, key: &str) -> String {
    let js = String::from_utf8(ui!("volume.js")).unwrap_or_default();
    js.replacen("__KEY__", &serde_json::json!(key).to_string(), 1).replacen("__VOLUME__", &(f64::from(percent) / 100.0).to_string(), 1)
}

fn asset(host: &str, path: &str) -> Option<(Vec<u8>, &'static str)> {
    const HTML: &str = "text/html; charset=utf-8";
    const CSS: &str = "text/css; charset=utf-8";
    const JS: &str = "text/javascript; charset=utf-8";
    Some(match path {
        "/" | "" => match host {
            "chrome" => (ui!("chrome.html"), HTML),
            "overlay" => (ui!("overlay.html"), HTML),
            "newtab" | "settings" | "history" | "bookmarks" | "downloads" | "extensions" | "crash" => (ui!("pages.html"), HTML),
            "reader" => (ui!("reader.html"), HTML),
            _ => return None,
        },
        "/licenses.txt" => (include_bytes!("../assets/licenses.txt").to_vec(), "text/plain; charset=utf-8"),
        "/logo.svg" => (ui!("logo.svg"), "image/svg+xml"),
        "/reader.js" => (ui!("reader.js"), JS),
        "/reader.css" => (ui!("reader.css"), CSS),
        "/common.css" => (ui!("common.css"), CSS),
        "/look.css" => (look::css(&app().settings.borrow(), host).into_bytes(), CSS),
        "/common.js" => (ui!("common.js"), JS),
        "/motion.js" => (ui!("motion.js"), JS),
        "/settings.js" => (ui!("settings.js"), JS),
        "/background" => (std::fs::read(app().picture()).ok()?, "image/webp"),
        "/chrome.css" => (ui!("chrome.css"), CSS),
        "/chrome.js" => (ui!("chrome.js"), JS),
        "/overlay.css" => (ui!("overlay.css"), CSS),
        "/overlay.js" => (ui!("overlay.js"), JS),
        "/pages.css" => (ui!("pages.css"), CSS),
        "/pages.js" => (ui!("pages.js"), JS),
        _ => {
            let a = app();
            if let Some(key) = path.strip_prefix("/icon/") {
                let png = a.icons.borrow().get(key).cloned().or_else(|| a.store.icon(key))?;
                (png, "image/png")
            } else if let Some(id) = path.strip_prefix("/ext/") {
                let file = match id {
                    "pending" => a.pending_icon()?,
                    id => a.exts.borrow().iter().find(|e| e.id == id)?.man.icon.clone()?,
                };
                let kind = match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
                    "svg" => "image/svg+xml",
                    "jpg" | "jpeg" => "image/jpeg",
                    "webp" => "image/webp",
                    _ => "image/png",
                };
                (std::fs::read(file).ok()?, kind)
            } else {
                return None;
            }
        }
    })
}

pub fn serve(args: &ICoreWebView2WebResourceRequestedEventArgs, uri: &str, private: bool) -> Result<()> {
    let u = url::Url::parse(uri).ok();
    let found = u.as_ref().and_then(|u| asset(u.host_str().unwrap_or(""), u.path()));
    let (body, kind, code, why) = match found {
        // Private pages start in their own colours, instead of fading over to them.
        Some((b, k)) if private && k.starts_with("text/html") => (String::from_utf8_lossy(&b).replacen("<html lang=\"en\">", "<html lang=\"en\" class=\"private\">", 1).into_bytes(), k, 200, "OK"),
        Some((b, k)) => (b, k, 200, "OK"),
        None => (b"Not found".to_vec(), "text/plain", 404, "Not Found"),
    };
    // The pictures of an article come from its website.
    let pictures = if u.as_ref().and_then(|u| u.host_str()) == Some("reader") { " https: http:" } else { "" };
    let head = format!(
        "Content-Type: {kind}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:{pictures}; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types oxide\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Opener-Policy: same-origin"
    );
    unsafe {
        let stream = SHCreateMemStream(Some(&body));
        let r = app().env.CreateWebResourceResponse(stream.as_ref(), code, &h(why), &h(head))?;
        args.SetResponse(&r)
    }
}
