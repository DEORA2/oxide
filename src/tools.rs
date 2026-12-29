//! Things done to the page in a tab: the context menu, screenshots, hiding elements, permissions and dark pages.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{Interface, Result};

use crate::app::{app, defer, post};
use crate::tab::Tab;
use crate::util::*;
use crate::window::{Open, Window};
use crate::{downloads, omnibox, shield, view};

/// The question the page is waiting on while its context menu is open.
pub struct Context {
    args: ICoreWebView2ContextMenuRequestedEventArgs,
    wait: ICoreWebView2Deferral,
    pub tab: u32,
    /// Where in the page it was asked for, in screen pixels.
    pub at: POINT,
}

impl Context {
    /// Lets the engine run one of its own entries, or nothing.
    pub fn finish(self, command: Option<i32>) {
        unsafe {
            if let Some(id) = command {
                let _ = self.args.SetSelectedCommandId(id);
            }
            let _ = self.args.SetHandled(true);
            let _ = self.wait.Complete();
        }
    }
}

const KINDS: &[(&str, COREWEBVIEW2_PERMISSION_KIND)] = &[
    ("camera", COREWEBVIEW2_PERMISSION_KIND_CAMERA),
    ("microphone", COREWEBVIEW2_PERMISSION_KIND_MICROPHONE),
    ("location", COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION),
    ("notifications", COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS),
    ("clipboard", COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ),
    ("network", COREWEBVIEW2_PERMISSION_KIND(15)), // programs on this PC and devices beside it; the crate has no name for it yet
    ("sensors", COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS),
    ("downloads", COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS),
    ("files", COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE),
    ("autoplay", COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY),
    ("fonts", COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS),
    ("midi", COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES),
    ("windows", COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT),
];

/// Every answer sites have been given, as `{origin, kind, state}`.
pub fn permissions(p: &ICoreWebView2Profile, done: impl FnOnce(Vec<Value>) + 'static) {
    let Ok(p) = p.cast::<ICoreWebView2Profile4>() else { return };
    let handler = GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
        let mut out = vec![];
        if let Some(list) = list {
            let n: u32 = get(|p| unsafe { list.Count(p) });
            for i in 0..n {
                let Ok(x) = (unsafe { list.GetValueAtIndex(i) }) else { continue };
                let kind: COREWEBVIEW2_PERMISSION_KIND = get(|p| unsafe { x.PermissionKind(p) });
                let state: COREWEBVIEW2_PERMISSION_STATE = get(|p| unsafe { x.PermissionState(p) });
                {
                    // One this version has no name for goes by its number, and can be taken back all the same.
                    let name = KINDS.iter().find(|k| k.1 == kind).map_or_else(|| kind.0.to_string(), |k| k.0.to_string());
                    out.push(json!({"origin": get_str(|p| unsafe { x.PermissionOrigin(p) }), "kind": name, "state": if state == COREWEBVIEW2_PERMISSION_STATE_ALLOW { "allow" } else { "deny" }}));
                }
            }
        }
        done(out);
        Ok(())
    }));
    let _ = unsafe { p.GetNonDefaultPermissionSettings(&handler) };
}

pub fn set_permission(p: &ICoreWebView2Profile, origin: &str, kind: &str, state: &str, done: impl FnOnce() + 'static) {
    let known = KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).or_else(|| kind.parse().ok().map(COREWEBVIEW2_PERMISSION_KIND));
    let (Ok(p), Some(k)) = (p.cast::<ICoreWebView2Profile4>(), known) else { return };
    let state = match state {
        "allow" => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        "deny" => COREWEBVIEW2_PERMISSION_STATE_DENY,
        _ => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
    };
    let handler = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
        done();
        Ok(())
    }));
    let _ = unsafe { p.SetPermissionState(k, &h(origin), state, &handler) };
}

