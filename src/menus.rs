//! What the menus and the address suggestions show.

use serde_json::{Value, json};
use std::rc::Rc;

use crate::app::{after, app, post};
use crate::tab::Tab;
use crate::util::*;
use crate::window::Window;
use crate::{downloads, omnibox, tools};

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}

/// What the address bar offers: the most likely meaning of the text first, then open tabs, bookmarks and history.
/// `fill` asks for the rest of an address the user has started to type.
pub fn suggestions(win: &Rc<Window>, text: &str, fill: bool) -> Vec<Value> {
    let app = app();
    let st = app.settings.borrow();
    let typed = text.trim();
    if let Some((w, rest)) = st.word(text) {
        return vec![json!({"kind": "search", "url": omnibox::search_url(&w.url, rest), "title": rest, "engine": w.name})];
    }
    let Some(t) = omnibox::resolve(text, &st.search_template()) else { return vec![] };
    let search = json!({"kind": "search", "url": omnibox::search_url(&st.search_template(), typed), "title": typed, "engine": st.search_name()});
    let is_search = matches!(t, omnibox::Target::Search(_));
    let whole = if fill && st.complete { app.store.complete(text.trim_start()) } else { None };
    let mut out = vec![];
    if let Some((fill, url, title)) = &whole {
        out.push(json!({"kind": "go", "url": url, "fill": fill, "title": title, "host": host_of(url)}));
    }
    // With an address filled in, the plain meaning of what was typed is still one step away.
    if is_search {
        out.push(search.clone());
    } else if whole.is_none() {
        out.push(json!({"kind": "go", "url": t.url(), "host": host_of(t.url())}));
    }
    let words: Vec<String> = typed.to_lowercase().split_whitespace().map(Into::into).collect();
    let tabs = app.all_windows().iter().filter(|w| w.private == win.private).flat_map(|w| w.every_tab()).filter(|t| t.space == win.space.get() && t.id != win.active.get()).collect::<Vec<_>>();
    for t in tabs.iter().filter(|t| matches(t, &words)).take(2) {
        out.push(tab_json(t, "tab"));
    }
    for v in app.store.suggest(text, 7) {
        if out.len() < 8 && !out.iter().any(|o| o["url"] == v["url"]) {
            out.push(v);
        }
    }
    if !is_search {
        out.push(search);
    }
    out
}

fn matches(t: &Tab, words: &[String]) -> bool {
    let url = t.url.borrow();
    let all = format!("{} {}", t.title.borrow(), url).to_lowercase();
    is_web(&url) && words.iter().map(|w| w.len()).sum::<usize>() > 1 && words.iter().all(|w| all.contains(w))
}

fn tab_json(t: &Tab, kind: &str) -> Value {
    json!({"kind": kind, "id": t.id, "title": *t.title.borrow(), "url": *t.url.borrow(), "host": *t.icon.borrow(), "icon": *t.icon.borrow(), "audible": t.audible.get()})
}

/// Asks the search engine for ideas once the typing pauses, if the user has turned that on.
pub fn ask_ideas(win: &Rc<Window>, text: &str, items: &[Value]) {
    let a = app();
    let turn = a.ideas.get() + 1;
    a.ideas.set(turn);
    let t = text.trim().to_string();
    let address = t.contains(['/', ':', '@', '\\']) || !t.contains(' ') && t.contains('.');
    if win.private || address || t.chars().count() < 2 || t.len() > 100 {
        return;
    }
    let (template, search) = { let st = a.settings.borrow(); (st.suggest_template(), st.search_template()) };
    let Some(template) = template else { return };
    let (hwnd, mut items, text) = (win.hwnd.0 as isize, items.to_vec(), text.to_string());
    after(120, move || {
        if app().ideas.get() != turn {
            return;
        }
        std::thread::spawn(move || {
            let Ok(b) = fetch_within(&omnibox::search_url(&template, &t), 1 << 16, 5) else { return };
            let ideas = read_ideas(&b);
            post(move || {
                let a = app();
                let win = a.all_windows().into_iter().find(|w| w.hwnd.0 as isize == hwnd);
                let Some(win) = win.filter(|w| a.ideas.get() == turn && w.overlay_kind() == "suggest") else { return };
                let mut n = 0;
                for i in ideas {
                    if n < 4 && items.len() < 10 && !items.iter().any(|o| o["title"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&i))) {
                        items.push(json!({"kind": "idea", "title": i, "url": omnibox::search_url(&search, &i)}));
                        n += 1;
                    }
                }
                if n > 0 {
                    win.overlay.send(&json!({"type": "update", "kind": "suggest", "data": {"items": items}}));
                    win.tell_toolbar(json!({"type": "ideas", "text": text, "items": items}));
                }
            });
        });
    });
}

