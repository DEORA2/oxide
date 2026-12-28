//! Settings (JSON file) plus history, bookmarks, icons and downloads (SQLite).

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::deck;
use crate::look::{self, StoreTheme};
use crate::omnibox::{self, Target};
use crate::util::{host_of, is_web, now_ms};

/// A shortcut the user put on the new tab page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pin {
    pub title: String,
    pub url: String,
}

/// A word that searches one site: `@w rust` looks up "rust" on Wikipedia.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Word {
    pub word: String,
    pub name: String,
    pub url: String,
}

pub struct Mark {
    pub title: String,
    pub url: String,
    pub folder: String,
}
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visits: i64,
    pub last: i64,
}

/// Adding a field needs only a default. Never change the type of an existing one: files already saved would lose it.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// auto, light or dark
    pub theme: String,
    /// An id from `look`, "store", or a tint as #rrggbb
    pub palette: String,
    /// #rrggbb, or empty for the palette's own
    pub accent: String,
    pub store_theme: Option<StoreTheme>,
    /// joined, pill or square
    pub tab_shape: String,
    pub tab_width: u32,
    /// Where the tabs are: top or side
    pub tabs_place: String,
    /// Width of the strip at the side in CSS pixels, and whether only icons show in it
    pub side_width: u32,
    pub side_small: bool,
    /// compact, normal or roomy
    pub density: String,
    /// Size of the toolbar and menus in percent
    pub ui_size: u32,
    /// auto, off, quick, normal or relaxed
    pub motion: String,
    pub ui_css: String,
    /// Toolbar items from left to right
    pub toolbar: Vec<String>,
    /// always, newtab or never
    pub bookmarks_show: String,
    /// theme, color, gradient or picture
    pub ntp_bg: String,
    pub ntp_color: String,
    pub ntp_color2: String,
    /// When the picture was chosen; 0 if there is none
    pub ntp_picture: i64,
    /// How much the picture is darkened, in percent
    pub ntp_dim: u32,
    /// name, clock, greeting, both or none
    pub ntp_head: String,
    pub ntp_name: String,
    pub ntp_blocked: bool,
    /// mixed, pinned or none
    pub ntp_sites: String,
    pub ntp_rows: u32,
    pub pins: Vec<Pin>,
    pub ntp_hidden: Vec<String>,
    pub search_words: Vec<Word>,
    /// Finish addresses while typing
    pub complete: bool,
    /// Ask the search engine for ideas while typing
    pub suggest_live: bool,
    pub search_suggest: String,
    /// Zoom of pages without a zoom of their own, in percent
    pub zoom: u32,
    /// Let sites ask to send notifications
    pub ask_notify: bool,
    /// Darken websites that have no dark look, except on these
    pub dark_pages: bool,
    pub dark_off: Vec<String>,
    /// What the user hid on pages, by site
    pub hidden: BTreeMap<String, Vec<String>>,
    /// An id from `omnibox::ENGINES`, or "custom"
    pub search: String,
    pub search_custom: String,
    pub home: String,
    /// restore or newtab
    pub startup: String,
    /// Only read, from before `bookmarks_show` existed
    pub bookmarks_bar: bool,
    pub shield: bool,
    pub shield_allow: Vec<String>,
    pub shield_custom: String,
    pub cosmetic: bool,
    pub strip_params: bool,
    pub block_popups: bool,
    /// Tabs that ads open when a page is clicked: off, standard or strict
    pub click_ads: String,
    /// Sites that may open whatever tabs they like
    pub popup_allow: Vec<String>,
    pub update_lists: bool,
    pub gpc: bool,
    pub ask_download: bool,
    /// Empty means the Windows Downloads folder
    pub download_dir: String,
    /// 0 never puts background tabs to sleep
    pub sleep_minutes: u32,
    pub passwords: bool,
    /// Keep store extensions up to date
    pub ext_updates: bool,
    /// Fetch new versions of Oxide, and use them at the next start
    pub updates: bool,
    /// Shortcuts the user changed, by command. An empty list takes a command's keys away.
    pub keys: BTreeMap<String, Vec<String>>,
    /// Decline and hide cookie notices, except on these sites
    pub cookie_notices: bool,
    pub cookie_off: Vec<String>,
    /// Leave out what makes YouTube's videos heavy for the graphics card
    pub light_video: bool,
    /// The reading view: size of the text in pixels, width of the column in letters, serif or sans, and page, light, sepia or dark
    pub read_size: u32,
    pub read_width: u32,
    pub read_font: String,
    pub read_paper: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "auto".into(),
            palette: "iron".into(),
            accent: String::new(),
            store_theme: None,
            tab_shape: "joined".into(),
            tab_width: 220,
            tabs_place: "top".into(),
            side_width: 230,
            side_small: false,
            density: "normal".into(),
            ui_size: 100,
            motion: "auto".into(),
            ui_css: String::new(),
            toolbar: ["back", "forward", "reload", "address", "shield", "extensions", "downloads"].map(String::from).to_vec(),
            bookmarks_show: "always".into(),
            ntp_bg: "theme".into(),
            ntp_color: "#0b3a53".into(),
            ntp_color2: "#0f766e".into(),
            ntp_picture: 0,
            ntp_dim: 30,
            ntp_head: "name".into(),
            ntp_name: String::new(),
            ntp_blocked: true,
            ntp_sites: "mixed".into(),
            ntp_rows: 2,
            pins: vec![],
            ntp_hidden: vec![],
            search_words: [("@w", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=%s"), ("@yt", "YouTube", "https://www.youtube.com/results?search_query=%s"),
                ("@gh", "GitHub", "https://github.com/search?q=%s"), ("@r", "Reddit", "https://www.reddit.com/search/?q=%s")]
                .map(|(w, n, u)| Word { word: w.into(), name: n.into(), url: u.into() }).to_vec(),
            complete: true,
            suggest_live: false,
            search_suggest: String::new(),
            zoom: 100,
            ask_notify: true,
            dark_pages: false,
            dark_off: vec![],
            hidden: BTreeMap::new(),
            search: "duckduckgo".into(),
            search_custom: String::new(),
            home: "oxide://newtab/".into(),
            startup: "restore".into(),
            bookmarks_bar: true,
            shield: true,
            shield_allow: vec![],
            shield_custom: String::new(),
            cosmetic: true,
            strip_params: true,
            block_popups: true,
            click_ads: "standard".into(),
            popup_allow: vec![],
            update_lists: true,
            gpc: false,
            ask_download: false,
            download_dir: String::new(),
            sleep_minutes: 20,
            passwords: true,
            ext_updates: true,
            updates: true,
            keys: BTreeMap::new(),
            cookie_notices: true,
            cookie_off: vec![],
            light_video: true,
            read_size: 19,
            read_width: 68,
            read_font: "serif".into(),
            read_paper: "page".into(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let saved: Value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut s = Settings::default();
        s.apply(&saved);
        if saved["bookmarks_show"].is_null() && !s.bookmarks_bar {
            s.bookmarks_show = "never".into();
            s.bookmarks_bar = true;
        }
        s
    }

    /// Takes over every key that fits and returns the ones that did not, so one bad value costs only itself.
    pub fn apply(&mut self, change: &Value) -> Vec<String> {
        let mut bad = vec![];
        let mut v = serde_json::to_value(&*self).unwrap_or_default();
        for (k, x) in change.as_object().into_iter().flatten() {
            if v.get(k).is_none() {
                bad.push(k.clone());
                continue;
            }
            let was = std::mem::replace(&mut v[k], x.clone());
            if serde_json::from_value::<Settings>(v.clone()).is_err() {
                v[k] = was;
                bad.push(k.clone());
            }
        }
        if let Ok(s) = serde_json::from_value(v) {
            *self = s;
        }
        self.fix();
        bad
    }

    /// Brings values from a file or a page back into range.
    pub fn fix(&mut self) {
        fn one_of(v: &mut String, all: &[&str]) {
            if !all.contains(&v.as_str()) {
                *v = all[0].into();
            }
        }
        fn color(v: &mut String, or: &str) {
            if look::parse(v).is_none() {
                *v = or.into();
            }
        }
        one_of(&mut self.theme, &["auto", "light", "dark"]);
        one_of(&mut self.tab_shape, &["joined", "pill", "square"]);
        one_of(&mut self.tabs_place, &["top", "side"]);
        self.side_width = self.side_width.clamp(*deck::SIDE.start() as u32, *deck::SIDE.end() as u32);
        one_of(&mut self.density, &["normal", "compact", "roomy"]);
        one_of(&mut self.motion, &["auto", "off", "quick", "normal", "relaxed"]);
        one_of(&mut self.bookmarks_show, &["always", "newtab", "never"]);
        one_of(&mut self.ntp_bg, &["theme", "color", "gradient", "picture"]);
        one_of(&mut self.ntp_head, &["name", "clock", "greeting", "both", "none"]);
        one_of(&mut self.ntp_sites, &["mixed", "pinned", "none"]);
        one_of(&mut self.read_font, &["serif", "sans"]);
        one_of(&mut self.read_paper, &["page", "light", "sepia", "dark"]);
        self.read_size = self.read_size.clamp(14, 32);
        self.read_width = self.read_width.clamp(45, 100);
        crate::keys::fix(&mut self.keys);
        one_of(&mut self.click_ads, &["standard", "off", "strict"]);
        if !look::has_palette(&self.palette) || (self.palette == "store" && self.store_theme.is_none()) {
            self.palette = "iron".into();
        }
        color(&mut self.accent, "");
        color(&mut self.ntp_color, "#0b3a53");
        color(&mut self.ntp_color2, "#0f766e");
        self.tab_width = self.tab_width.clamp(120, 320);
        self.ui_size = [90, 100, 110, 125, 150].into_iter().min_by_key(|n| self.ui_size.abs_diff(*n)).unwrap_or(100);
        self.zoom = self.zoom.clamp(50, 300);
        self.ntp_dim = self.ntp_dim.min(80);
        self.ntp_rows = self.ntp_rows.clamp(1, 3);
        self.ntp_name = self.ntp_name.chars().take(40).collect();
        if self.ui_css.len() > 65_536 {
            self.ui_css.clear();
        }
        self.pins.retain(|p| is_web(&p.url));
        self.pins.truncate(24);
        for p in &mut self.pins {
            p.title = p.title.chars().take(60).collect();
        }
        let mut seen: Vec<String> = vec![];
        self.toolbar.retain(|b| TOOLBAR.contains(&b.as_str()) && !seen.contains(b) && { seen.push(b.clone()); true });
        if !self.toolbar.iter().any(|b| b == "address") {
            self.toolbar.push("address".into());
        }
        let mut words: Vec<String> = vec![];
        self.search_words.retain_mut(|w| {
            w.word = w.word.trim().to_lowercase();
            let ok = !w.word.is_empty() && w.word.chars().count() <= 20 && !w.word.contains(char::is_whitespace) && is_web(&w.url) && w.url.contains("%s") && !words.contains(&w.word);
            words.push(w.word.clone());
            ok
        });
        self.search_words.truncate(50);
        for u in [&mut self.search_custom, &mut self.search_suggest] {
            if !(is_web(u) && u.contains("%s")) {
                u.clear();
            }
        }
        // An imported file must not be able to make Home run something.
        if !(is_web(&self.home) || self.home.starts_with("file:") || self.home == "oxide://newtab/") {
            self.home = "oxide://newtab/".into();
        }
    }

    /// Whether the bookmarks bar shows above a page.
    pub fn marks_on(&self, url: &str) -> bool {
        self.bookmarks_show == "always" || (self.bookmarks_show == "newtab" && url.starts_with("oxide://newtab"))
    }

    /// Where typed text leads, with the user's search words taken into account.
    pub fn resolve(&self, text: &str) -> Option<Target> {
        if let Some((w, rest)) = self.word(text) {
            return Some(Target::Search(omnibox::search_url(&w.url, rest)));
        }
        omnibox::resolve(text, &self.search_template())
    }

    /// The search word a text starts with, and what follows it.
    pub fn word<'a>(&self, text: &'a str) -> Option<(&Word, &'a str)> {
        let (first, rest) = text.trim().split_once(char::is_whitespace)?;
        let first = first.to_lowercase();
        self.search_words.iter().find(|w| w.word == first).map(|w| (w, rest.trim()))
    }

    /// Where to ask for search ideas, if that is wanted and possible.
    pub fn suggest_template(&self) -> Option<String> {
        if !self.suggest_live {
            return None;
        }
        if self.search == "custom" {
            return Some(self.search_suggest.clone()).filter(|s| is_web(s) && s.contains("%s"));
        }
        omnibox::ENGINES.iter().find(|e| e.0 == self.search).map(|e| e.3.to_string())
    }

    pub fn save(&self, path: &Path) {
        // Write beside the file and rename, so a crash cannot leave half a settings file.
        let tmp = path.with_extension("json.tmp");
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    pub fn search_template(&self) -> String {
        if self.search == "custom" && self.search_custom.contains("%s") {
            return self.search_custom.clone();
        }
        let e = omnibox::ENGINES;
        e.iter().find(|e| e.0 == self.search).unwrap_or(&e[0]).2.to_string()
    }

    pub fn search_name(&self) -> &str {
        if self.search == "custom" && self.search_custom.contains("%s") {
            return "Custom";
        }
        let e = omnibox::ENGINES;
        e.iter().find(|e| e.0 == self.search).unwrap_or(&e[0]).1
    }

    /// The list of sites behind a switch, and its name in the settings.
    /// The entries of someone's settings that would leave the user with less protection than now.
    pub fn lowered_by(&self, new: &serde_json::Map<String, Value>) -> Vec<&'static str> {
        let now = serde_json::to_value(self).unwrap_or_default();
        let list = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(Into::into)).collect() };
        let mut out = vec![];
        for k in ["shield", "cosmetic", "block_popups", "ext_updates", "updates", "update_lists", "ask_download", "strip_params", "gpc", "cookie_notices"] {
            if now[k] == true && new.get(k).is_some_and(|v| *v == false) {
                out.push(k);
            }
        }
        let rank = |v: &Value| ["off", "standard", "strict"].iter().position(|n| v == n);
        if new.get("click_ads").is_some_and(|v| rank(v) < rank(&now["click_ads"])) {
            out.push("click_ads");
        }
        for k in ["shield_allow", "popup_allow", "cookie_off"] {
            let had = list(&now[k]);
            if new.get(k).is_some_and(|v| list(v).iter().any(|s| !had.contains(s))) {
                out.push(k);
            }
        }
        // A start page may be a file, and that file may be on someone else's computer.
        if new.get("home").and_then(|h| h.as_str()).is_some_and(|h| !h.is_empty() && *h != *self.home && !is_web(h) && h != "oxide://newtab/") {
            out.push("home");
        }
        out
    }

    pub fn site_list(&mut self, what: &str) -> Option<(&'static str, &mut Vec<String>)> {
        match what {
            "shield" => Some(("shield_allow", &mut self.shield_allow)),
            "popup" => Some(("popup_allow", &mut self.popup_allow)),
            "dark" => Some(("dark_off", &mut self.dark_off)),
            "cookies" => Some(("cookie_off", &mut self.cookie_off)),
            _ => None,
        }
    }

    /// Whether blocking is on for a page on this host. Allowing `a.com` also allows `www.a.com`.
    pub fn shield_on_for(&self, host: &str) -> bool {
        self.shield && !listed(&self.shield_allow, host)
    }

    pub fn dark_off_for(&self, host: &str) -> bool {
        listed(&self.dark_off, host)
    }

    /// Whether cookie notices are dealt with on this host.
    pub fn cookies_on_for(&self, host: &str) -> bool {
        self.cookie_notices && !listed(&self.cookie_off, host)
    }

    pub fn may_open_tabs(&self, host: &str) -> bool {
        listed(&self.popup_allow, host)
    }

    /// Whether tabs that pages open are judged on this host.
    pub fn click_ads_on_for(&self, host: &str) -> bool {
        self.click_ads != "off" && self.shield_on_for(host) && !self.may_open_tabs(host)
    }
}