/// Scheme, host and port of an address.
pub fn origin(url: &str) -> String {
    url::Url::parse(url).map(|u| u[..url::Position::BeforePath].to_string()).unwrap_or_default()
}

/// A selector comes from a script in the page, so it may only be a selector.
fn plain_selector(s: &str) -> bool {
    !s.is_empty() && s.len() <= 500 && !s.contains(['{', '}', '<', ';', '@']) && !s.contains("/*")
}

pub fn hide_css(selectors: &[String]) -> String {
    selectors.iter().filter(|s| plain_selector(s)).map(|s| format!("{s}{{display:none!important}}\n")).collect()
}

/// YouTube paints a moving glow around a video and cuts its corners round. Both make the graphics card put every frame
/// together with the page, where it could show the video as it is: twice the work for the same picture.
pub fn light_css(url: &str) -> &'static str {
    let host = host_of(url);
    if host == "youtube.com" || host.ends_with(".youtube.com") {
        "#cinematics,#cinematics-container{display:none!important}ytd-watch-flexy #ytd-player{border-radius:0!important}"
    } else {
        ""
    }
}

impl Tab {
    /// Called when the page asks for a context menu. Text fields keep the engine's own, with its spelling help.
    pub fn on_context_menu(self: &Rc<Self>, args: ICoreWebView2ContextMenuRequestedEventArgs) -> Result<()> {
        unsafe {
            let target = args.ContextMenuTarget()?;
            if get_bool(|p| target.IsEditable(p)) {
                return Ok(());
            }
            let wait = args.GetDeferral()?;
            let at: POINT = get(|p| args.Location(p));
            args.SetHandled(true)?;
            let (t, win) = (self.clone(), self.win.upgrade());
            defer(move || {
                let data = t.context_data(&args, &target);
                let ctx = Context { args, wait, tab: t.id, at };
                match win {
                    Some(w) => w.open_page_menu(ctx, data),
                    None => ctx.finish(None),
                }
            });
            Ok(())
        }
    }

    unsafe fn context_data(&self, args: &ICoreWebView2ContextMenuRequestedEventArgs, target: &ICoreWebView2ContextMenuTarget) -> Value {
        unsafe {
            let kind: COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND = get(|p| target.Kind(p));
            let some = |has: bool, s: String| if has { json!(s) } else { Value::Null };
            let source = get_str(|p| target.SourceUri(p));
            let link = some(get_bool(|p| target.HasLinkUri(p)), get_str(|p| target.LinkUri(p)));
            let text = get_str(|p| target.SelectionText(p));
            let url = self.url.borrow().clone();
            json!({"link": link, "image": some(kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE && !source.is_empty(), source),
                "video": kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_VIDEO, "text": some(!text.trim().is_empty(), text.trim().chars().take(2000).collect()),
                "engine": args.MenuItems().map(|l| items(&l, false)).unwrap_or_default(), "search": app().settings.borrow().search_name(),
                "back": self.can_back.get(), "forward": self.can_fwd.get(), "web": is_web(&url), "marked": app().store.bookmark(&url).is_some()})
        }
    }

    /// Runs `ui/zap.js` at a place in the page; `up` steps outwards from what is there.
    pub fn outline(&self, at: POINT, up: i32, draw: bool, done: impl FnOnce(Value) + 'static) {
        let Some(v) = self.view() else { return };
        let js = String::from_utf8_lossy(&view::zap_script()).replacen("__ARGS__", &json!([at.x, at.y, up, draw]).to_string(), 1);
        v.eval(&js, move |out| done(serde_json::from_str(&out).unwrap_or_default()));
    }