/// `["typed", ["idea", …], …]`
fn read_ideas(b: &[u8]) -> Vec<String> {
    let v: Value = serde_json::from_slice(b).unwrap_or_default();
    v[1].as_array().into_iter().flatten().filter_map(|i| i.as_str()).map(|i| i.trim().chars().take(120).collect::<String>()).filter(|i| !i.is_empty()).collect()
}

fn folders() -> Vec<String> {
    let mut f: Vec<String> = app().store.bookmarks().iter().filter_map(|b| b["folder"].as_str().filter(|f| !f.is_empty()).map(Into::into)).collect();
    f.dedup();
    f
}

/// Bookmarks as the bar shows them: those outside of folders first, then the folders.
fn bar_items() -> Vec<Value> {
    let mut out: Vec<Value> = app().store.bookmarks().into_iter().filter(|b| b["folder"] == "").collect();
    out.extend(folders().into_iter().map(|f| json!({"name": f})));
    out
}
/// The start of that list, more than fits on any screen. The rest is in the menu at the end of the bar.
pub fn bar() -> Value {
    app().bar.borrow_mut().get_or_insert_with(|| Value::Array(bar_items().into_iter().take(150).collect())).clone()
}

/// Everything a menu shows, or None if it has nothing to show and stays closed.
pub fn data(win: &Rc<Window>, kind: &str, a: &Value) -> Option<Value> {
    let app = app();
    let tab = win.active_tab();
    let id = a["id"].as_i64().unwrap_or(0);
    // Without the codes that only track where a link was found.
    let clean = |url: &str| is_web(url).then(|| omnibox::strip_tracking(url).unwrap_or_else(|| url.to_string()));
    Some(match kind {
        "menu" => {
            let t = tab?;
            json!({"spaces": !win.private, "zoom": (t.zoom.get() * 100.0).round(), "web": is_web(&t.url.borrow()), "video": t.audible.get(), "readable": t.readable.get(), "reading": t.reading()})
        }
        "view" => {
            let st = app.settings.borrow();
            json!({"bar": st.bookmarks_show == "always", "side": st.tabs_place == "side", "split": win.pair_of(win.active.get()).is_some()})
        }
        "group" => {
            let g = win.groups_json().into_iter().find(|g| g["id"] == id)?;
            json!({"group": g, "count": win.group_tabs(id as u32).len(), "colors": crate::deck::COLORS})
        }
        "togroup" => json!({"id": id, "groups": win.groups_json().into_iter().map(|mut g| { g["count"] = json!(win.group_tabs(g["id"].as_u64().unwrap_or(0) as u32).len()); g }).collect::<Vec<_>>()}),
        "spaces" if !win.private => json!({"spaces": win.spaces_json()}),
        "space" | "endspace" if !win.private => {
            let s = app.space(id)?;
            let (tabs, downloads) = app.space_load(id);
            json!({"space": s, "first": s.id == crate::spaces::FIRST, "colors": crate::deck::COLORS, "tabs": tabs, "downloads": downloads, "fresh": a["fresh"] == true})
        }
        "tospace" if !win.private => json!({"id": id, "spaces": win.spaces_json()}),
        "tools" | "shot" => json!({}),
        "closed" => json!({"items": win.closed_list()}),
        "tabs" => {
            let mut all: Vec<(i64, Value)> = vec![];
            for w in app.all_windows().iter().filter(|w| w.private == win.private) {
                for t in w.every_tab() {
                    let here = w.hwnd == win.hwnd;
                    let mut v = tab_json(&t, "tab");
                    v["other"] = json!(!here);
                    v["space"] = json!(app.space(t.space).filter(|s| !w.private && s.id != win.space.get()));
                    // The tab on screen comes last: nobody is looking for that one.
                    all.push((if here && t.id == w.active.get() { 0 } else { -t.used.get() }, v));
                }
            }
            all.sort_by_key(|t| t.0);
            json!({"items": all.into_iter().map(|t| t.1).collect::<Vec<_>>()})
        }
        "edit" => {
            let clip = tools::read_clipboard();
            let clip = clip.trim();
            let is_url = !matches!(app.settings.borrow().resolve(clip), Some(omnibox::Target::Search(_)) | None);
            json!({"selected": a["selected"], "empty": a["empty"], "clip": !clip.is_empty(), "isUrl": is_url, "clean": tab.and_then(|t| clean(&t.url.borrow()))})
        }
        "shield" => {
            let t = tab?;
            let mut hosts: Vec<(String, u32)> = t.blocked_hosts.borrow().iter().map(|(h, n)| (h.clone(), *n)).collect();
            hosts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let st = app.settings.borrow();
            json!({"host": t.page_host(), "web": is_web(&t.url.borrow()), "on": t.shielded.get(), "global": st.shield,
                "blocked": t.blocked.get(), "hosts": hosts, "total": app.blocked_total.get(), "hidden": st.hidden.get(&t.page_host()).map_or(0, Vec::len)})
        }
        "site" => {
            let t = tab?;
            let url = if t.reading() { t.address() } else { t.url.borrow().clone() };
            let host = if t.reading() { host_of(&url) } else { t.page_host() };
            app.with_settings(win.private, |st| {
                let dark = (st.dark_pages && app.dark.get()).then(|| !st.dark_off_for(&host));
                json!({"url": url, "host": host, "reading": t.reading(), "web": is_web(&url), "safety": *t.safety.borrow(), "openedBy": t.opened_by(), "shieldOn": st.shield, "shield": st.shield_on_for(&host), "popups": st.may_open_tabs(&host), "dark": dark, "cookiesOn": st.cookie_notices, "cookies": st.cookies_on_for(&host)})
            })
        }
        "held" => {
            let t = tab?;
            let list: Vec<Value> = t.held.borrow().iter().rev().map(|h| json!({"url": h.url, "host": host_of(&h.url), "why": h.why})).collect();
            json!({"items": list, "host": t.page_host()})
        }
        "exts" => json!({"exts": if win.private { vec![] } else { app.exts_json() }}),
        "downloads" => json!({"items": downloads::list(win.private).into_iter().take(6).collect::<Vec<_>>()}),
        "bookmark" => {
            let t = tab?;
            let url = if t.reading() { t.address() } else { t.url.borrow().clone() };
            if !is_web(&url) && !url.starts_with("file:") {
                return None;
            }
            let was = app.store.bookmark(&url);
            if was.is_none() {
                app.store.add_bookmark(&t.title.borrow(), &url, "");
                app.notify("bookmarks");
            }
            json!({"isNew": was.is_none(), "mark": app.store.bookmark(&url), "folders": folders()})
        }
        "mark" | "markedit" => {
            let m = app.store.bookmarks().into_iter().find(|b| b["id"] == id)?;
            json!({"isNew": false, "mark": m, "folders": folders()})
        }
        "tab" => {
            let t = win.here(id as u32)?;
            json!({"id": t.id, "spaces": !win.private && app.usable_spaces().len() > 1, "side": app.settings.borrow().tabs_place == "side", "pinned": t.pinned.get(), "group": t.group.get(), "groups": !win.groups.borrow().is_empty(), "beside": win.pair_of(t.id).is_some(), "volume": t.volume.get(), "muted": t.muted.get(), "count": win.tabs.borrow().len(), "alone": win.every_tab().len() == 1, "video": t.audible.get(),
                "active": t.id == win.active.get(), "asleep": t.asleep.get() || t.view().is_none(), "clean": clean(&t.url.borrow())})
        }
        "folder" => {
            let name = s(a, "folder");
            json!({"items": app.store.bookmarks().into_iter().filter(|b| b["folder"] == name).collect::<Vec<_>>()})
        }
        "moremarks" => json!({"items": bar_items().into_iter().skip(a["from"].as_u64().unwrap_or(0) as usize).take(500).collect::<Vec<_>>()}),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideas_are_read_in_the_common_form_only() {
        assert_eq!(read_ideas(br#"["ru",["rust"," ruby ",7,""],[],{}]"#), ["rust", "ruby"]);
        assert!(read_ideas(b"<html>").is_empty() && read_ideas(b"{}").is_empty());
    }
}
