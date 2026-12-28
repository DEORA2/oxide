//! Copies bookmarks and history from other browsers on this computer. Only when the user asks, and never passwords.

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::app::{app, post};
use crate::store::{Mark, Visit};
use crate::util::{is_web, now_ms};

const BROWSERS: &[(&str, &str)] = &[
    ("Chrome", r"Google\Chrome\User Data"),
    ("Edge", r"Microsoft\Edge\User Data"),
    ("Brave", r"BraveSoftware\Brave-Browser\User Data"),
    ("Vivaldi", r"Vivaldi\User Data"),
];
const NEWEST: usize = 20_000;

pub struct Source {
    pub name: String,
    dir: PathBuf,
}

/// Profiles that have something to copy. Looks only at which files exist and what the profiles are called.
pub fn sources() -> Vec<Source> {
    // The tests stand in a folder of their own.
    let Some(root) = crate::guard::test_var("OXIDE_TEST_BROWSERS").map(Into::into).or_else(|| std::env::var_os("LOCALAPPDATA")).map(PathBuf::from) else { return vec![] };
    let mut out = vec![];
    for (browser, dir) in BROWSERS {
        let base = root.join(dir);
        let state: Value = std::fs::read(base.join("Local State")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut found: Vec<PathBuf> = std::fs::read_dir(&base).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| n == "Default" || n.to_string_lossy().starts_with("Profile ")))
            .filter(|p| p.join("Bookmarks").is_file() || p.join("History").is_file())
            .collect();
        found.sort();
        let many = found.len() > 1;
        for dir in found {
            let key = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let who = state["profile"]["info_cache"][&key]["name"].as_str().unwrap_or(&key);
            out.push(Source { name: if many { format!("{browser} ({who})") } else { browser.to_string() }, dir });
        }
    }
    out
}

/// Reads on a worker thread, stores on this one, then tells every page how it went.
pub fn run(index: usize, history: bool) {
    let Some(from) = sources().into_iter().nth(index) else { return done(Err("That browser is no longer there".into())) };
    let temp = app().dir.join(format!("import-{}.db", now_ms()));
    std::thread::spawn(move || {
        let marks = std::fs::read(from.dir.join("Bookmarks")).ok().and_then(|b| serde_json::from_slice(&b).ok()).map(|v| read_marks(&v)).unwrap_or_default();
        let past = if history { read_history(&from.dir.join("History"), &temp) } else { Ok(vec![]) };
        let _ = std::fs::remove_file(&temp);
        post(move || {
            let a = app();
            a.store.import_marks(&marks);
            let r = past.map(|p| {
                a.store.import_visits(&p);
                (marks.len(), p.len())
            });
            a.notify("bookmarks");
            a.notify("history");
            done(r);
        });
    });
}

fn done(r: Result<(usize, usize), String>) {
    app().send_pages(&match r {
        Ok((b, h)) => json!({"type": "imported", "bookmarks": b, "history": h}),
        Err(e) => json!({"type": "imported", "error": e}),
    });
}

fn read_marks(file: &Value) -> Vec<Mark> {
    fn walk(node: &Value, folder: &str, out: &mut Vec<Mark>) {
        for c in node["children"].as_array().into_iter().flatten() {
            let name = c["name"].as_str().unwrap_or("");
            if c["type"] == "folder" {
                // Oxide has one level of folders, so the path becomes the name.
                walk(c, &if folder.is_empty() { name.to_string() } else { format!("{folder} / {name}") }, out);
            } else if let Some(url) = c["url"].as_str().filter(|u| is_web(u)) {
                out.push(Mark { title: name.into(), url: url.into(), folder: folder.into() });
            }
        }
    }
    let mut out = vec![];
    for (root, folder) in [("bookmark_bar", ""), ("other", "Other bookmarks"), ("synced", "Mobile bookmarks")] {
        walk(&file["roots"][root], folder, &mut out);
    }
    out
}

/// The other browser may be running and hold its file open, so this reads a copy.
fn read_history(file: &Path, temp: &Path) -> Result<Vec<Visit>, String> {
    if !file.is_file() {
        return Ok(vec![]);
    }
    let fail = |_| "Its history is in use. Close that browser and try again. Bookmarks were copied.".to_string();
    std::fs::copy(file, temp).map_err(|_| fail(()))?;
    let read = || -> rusqlite::Result<Vec<Visit>> {
        let db = Connection::open_with_flags(temp, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let mut st = db.prepare("SELECT url,title,visit_count,last_visit_time FROM urls WHERE hidden=0 ORDER BY last_visit_time DESC LIMIT ?1")?;
        let rows = st.query_map([NEWEST as i64], |r| {
            // Microseconds since 1601
            Ok(Visit { url: r.get(0)?, title: r.get(1)?, visits: r.get(2)?, last: r.get::<_, i64>(3)? / 1000 - 11_644_473_600_000 })
        })?;
        rows.filter(|v| v.as_ref().is_ok_and(|v| is_web(&v.url) && v.last > 0) || v.is_err()).collect()
    };
    read().map_err(|_| fail(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_become_one_level() {
        let v = json!({"roots": {"bookmark_bar": {"children": [{"type": "url", "name": "A", "url": "https://a.com/"},
            {"type": "folder", "name": "Work", "children": [{"type": "folder", "name": "Old", "children": [{"type": "url", "name": "B", "url": "https://b.com/"}]},
                {"type": "url", "name": "x", "url": "javascript:alert(1)"}]}]}, "other": {"children": [{"type": "url", "name": "C", "url": "http://c.com/"}]}}});
        let got: Vec<(String, String)> = read_marks(&v).into_iter().map(|m| (m.folder, m.title)).collect();
        let want = [("", "A"), ("Work / Old", "B"), ("Other bookmarks", "C")].map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(got, want);
    }
}