/// Everything the toolbar can hold. The main menu is always last and not listed.
const TOOLBAR: &[&str] = &["back", "forward", "reload", "home", "address", "shield", "extensions", "downloads", "bookmarks", "history", "split", "read"];

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: PathBuf) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        Self::init(db)
    }

    /// Oxide ends. Puts everything into the one file, so that what was deleted does not stay in the log beside it.
    pub fn finish(&self) {
        if let Err(e) = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
            eprintln!("browser.db: {e}");
        }
    }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS history(url TEXT PRIMARY KEY, title TEXT NOT NULL DEFAULT '',
                 visits INTEGER NOT NULL DEFAULT 0, last INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS history_last ON history(last);
             CREATE TABLE IF NOT EXISTS bookmarks(id INTEGER PRIMARY KEY, title TEXT NOT NULL, url TEXT NOT NULL UNIQUE,
                 folder TEXT NOT NULL DEFAULT '', pos INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS icons(host TEXT PRIMARY KEY, png BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS downloads(id INTEGER PRIMARY KEY, url TEXT NOT NULL, path TEXT NOT NULL,
                 size INTEGER NOT NULL, state TEXT NOT NULL, at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS zoom(host TEXT PRIMARY KEY, factor REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);",
        )?;
        // Since 0.3. Fails where the column is there already.
        let _ = db.execute("ALTER TABLE downloads ADD COLUMN scan TEXT NOT NULL DEFAULT ''", []);
        let _ = db.execute("ALTER TABLE downloads ADD COLUMN seal TEXT NOT NULL DEFAULT ''", []);
        Ok(Store { db })
    }

    // Losing one history row must never take the browser down, so writes only log.
    fn run(&self, sql: &str, p: impl rusqlite::Params) -> usize {
        self.db.execute(sql, p).unwrap_or_else(|e| {
            eprintln!("store: {e}");
            0
        })
    }

    fn rows(&self, sql: &str, p: impl rusqlite::Params, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<Value>) -> Vec<Value> {
        let go = || -> rusqlite::Result<Vec<Value>> {
            let mut st = self.db.prepare_cached(sql)?;
            st.query_map(p, |r| f(r))?.collect()
        };
        go().unwrap_or_else(|e| {
            eprintln!("store: {e}");
            vec![]
        })
    }

    pub fn get(&self, k: &str) -> Option<String> {
        self.db.query_row("SELECT v FROM kv WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn set(&self, k: &str, v: &str) {
        self.run("INSERT INTO kv VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=?2", [k, v]);
    }
    pub fn unset(&self, k: &str) {
        self.run("DELETE FROM kv WHERE k=?1", [k]);
    }

    pub fn zooms(&self) -> Vec<(String, f64)> {
        let v = self.rows("SELECT host,factor FROM zoom", [], |r| Ok(json!([r.get::<_, String>(0)?, r.get::<_, f64>(1)?])));
        v.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()
    }
    /// `None` forgets the site's own zoom.
    pub fn set_zoom(&self, host: &str, factor: Option<f64>) {
        match factor {
            Some(f) => self.run("INSERT INTO zoom VALUES(?1,?2) ON CONFLICT(host) DO UPDATE SET factor=?2", params![host, f]),
            None => self.run("DELETE FROM zoom WHERE host=?1", [host]),
        };
    }

    // ---- history

    pub fn visit(&self, url: &str, title: &str) {
        self.run(
            "INSERT INTO history(url,title,visits,last) VALUES(?1,?2,1,?3)
             ON CONFLICT(url) DO UPDATE SET visits=visits+1, last=?3, title=CASE WHEN ?2='' THEN title ELSE ?2 END",
            params![url, title, now_ms()],
        );
    }
    /// Adds what another browser remembers. Where both know a page, the later visit and the larger count win.
    pub fn import_visits(&self, list: &[Visit]) {
        self.together(|| {
            for v in list {
                self.run(
                    "INSERT INTO history(url,title,visits,last) VALUES(?1,?2,MAX(?3,1),?4)
                     ON CONFLICT(url) DO UPDATE SET visits=MAX(visits,?3), last=MAX(last,?4), title=CASE WHEN title='' THEN ?2 ELSE title END",
                    params![v.url, v.title, v.visits, v.last],
                );
            }
        });
    }
    /// One transaction, so that thousands of rows take a moment instead of minutes.
    fn together(&self, f: impl FnOnce()) {
        let _ = self.db.execute_batch("BEGIN");
        f();
        let _ = self.db.execute_batch("COMMIT");
    }
    pub fn retitle(&self, url: &str, title: &str) {
        self.run("UPDATE history SET title=?2 WHERE url=?1", [url, title]);
    }
    pub fn history(&self, query: &str, before: i64, limit: i64) -> Vec<Value> {
        self.rows(
            "SELECT url,title,visits,last FROM history WHERE last<?1 AND (url LIKE ?2 ESCAPE '\\' OR title LIKE ?2 ESCAPE '\\')
             ORDER BY last DESC LIMIT ?3",
            params![before, like(query), limit],
            |r| {
                let url: String = r.get(0)?;
                Ok(json!({"host": host_of(&url), "url": url, "title": r.get::<_, String>(1)?, "visits": r.get::<_, i64>(2)?, "last": r.get::<_, i64>(3)?}))
            },
        )
    }
    pub fn forget(&self, url: &str) {
        self.run("DELETE FROM history WHERE url=?1", [url]);
    }
    pub fn clear_history(&self, since: i64) {
        self.run("DELETE FROM history WHERE last>=?1", [since]);
        // Icons reveal visited sites too; keep only those that history and bookmarks still need.
        let host = |v: &Value| host_of(v.as_str().unwrap_or(""));
        let keep: HashSet<String> = self.rows("SELECT url FROM history UNION SELECT url FROM bookmarks", [], |r| Ok(Value::String(r.get(0)?))).iter().map(host).collect();
        let hosts = self.rows("SELECT host FROM icons", [], |r| Ok(Value::String(r.get(0)?)));
        for h in hosts.iter().filter_map(Value::as_str).filter(|h| !keep.contains(*h)) {
            self.run("DELETE FROM icons WHERE host=?1", [h]);
        }
    }
    pub fn clear_zooms(&self) {
        self.run("DELETE FROM zoom", []);
    }
    pub fn top_sites(&self, limit: i64) -> Vec<Value> {
        self.rows("SELECT url,title FROM history ORDER BY visits DESC, last DESC LIMIT 200", [], |r| {
            let url: String = r.get(0)?;
            Ok(json!({"host": host_of(&url), "url": url, "title": r.get::<_, String>(1)?}))
        })
        .into_iter()
        .fold(vec![], |mut out: Vec<Value>, v| {
            if (out.len() as i64) < limit && !out.iter().any(|o| o["host"] == v["host"]) {
                out.push(v);
            }
            out
        })
    }

    /// Bookmarks first, then history, best match first.
    pub fn suggest(&self, text: &str, limit: i64) -> Vec<Value> {
        let t = text.trim().to_lowercase();
        if t.is_empty() {
            return vec![];
        }
        self.rows(
            "SELECT url, title, MAX(bm), MAX(score) s FROM (
                SELECT url, title, 1 bm, 50 score FROM bookmarks WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\'
                UNION ALL
                SELECT url, title, 0, MIN(visits,40) + CASE WHEN last>?2 THEN 10 ELSE 0 END
                  + CASE WHEN url LIKE 'http%://' || ?3 ESCAPE '\\' OR url LIKE 'http%://www.' || ?3 ESCAPE '\\' THEN 100 ELSE 0 END
                FROM history WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\')
             GROUP BY url ORDER BY s DESC, LENGTH(url) LIMIT ?4",
            params![like(&t), now_ms() - 7 * 86_400_000, like(&t).trim_start_matches('%'), limit],
            |r| {
                let url: String = r.get(0)?;
                let kind = if r.get::<_, i64>(2)? == 1 { "bookmark" } else { "history" };
                Ok(json!({"kind": kind, "host": host_of(&url), "url": url, "title": r.get::<_, String>(1)?}))
            },
        )
    }

    /// The address most likely meant by the start of one: `(what to write, address, title)`.
    /// Sites come first; a page of a site only once a slash has been typed.
    pub fn complete(&self, text: &str) -> Option<(String, String, String)> {
        let t = text.to_lowercase();
        if t.is_empty() || t.contains(char::is_whitespace) || t.contains("://") || t.starts_with(['/', '@', ':', '?', '#']) {
            return None;
        }
        let start = like(&t).trim_start_matches('%').to_string();
        let rows = self.rows(
            "SELECT url, title, SUM(n) FROM (SELECT url,title,visits n,last FROM history UNION ALL SELECT url,title,5,created FROM bookmarks)
             WHERE url LIKE 'http%://' || ?1 ESCAPE '\\' OR url LIKE 'http%://www.' || ?1 ESCAPE '\\' GROUP BY url ORDER BY SUM(n) DESC, MAX(last) DESC LIMIT 500",
            [start],
            |r| Ok(json!([r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?])),
        );
        let bare = |u: &str| {
            let u = u.split_once("://").map_or(u, |x| x.1);
            if t.starts_with("www.") { u.to_string() } else { u.strip_prefix("www.").unwrap_or(u).to_string() }
        };
        let page = t.contains('/');
        let mut best: Vec<(String, String, String, i64)> = vec![];
        for r in &rows {
            let (url, title, n) = (r[0].as_str()?, r[1].as_str()?, r[2].as_i64()?);
            let (to, name) = if page {
                (url.to_string(), title.to_string())
            } else {
                let u = url::Url::parse(url).ok()?;
                let home = format!("{}/", &u[..url::Position::BeforePath]);
                (home.clone(), if home == url { title.to_string() } else { String::new() })
            };
            let fill = if page { bare(&to) } else { bare(&to).trim_end_matches('/').to_string() };
            if !fill.to_lowercase().starts_with(&t) {
                continue;
            }
            match best.iter_mut().find(|b| b.0 == fill) {
                Some(b) => {
                    b.3 += n;
                    if b.2.is_empty() {
                        b.2 = name;
                    }
                }
                None => best.push((fill, to, name, n)),
            }
        }
        // One visit may have been a mistake; two are a habit.
        best.into_iter().filter(|b| b.3 >= 2).max_by_key(|b| b.3).map(|b| (b.0, b.1, b.2))
    }

    // ---- bookmarks

    pub fn bookmarks(&self) -> Vec<Value> {
        self.rows("SELECT id,title,url,folder FROM bookmarks ORDER BY folder, pos, id", [], |r| {
            let url: String = r.get(2)?;
            Ok(json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "host": host_of(&url), "url": url, "folder": r.get::<_, String>(3)?}))
        })
    }
    pub fn bookmark(&self, url: &str) -> Option<Value> {
        self.rows("SELECT id,title,folder FROM bookmarks WHERE url=?1", [url], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "folder": r.get::<_, String>(2)?}))
        })
        .pop()
    }
    pub fn add_bookmark(&self, title: &str, url: &str, folder: &str) {
        self.run(
            "INSERT INTO bookmarks(title,url,folder,pos,created) VALUES(?1,?2,?3,(SELECT COALESCE(MAX(pos),0)+1 FROM bookmarks),?4)
             ON CONFLICT(url) DO UPDATE SET title=?1, folder=?3",
            params![title, url, folder, now_ms()],
        );
    }
    pub fn edit_bookmark(&self, id: i64, title: &str, folder: &str) {
        self.run("UPDATE bookmarks SET title=?2, folder=?3 WHERE id=?1", params![id, title, folder]);
    }
    /// Another bookmark that already has the address gives way.
    pub fn move_bookmark_to(&self, id: i64, url: &str) {
        self.run("DELETE FROM bookmarks WHERE url=?2 AND id<>?1", params![id, url]);
        self.run("UPDATE bookmarks SET url=?2 WHERE id=?1", params![id, url]);
    }
    pub fn import_marks(&self, list: &[Mark]) {
        self.together(|| {
            for m in list {
                if self.bookmark(&m.url).is_none() {
                    self.add_bookmark(&m.title, &m.url, &m.folder);
                }
            }
        });
    }
    /// Puts a bookmark in front of another one of its folder, or last.
    pub fn order_bookmark(&self, id: i64, before: i64) {
        let all = self.bookmarks();
        let Some(folder) = all.iter().find(|b| b["id"] == id).map(|b| b["folder"].clone()) else { return };
        let mut ids: Vec<i64> = all.iter().filter(|b| b["folder"] == folder).filter_map(|b| b["id"].as_i64()).filter(|i| *i != id).collect();
        let at = ids.iter().position(|i| *i == before).unwrap_or(ids.len());
        ids.insert(at, id);
        self.together(|| {
            for (i, id) in ids.iter().enumerate() {
                self.run("UPDATE bookmarks SET pos=?2 WHERE id=?1", params![id, i as i64 + 1]);
            }
        });
    }
    pub fn remove_bookmark(&self, id: i64) {
        self.run("DELETE FROM bookmarks WHERE id=?1", [id]);
    }

    // ---- icons

    pub fn icon(&self, host: &str) -> Option<Vec<u8>> {
        self.db.query_row("SELECT png FROM icons WHERE host=?1", [host], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn set_icon(&self, host: &str, png: &[u8]) {
        self.run("INSERT INTO icons VALUES(?1,?2) ON CONFLICT(host) DO UPDATE SET png=?2", params![host, png]);
    }

    // ---- downloads

    pub fn add_download(&self, url: &str, path: &str) -> i64 {
        self.run("INSERT INTO downloads(url,path,size,state,at) VALUES(?1,?2,0,'active',?3)", params![url, path, now_ms()]);
        self.db.last_insert_rowid()
    }
    /// A file Oxide made itself, such as a screenshot.
    pub fn add_finished(&self, path: &str, size: i64) {
        let id = self.add_download("", path);
        self.finish_download(id, size, "done");
        self.scanned(id, "done", "own", "");
    }
    /// What the virus scan said: `clean`, `unknown:` with the reason or `virus:` with a name. Empty for files from before
    /// Oxide scanned them.
    /// `seal` says which file the verdict is about.
    pub fn scanned(&self, id: i64, state: &str, said: &str, seal: &str) {
        self.run("UPDATE downloads SET state=?2, scan=?3, seal=?4 WHERE id=?1", params![id, state, said, seal]);
    }
    pub fn finish_download(&self, id: i64, size: i64, state: &str) {
        self.run("UPDATE downloads SET size=?2, state=?3 WHERE id=?1", params![id, size, state]);
    }
    pub fn downloads(&self) -> Vec<Value> {
        self.rows("SELECT id,url,path,size,state,at,scan,seal FROM downloads ORDER BY id DESC LIMIT 300", [], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "url": r.get::<_, String>(1)?, "path": r.get::<_, String>(2)?,
                      "size": r.get::<_, i64>(3)?, "state": r.get::<_, String>(4)?, "at": r.get::<_, i64>(5)?, "scan": r.get::<_, String>(6)?, "seal": r.get::<_, String>(7)?}))
        })
    }
    pub fn download_path(&self, id: i64) -> Option<String> {
        self.db.query_row("SELECT path FROM downloads WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn remove_download(&self, id: i64) {
        self.run("DELETE FROM downloads WHERE id=?1", [id]);
    }
    /// Downloads that were running or paused when Oxide ended did not finish.
    pub fn close_stale_downloads(&self) {
        self.run("UPDATE downloads SET state='failed' WHERE state IN ('active','paused')", []);
    }
}