    /// Hides something on this site from now on.
    pub fn hide_for_good(&self, selector: &str) {
        let (host, url) = (self.page_host(), self.url.borrow().clone());
        if !is_web(&url) || !plain_selector(selector) {
            return;
        }
        let a = app();
        let mut hidden = a.settings.borrow().hidden.clone();
        let list = hidden.entry(host).or_default();
        if !list.iter().any(|s| s == selector) {
            list.push(selector.into());
        }
        // A private window leaves no trace of the sites visited in it.
        if !self.private {
            a.update_settings(&json!({"hidden": hidden}));
        }
        if let Some(v) = self.view() {
            v.eval(&shield::inject_css_js(&hide_css(&[selector.into()])), |_| {});
        }
    }

    /// Whether Chromium's own darkening should be on for a page.
    fn wants_dark(&self, url: &str) -> bool {
        let a = app();
        let st = a.settings.borrow();
        st.dark_pages && a.dark.get() && is_web(url) && !a.with_settings(self.private, |s| s.dark_off_for(&host_of(url)))
    }
    /// True if that changes the look of the page.
    pub fn fit_dark(&self, url: &str) -> bool {
        let on = self.wants_dark(url);
        let v = self.view().filter(|_| self.darkened.get() != on);
        if let Some(v) = &v {
            self.darkened.set(on);
            // Without a value the page gets its own look back.
            v.cdp("Emulation.setAutoDarkModeOverride", &if on { json!({"enabled": true}) } else { json!({}) }, |_| {});
        }
        v.is_some()
    }

    /// Puts the largest video of the page in a small window that stays on top, or takes it back.
    pub fn pop_out(self: &Rc<Self>) {
        const JS: &str = "(async()=>{if(document.pictureInPictureElement){await document.exitPictureInPicture();return'ok'}\
            const v=[...document.querySelectorAll('video')].filter(v=>v.readyState>0&&v.videoWidth).sort((a,b)=>(!b.paused-!a.paused)||b.clientWidth*b.clientHeight-a.clientWidth*a.clientHeight)[0];\
            if(!v)return'none';v.disablePictureInPicture=false;try{await v.requestPictureInPicture();return'ok'}catch(e){return'no'}})()";
        let Some(v) = self.view() else { return };
        let me = self.clone();
        v.cdp("Runtime.evaluate", &json!({"expression": JS, "userGesture": true, "awaitPromise": true, "returnByValue": true}), move |r| {
            let why = match r.as_ref().and_then(|r| r["result"]["value"].as_str()) {
                Some("ok") => return,
                Some("none") => "No video to pop out was found on this page",
                _ => "This video cannot be popped out",
            };
            if let Some(w) = me.win.upgrade() {
                w.note(why);
            }
        });
    }

    /// Saves a picture of what is on screen, or of the whole page, with the downloads.
    pub fn screenshot(self: &Rc<Self>, whole: bool) {
        let Some(v) = self.view() else { return };
        let me = self.clone();
        let shoot = move |params: Value| {
            let Some(v) = me.view() else { return };
            let (hwnd, private) = me.win.upgrade().map(|w| (w.hwnd.0 as isize, w.private)).unwrap_or_default();
            v.cdp("Page.captureScreenshot", &params, move |r| {
                let data = r.and_then(|r| r["data"].as_str().map(str::to_string)).unwrap_or_default();
                let path = picture_name();
                std::thread::spawn(move || {
                    use base64::{Engine as _, engine::general_purpose::STANDARD};
                    let png = STANDARD.decode(data).ok().filter(|b| !b.is_empty());
                    let size = png.as_ref().map_or(0, Vec::len);
                    let ok = png.is_some_and(|b| std::fs::write(&path, b).is_ok());
                    post(move || {
                        let a = app();
                        if ok && !private {
                            a.store.add_finished(&path.to_string_lossy(), size as i64);
                            a.notify("downloads");
                        }
                        if let Some(w) = a.all_windows().into_iter().find(|w| w.hwnd.0 as isize == hwnd) {
                            w.note(if ok { "Screenshot saved with your downloads" } else { "The screenshot could not be saved" });
                            if ok {
                                w.flash_downloads();
                            }
                        }
                    });
                });
            });
        };
        if !whole {
            return shoot(json!({"format": "png"}));
        }
        v.cdp("Page.getLayoutMetrics", &json!({}), move |r| {
            let size = r.map(|r| r["cssContentSize"].clone()).unwrap_or_default();
            // Chromium cannot draw a picture taller than this.
            let (w, h) = (size["width"].as_f64().unwrap_or(0.0), size["height"].as_f64().unwrap_or(0.0).min(16_000.0));
            shoot(json!({"format": "png", "captureBeyondViewport": true, "clip": {"x": 0, "y": 0, "width": w, "height": h, "scale": 1}}));
        });
    }

