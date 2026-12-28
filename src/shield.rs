//! The ad and tracker blocker: filter lists, the matching engine and element hiding.

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

pub struct List {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    bundled: &'static str,
}

pub const LISTS: &[List] = &[
    List {
        id: "easylist",
        name: "EasyList (ads)",
        url: "https://easylist.to/easylist/easylist.txt",
        bundled: include_str!("../filters/easylist.txt"),
    },
    List {
        id: "easyprivacy",
        name: "EasyPrivacy (trackers)",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        bundled: include_str!("../filters/easyprivacy.txt"),
    },
];

/// The lists ask to be refreshed every four days.
const MAX_AGE: Duration = Duration::from_secs(4 * 86_400);

/// The compiled rules, and the hosts EasyList blocks outright: a tab showing one of those is always an ad.
pub struct Rules {
    engine: Engine,
    ad_hosts: HashSet<String>,
}
impl Rules {
    fn serves_ads(&self, host: &str) -> bool {
        host.match_indices('.').map(|(i, _)| i + 1).chain([0]).any(|i| self.ad_hosts.contains(&host[i..]))
    }
}

enum State {
    Loading(JoinHandle<Rules>),
    Ready(Box<Rules>),
    Empty,
}

pub struct Shield {
    dir: PathBuf,
    state: RefCell<State>,
    /// Counts rebuilds. They run side by side and may finish in any order.
    newest: Cell<u64>,
}

impl Shield {
    /// Starts building on another thread so the window can open meanwhile.
    pub fn start(dir: PathBuf, custom: String) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let d = dir.clone();
        Shield { state: RefCell::new(State::Loading(std::thread::spawn(move || build(&d, &custom)))), newest: Cell::new(0), dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The first request waits for the engine, so nothing slips through during start-up.
    fn with<R>(&self, f: impl FnOnce(&Engine) -> R) -> R {
        self.rules(|r| f(&r.engine))
    }

    fn rules<R>(&self, f: impl FnOnce(&Rules) -> R) -> R {
        let mut st = self.state.borrow_mut();
        if let State::Loading(_) = &*st {
            if let State::Loading(h) = std::mem::replace(&mut *st, State::Empty) {
                *st = State::Ready(Box::new(h.join().unwrap_or_else(|_| Rules { engine: Engine::new_with_filter_set(FilterSet::new(false)), ad_hosts: HashSet::new() })));
            }
        }
        match &*st {
            State::Ready(e) => f(e),
            _ => unreachable!("engine was just loaded"),
        }
    }

    /// Numbers a rebuild before it starts, for `replace`.
    pub fn begin(&self) -> u64 {
        self.newest.set(self.newest.get() + 1);
        self.newest.get()
    }
    /// Takes over what a rebuild made, unless a later one has begun: that one knows newer lists and rules.
    pub fn replace(&self, turn: u64, rules: Rules) -> bool {
        let last = turn == self.newest.get();
        if last {
            *self.state.borrow_mut() = State::Ready(Box::new(rules));
        }
        last
    }

    /// Whether a tab that `page` opened with this address is an ad.
    pub fn blocks_tab(&self, url: &str, page: &str) -> bool {
        let host = crate::util::host_of(url);
        if crate::util::same_site(url, page) {
            return false;
        }
        self.rules(|r| {
            // Exceptions count even without a rule for tabs, because the hosts below come from other rules.
            let found = Request::new(url, page, "popup", "GET").map(|q| r.engine.check_network_request_subset(&q, false, true));
            match found {
                Ok(f) if f.should_block() => true,
                Ok(f) if f.exception.is_some() => false,
                _ => r.serves_ads(&host),
            }
        })
    }
    /// Whether all of this host is there to serve ads.
    pub fn ad_host(&self, host: &str) -> bool {
        self.rules(|r| r.serves_ads(host))
    }

    pub fn blocks(&self, url: &str, page: &str, kind: &str, method: &str) -> bool {
        match Request::new(url, page, kind, method) {
            Ok(r) => self.with(|e| e.check_network_request(&r).should_block()),
            Err(_) => false,
        }
    }

    /// CSS that applies to this page as a whole.
    pub fn page_css(&self, url: &str) -> PageCss {
        self.with(|e| {
            let r = e.url_cosmetic_resources(url);
            PageCss { css: to_css(r.hide_selectors.iter().map(String::as_str)), exceptions: r.exceptions, generic: !r.generichide }
        })
    }

    /// CSS for generic rules, limited to the class names and ids the page actually uses.
    pub fn generic_css(&self, classes: &[String], ids: &[String], exceptions: &HashSet<String>) -> String {
        let sel = self.with(|e| e.hidden_class_id_selectors(classes, ids, exceptions));
        to_css(sel.iter().map(String::as_str))
    }

    pub fn lists_json(&self) -> Vec<Value> {
        LISTS
            .iter()
            .map(|l| {
                let text = list_text(&self.dir, l);
                let updated = std::fs::metadata(self.dir.join(format!("{}.txt", l.id)))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64);
                serde_json::json!({"name": l.name, "url": l.url, "updated": updated,
                    "rules": text.lines().filter(|s| !s.is_empty() && !s.starts_with('!') && !s.starts_with('[')).count()})
            })
            .collect()
    }
}