/// Puts a site in a list or takes it out, with the sites above it that would still cover it.
pub fn list_site(list: &mut Vec<String>, host: &str, listed: bool) {
    list.retain(|h| h != host && !host.ends_with(&format!(".{h}")));
    if listed {
        list.push(host.into());
    }
}

fn listed(list: &[String], host: &str) -> bool {
    list.iter().any(|a| host == a || host.ends_with(&format!(".{a}")))
}

fn like(s: &str) -> String {
    let mut out = String::from("%");
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Store {
        Store::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    #[test]
    fn a_strangers_settings_may_not_lower_protection_unnoticed() {
        let s = Settings { shield_allow: vec!["a.com".into()], ..Default::default() };
        let of = |v: Value| s.lowered_by(v.as_object().unwrap());
        assert!(of(json!({"shield": true, "zoom": 120, "shield_allow": ["a.com"], "home": "https://b.com/"})).is_empty());
        assert_eq!(of(json!({"shield": false, "click_ads": "off", "shield_allow": ["a.com", "evil.com"], "home": "file://evil/x"})), ["shield", "click_ads", "shield_allow", "home"]);
        assert_eq!(of(json!({"click_ads": "standard", "cookie_notices": false, "cookie_off": ["b.com"]})), if s.click_ads == "strict" { vec!["cookie_notices", "click_ads", "cookie_off"] } else { vec!["cookie_notices", "cookie_off"] });
        let strict = Settings { click_ads: "strict".into(), ..Default::default() };
        assert_eq!(strict.lowered_by(json!({"click_ads": "standard"}).as_object().unwrap()), ["click_ads"]);
    }

    #[test]
    fn history_counts_visits_and_keeps_titles() {
        let s = mem();
        s.visit("https://a.com/", "A");
        s.visit("https://a.com/", "");
        let h = s.history("", i64::MAX, 10);
        assert_eq!((h.len(), h[0]["visits"].as_i64(), h[0]["title"].as_str()), (1, Some(2), Some("A")));
    }

    #[test]
    fn clearing_part_of_the_history_drops_icons_nothing_needs() {
        let s = mem();
        s.import_visits(&[Visit { url: "https://old.com/".into(), title: "Old".into(), visits: 1, last: 1000 }]);
        s.visit("https://new.com/", "New");
        s.add_bookmark("M", "https://marked.com/", "");
        for h in ["old.com", "new.com", "marked.com"] {
            s.set_icon(h, b"x");
        }
        s.clear_history(5000);
        assert!(s.icon("old.com").is_some() && s.icon("new.com").is_none() && s.icon("marked.com").is_some());
    }

    #[test]
    fn unfinished_downloads_count_as_failed_after_a_restart() {
        let s = mem();
        for state in ["active", "paused", "done"] {
            let id = s.add_download("https://a.com/f", "C:\\f");
            s.finish_download(id, 5, state);
        }
        s.close_stale_downloads();
        let got: Vec<_> = s.downloads().iter().map(|d| d["state"].as_str().unwrap_or("").to_string()).collect();
        assert_eq!(got, ["done", "failed", "failed"]);
    }

    #[test]
    fn site_lists_and_search_addresses() {
        let mut l = vec!["a.com".to_string(), "b.com".into()];
        list_site(&mut l, "www.a.com", false);
        assert_eq!(l, ["b.com"]);
        let mut s = Settings::default();
        s.apply(&json!({"search_custom": "javascript:alert('%s')", "search_suggest": "https://x.com/"}));
        assert!(s.search_custom.is_empty() && s.search_suggest.is_empty());
    }

    #[test]
    fn suggestions_prefer_host_prefix_and_escape_wildcards() {
        let s = mem();
        for _ in 0..9 {
            s.visit("https://other.com/?r=rust", "mentions rust");
        }
        s.visit("https://www.rust-lang.org/", "Rust");
        let r = s.suggest("rust", 5);
        assert_eq!(r[0]["host"], "www.rust-lang.org");
        assert_eq!(r.len(), 2);
        assert!(s.suggest("%", 5).is_empty());
    }

    #[test]
    fn a_bookmarked_page_is_suggested_once() {
        let s = mem();
        s.visit("https://a.com/", "A");
        s.add_bookmark("A", "https://a.com/", "");
        let r = s.suggest("a.com", 5);
        assert_eq!((r.len(), r[0]["kind"].as_str()), (1, Some("bookmark")));
    }

    #[test]
    fn addresses_are_finished_from_habits() {
        let s = mem();
        for _ in 0..3 {
            s.visit("https://www.github.com/rust-lang/rust", "Rust");
        }
        s.visit("https://gitlab.com/", "GitLab");
        s.visit("https://once.example/", "");
        assert_eq!(s.complete("gi"), Some(("github.com".into(), "https://www.github.com/".into(), "".into())));
        assert_eq!(s.complete("GitHub.com/r").map(|c| c.0).as_deref(), Some("github.com/rust-lang/rust"));
        assert_eq!(s.complete("www.gi").map(|c| c.0).as_deref(), Some("www.github.com"));
        assert_eq!(s.complete("once"), None);
        assert_eq!(s.complete("git hub"), None);
        assert_eq!(s.complete("%"), None);
        s.add_bookmark("Once", "https://once.example/", "");
        assert_eq!(s.complete("once").map(|c| c.1).as_deref(), Some("https://once.example/"));
    }

    #[test]
    fn bookmarks_keep_the_order_they_are_dragged_into() {
        let s = mem();
        for n in ["a", "b", "c"] {
            s.add_bookmark(n, &format!("https://{n}.com/"), "");
        }
        let names = || s.bookmarks().iter().map(|b| b["title"].as_str().unwrap().to_string()).collect::<String>();
        s.order_bookmark(3, 1);
        assert_eq!(names(), "cab");
        s.order_bookmark(3, 0);
        assert_eq!(names(), "abc");
    }

    #[test]
    fn one_bad_setting_costs_only_itself() {
        let mut st = Settings::default();
        let bad = st.apply(&json!({"tab_width": "wide", "density": "compact", "nonsense": 1, "toolbar": ["back", "back", "menu"], "ui_size": 104, "home": "javascript:x"}));
        assert_eq!(bad.len(), 2);
        assert_eq!((st.tab_width, st.density.as_str(), st.ui_size, st.home.as_str()), (220, "compact", 100, "oxide://newtab/"));
        assert_eq!(st.toolbar, ["back", "address"]);
    }

    #[test]
    fn search_words_need_something_to_look_for() {
        let st = Settings::default();
        assert!(matches!(st.resolve("@w rust"), Some(Target::Search(u)) if u.starts_with("https://en.wikipedia.org/")));
        assert!(matches!(st.resolve("@w"), Some(Target::Search(u)) if u.starts_with("https://duckduckgo.com/")));
    }

    #[test]
    fn clearing_history_keeps_icons_for_bookmarks_only() {
        let s = mem();
        s.visit("https://a.com/", "");
        s.set_icon("a.com", b"x");
        s.set_icon("b.com", b"x");
        s.add_bookmark("B", "https://b.com/", "");
        s.clear_history(0);
        assert!(s.history("", i64::MAX, 9).is_empty());
        assert!(s.icon("a.com").is_none() && s.icon("b.com").is_some());
    }

    #[test]
    fn allowlist_covers_subdomains_but_not_lookalikes() {
        let st = Settings { shield_allow: vec!["a.com".into()], ..Default::default() };
        assert!(!st.shield_on_for("a.com") && !st.shield_on_for("www.a.com"));
        assert!(st.shield_on_for("nota.com"));
    }
}