    /// Pages before or after this one in the tab, nearest first.
    pub fn trail(&self, back: bool, done: impl FnOnce(Vec<Value>) + 'static) {
        let Some(v) = self.view() else { return };
        v.cdp("Page.getNavigationHistory", &json!({}), move |r| {
            let r = r.unwrap_or_default();
            let (now, all) = (r["currentIndex"].as_u64().unwrap_or(0) as usize, r["entries"].as_array().cloned().unwrap_or_default());
            let show = |e: &Value| {
                let url = e["url"].as_str().unwrap_or("");
                json!({"id": e["id"], "url": url, "title": e["title"], "host": host_of(url)})
            };
            let list: Vec<Value> = if back { all.iter().take(now).rev().take(12).map(show).collect() } else { all.iter().skip(now + 1).take(12).map(show).collect() };
            done(list);
        });
    }

    /// Cookies, storage and caches of the site in this tab.
    pub fn clear_site(self: &Rc<Self>) {
        let Some(v) = self.view() else { return };
        let me = self.clone();
        v.cdp("Storage.clearDataForOrigin", &json!({"origin": origin(&self.address()), "storageTypes": "all"}), move |r| {
            if let Some(w) = me.win.upgrade() {
                w.note(if r.is_some() { "Site data deleted" } else { "The site data could not be deleted" });
            }
            if let Some(v) = me.view() {
                let _ = unsafe { v.web.Reload() };
            }
        });
    }
}

/// The engine's own entries, so ours can use them. Entries of extensions are marked `extra`.
unsafe fn items(list: &ICoreWebView2ContextMenuItemCollection, inner: bool) -> Vec<Value> {
    unsafe {
        let mut out = vec![];
        let n: u32 = get(|p| list.Count(p));
        for i in 0..n {
            let Ok(x) = list.GetValueAtIndex(i) else { continue };
            let kind: COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND = get(|p| x.Kind(p));
            let name = get_str(|p| x.Name(p));
            let extra = inner || name == "extension";
            if kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU {
                if let (true, Ok(l)) = (extra, x.Children()) {
                    out.extend(items(&l, true));
                }
            } else if kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR {
                let label = get_str(|p| x.Label(p)).replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
                out.push(json!({"name": name, "id": get::<i32>(|p| x.CommandId(p)), "enabled": get_bool(|p| x.IsEnabled(p)), "label": label, "extra": extra}));
            }
        }
        out
    }
}