pub struct PageCss {
    pub css: String,
    pub exceptions: HashSet<String>,
    pub generic: bool,
}

/// One rule per selector: a single invalid selector would otherwise discard the whole block.
fn to_css<'a>(sel: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for s in sel {
        // Filter text comes from the network, so it must not be able to close the rule.
        if !s.contains(['{', '}']) {
            out.push_str(s);
            out.push_str("{display:none!important}\n");
        }
    }
    out
}

fn list_text(dir: &Path, l: &List) -> String {
    std::fs::read_to_string(dir.join(format!("{}.txt", l.id))).ok().filter(|t| is_list(t)).unwrap_or_else(|| l.bundled.to_string())
}

/// Guards against saving a captive portal page or a truncated body as a list.
fn is_list(t: &str) -> bool {
    t.starts_with("[Adblock") && t.len() > 100_000
}

/// Hosts from rules like `||ads.example^` that apply to everything there.
fn ad_hosts(list: &str) -> impl Iterator<Item = String> {
    list.lines().filter_map(|l| {
        let (host, rest) = l.strip_prefix("||")?.split_once('^')?;
        let all = matches!(rest, "" | "$third-party" | "$3p" | "$popup" | "$third-party,popup" | "$popup,third-party" | "$all");
        (all && host.contains('.') && !host.contains(['/', '*', ':'])).then(|| host.to_string())
    })
}

/// Builds the engine, reusing the compiled copy on disk when its inputs have not changed.
pub fn build(dir: &Path, custom: &str) -> Rules {
    let easylist = list_text(dir, &LISTS[0]);
    let ad_hosts = ad_hosts(&easylist).chain(ad_hosts(custom)).collect();
    Rules { engine: engine(dir, custom), ad_hosts }
}

fn engine(dir: &Path, custom: &str) -> Engine {
    let texts: Vec<String> = LISTS.iter().map(|l| list_text(dir, l)).collect();
    const FIXES: &str = include_str!("../filters/oxide.txt");
    let mut h = DefaultHasher::new();
    (env!("CARGO_PKG_VERSION"), &texts, FIXES, custom).hash(&mut h);
    let cache = dir.join(format!("engine-{:016x}.dat", h.finish()));
    if let Ok(bytes) = std::fs::read(&cache) {
        let mut e = Engine::new_with_filter_set(FilterSet::new(false));
        if e.deserialize(&bytes).is_ok() {
            return e;
        }
    }
    let mut set = FilterSet::new(false);
    for t in texts {
        set.add_filter_list(t, ParseOptions::default());
    }
    set.add_filter_list(FIXES.to_string(), ParseOptions::default());
    set.add_filter_list(custom.to_string(), ParseOptions::default());
    let e = Engine::new_with_filter_set(set);
    // Only our own engine-*.dat files are removed here.
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        if n.starts_with("engine-") && n.ends_with(".dat") {
            let _ = std::fs::remove_file(f.path());
        }
    }
    let _ = std::fs::write(&cache, e.serialize());
    e
}

pub fn lists_are_stale(dir: &Path) -> bool {
    LISTS.iter().any(|l| is_stale(dir, l.id))
}
fn is_stale(dir: &Path, id: &str) -> bool {
    std::fs::metadata(dir.join(format!("{id}.txt"))).and_then(|m| m.modified()).map_or(true, |t| t.elapsed().unwrap_or_default() > MAX_AGE)
}

/// Downloads the lists that are old, or all of them. Runs on a worker thread; returns how many are fresh now.
pub fn update_lists(dir: &Path, all: bool) -> Result<usize, String> {
    let mut n = 0;
    let mut last = None;
    for l in LISTS {
        if !all && !is_stale(dir, l.id) {
            n += 1;
            continue;
        }
        match crate::util::fetch(l.url, 20 << 20).and_then(|b| String::from_utf8(b).map_err(|e| e.to_string())) {
            Ok(t) if is_list(&t) => {
                let p = dir.join(format!("{}.txt", l.id));
                let tmp = p.with_extension("tmp");
                std::fs::write(&tmp, t).and_then(|_| std::fs::rename(&tmp, &p)).map_err(|e| e.to_string())?;
                n += 1;
            }
            Ok(_) => last = Some(format!("{} returned something that is not a filter list", l.url)),
            Err(e) => last = Some(e),
        }
    }
    match (n, last) {
        (0, Some(e)) => Err(e),
        _ => Ok(n),
    }
}