fn picture_name() -> PathBuf {
    let t = unsafe { GetLocalTime() };
    let base = format!("Screenshot {}-{:02}-{:02} at {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let dir = downloads::folder();
    (1..).map(|n| dir.join(if n == 1 { format!("{base}.png") } else { format!("{base} ({n}).png") })).find(|p| !p.exists()).unwrap_or_default()
}

impl Window {
    /// What the entries of the page's context menu do.
    pub fn page_do(self: &Rc<Self>, a: &Value) {
        let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
        let what = s("what");
        let Some(ctx) = self.context.borrow_mut().take() else { return self.hide_overlay() };
        let at = ctx.at;
        ctx.finish(if what == "engine" { a["id"].as_i64().map(|i| i as i32) } else { None });
        let Some(t) = self.active_tab() else { return };
        if what == "zap" {
            self.zap.set((at, 0));
            let me = self.clone();
            return t.outline(at, 0, true, move |r| me.turn_overlay("zap", zap_view(&r)));
        }
        self.hide_overlay();
        // A page picks these addresses, so only what a page could open itself may open.
        let url = Some(s("url")).filter(|u| is_web(u) || u.starts_with("file:") && t.url.borrow().starts_with("file:") || t.url.borrow().starts_with("oxide:") && u.starts_with("oxide:"));
        match (what.as_str(), url) {
            ("tab", Some(u)) => _ = self.new_tab(&u, Open::Back),
            ("beside", Some(u)) => self.open_beside(&u),
            ("window", Some(u)) => open_in_window(self, &u, self.private),
            ("private", Some(u)) => open_in_window(self, &u, true),
            ("copy", _) => write_clipboard(&s("text")),
            ("pip", _) => t.pop_out(),
            ("search", _) => {
                let u = omnibox::search_url(&app().settings.borrow().search_template(), s("text").trim());
                self.new_tab(&u, Open::Front);
            }
            ("cmd", _) => self.command(&s("name")),
            _ => {}
        }
    }

    pub fn zap_size(self: &Rc<Self>, by: i64) {
        let (at, up) = self.zap.get();
        let up = (up + by as i32).max(0);
        self.zap.set((at, up));
        if let Some(t) = self.active_tab() {
            let me = self.clone();
            t.outline(at, up, true, move |r| me.overlay.send(&json!({"type": "update", "kind": "zap", "data": zap_view(&r)})));
        }
    }

    pub fn zap_hide(self: &Rc<Self>) {
        let (at, up) = self.zap.get();
        let Some(t) = self.active_tab() else { return };
        let (me, tab) = (self.clone(), t.clone());
        t.outline(at, up, true, move |r| {
            tab.hide_for_good(r["sel"].as_str().unwrap_or(""));
            me.hide_overlay();
            me.note("Hidden. The shield menu brings it back.");
        });
    }
}

fn zap_view(r: &Value) -> Value {
    json!({"found": r["found"] == true, "more": r["more"] == true, "less": r["less"] == true})
}

pub fn open_in_window(from: &Window, url: &str, private: bool) {
    if let Ok(w) = from.open_beside_this(private, None) {
        w.new_tab(url, Open::Front);
    }
}

const TEXT: u32 = 13; // CF_UNICODETEXT

pub fn read_clipboard() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let mut out = String::new();
        if let Ok(d) = GetClipboardData(TEXT) {
            let g = windows::Win32::Foundation::HGLOBAL(d.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let all = std::slice::from_raw_parts(p, GlobalSize(g) / 2);
                out = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or(&[]));
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn write_clipboard(text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        if let (Ok(()), Ok(g)) = (EmptyClipboard(), GlobalAlloc(GMEM_MOVEABLE, text.len() * 2)) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                p.copy_from_nonoverlapping(text.as_ptr(), text.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(TEXT, Some(windows::Win32::Foundation::HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_selectors_reach_the_style_sheet() {
        assert_eq!(hide_css(&["#ad".into(), "a{} body".into(), "x;y".into()]), "#ad{display:none!important}\n");
        assert!(!plain_selector("a /* b") && !plain_selector("") && plain_selector("div.promo:nth-of-type(2) > img"));
    }

    #[test]
    fn only_youtube_gets_its_lighter_look() {
        assert!(["https://www.youtube.com/watch?v=a", "https://youtube.com/", "https://m.youtube.com/"].iter().all(|u| light_css(u).contains("#cinematics")));
        assert!(["https://notyoutube.com/", "https://youtube.com.evil.test/", "https://example.com/?u=youtube.com", "oxide://newtab/"].iter().all(|u| light_css(u).is_empty()));
    }

    #[test]
    fn origins_keep_their_port() {
        assert_eq!(origin("https://a.com:8443/x?y#z"), "https://a.com:8443");
    }
}