/// Injects CSS. Constructed style sheets are used because a page's CSP cannot block them.
pub fn inject_css_js(css: &str) -> String {
    format!(
        "(()=>{{try{{const s=new CSSStyleSheet();s.replaceSync({});document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}}catch(e){{}}}})()",
        Value::String(css.into())
    )
}

/// Collects class names and ids not seen before on this page, and hides frames and images
/// whose request was blocked so they leave no empty box.
pub fn scan_js(blocked: &[String]) -> String {
    format!(
        r#"(()=>{{const k=Symbol.for('oxide.seen');const w=window;
const seen=w[k]||(Object.defineProperty(w,k,{{value:{{c:new Set,i:new Set}}}}),w[k]);
const c=[],i=[];for(const e of document.querySelectorAll('[class],[id]')){{
if(e.id&&!seen.i.has(e.id)){{seen.i.add(e.id);i.push(e.id)}}
for(const n of e.classList)if(!seen.c.has(n)){{seen.c.add(n);c.push(n)}}}}
const b=new Set({});if(b.size)for(const e of document.querySelectorAll('iframe[src],img[src]'))if(b.has(e.src))e.style.setProperty('display','none','important');
return{{c,i}}}})()"#,
        serde_json::to_string(blocked).unwrap_or_else(|_| "[]".into())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oxide-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_slow_rebuild_never_replaces_a_newer_one() {
        let d = temp("order");
        let s = Shield::start(d.clone(), String::new());
        let blocked = |s: &Shield| s.blocks("https://mine.test/x.png", "https://news.example/", "image", "GET");
        let (old, new) = (s.begin(), s.begin());
        assert!(s.replace(new, build(&d, "||mine.test^")));
        assert!(!s.replace(old, build(&d, "")));
        assert!(blocked(&s));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn bundled_lists_block_ads_and_trackers_but_not_pages() {
        let d = temp("bundled");
        let s = Shield::start(d.clone(), "||custom-ads.test^".into());
        let page = "https://news.example/";
        assert!(s.blocks("https://securepubads.g.doubleclick.net/tag/js/gpt.js", page, "script", "GET"));
        assert!(s.blocks("https://www.google-analytics.com/analytics.js", page, "script", "GET"));
        assert!(s.blocks("https://custom-ads.test/x.png", page, "image", "GET"));
        assert!(!s.blocks("https://news.example/app.js", page, "script", "GET"));
        assert!(!s.blocks("https://cdn.jsdelivr.net/npm/vue", page, "script", "GET"));
        assert!(!s.generic_css(&["ad_banner".into(), "MarketGid_container".into()], &[], &HashSet::new()).is_empty());

        // The second start reads the compiled copy and must decide the same way.
        let again = Shield::start(d.clone(), "||custom-ads.test^".into());
        assert!(again.blocks("https://custom-ads.test/x.png", page, "image", "GET"));
        assert!(!again.blocks("https://news.example/app.js", page, "script", "GET"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn ad_tabs_are_told_from_links() {
        let d = temp("tabs");
        let s = Shield::start(d.clone(), "||custom-ads.test^\n||only-popups.test^$popup\n||some-images.test^$image\n||my-shop.test^\n@@||my-shop.test^$popup".into());
        let page = "https://films.example/watch/1";
        assert!(s.blocks_tab("https://www.custom-ads.test/landing?x=1", page));
        assert!(s.blocks_tab("https://only-popups.test/", page));
        assert!(s.blocks_tab("https://ad.doubleclick.net/click", page));
        assert!(!s.blocks_tab("https://some-images.test/", page));
        assert!(!s.blocks_tab("https://prf.hn/click/camref:1", page), "a shop link that pays the site it is on");
        assert!(!s.blocks_tab("https://www.ojrq.net/p/?return=https%3A%2F%2Fshop.example%2F", page), "a stop on the way to such a shop");
        assert!(!s.blocks_tab("https://my-shop.test/", page), "the user's own exception");
        assert!(!s.blocks_tab("https://en.wikipedia.org/wiki/Advertising", page));
        assert!(!s.blocks_tab("https://www.google-analytics.com/", page), "a tracker's own site is not an ad");
        assert!(!s.blocks_tab("https://shop.custom-ads.test/", "https://custom-ads.test/"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn css_cannot_be_broken_out_of() {
        assert_eq!(to_css([".a", ".b{}body"].into_iter()), ".a{display:none!important}\n");
    }

    #[test]
    fn only_real_lists_are_accepted() {
        assert!(!is_list("<html>Sign in to Wi-Fi</html>"));
        assert!(LISTS.iter().all(|l| is_list(l.bundled)));
    }
}
