//! Messages from the browser's own pages. Websites have no way to reach this code:
//! their message channel is off, and the sender's address is checked by the caller.

use serde_json::{Value, json};
use std::rc::Rc;

use crate::app::{app, defer};
use crate::store::Settings;
use crate::tab::Tab;
use crate::util::*;
use crate::window::{Open, Window};
use crate::{default, downloads, import, look, menus, omnibox, rules, signins, tools};

pub enum Src {
    Toolbar,
    Overlay,
    /// The tab, and which of the browser's pages the engine says is talking.
    Page(Rc<Tab>, String),
}

impl Src {
    fn send(&self, win: &Window, msg: &Value) {
        match self {
            Src::Toolbar => win.tell_toolbar(msg.clone()),
            Src::Overlay => win.overlay.send(msg),
            Src::Page(t, _) => t.send(msg),
        }
    }
}

pub fn receive(win: &Rc<Window>, src: Src, text: &str) {
    let Ok(m) = serde_json::from_str::<Value>(text) else { return };
    let win = win.clone();
    // Many commands create or close views, which is not allowed inside a WebView2 event.
    defer(move || {
        let cmd = m["cmd"].as_str().unwrap_or("");
        let a = &m["args"];
        let out = match &src {
            Src::Page(t, from) => if rules::page_may(from, cmd) { page(&win, t, from, cmd, a) } else { eprintln!("{from} may not {cmd}"); None },
            _ => ui(&win, cmd, a).or_else(|| shared(&win, cmd, a)),
        };
        if m["id"].is_number() {
            src.send(&win, &json!({"re": m["id"], "data": out}));
        }
    });
}

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}
fn num(a: &Value, k: &str) -> u32 {
    a[k].as_u64().unwrap_or(0) as u32
}
fn id(a: &Value) -> u32 {
    num(a, "id")
}

/// Commands for the toolbar and its menus.
fn ui(win: &Rc<Window>, cmd: &str, a: &Value) -> Option<Value> {
    let app = app();
    match cmd {
        "ready" => win.toolbar_ready(),
        "color" => {
            win.set_colors(a);
            if app.dark.replace(a["dark"] == true) != (a["dark"] == true) {
                app.fit_dark();
            }
        }
        "cmd" => win.command(s(a, "name")),
        "go" => {
            let target = app.settings.borrow().resolve(s(a, "text"));
            win.hide_overlay();
            if let Some(t) = target {
                if a["newTab"] == true {
                    win.new_tab(t.url(), Open::Front).fall_back(&t);
                } else if let Some(tab) = win.active_tab() {
                    tab.go_target(&t);
                    win.focus_content();
                }
            }
        }
        "focusPage" => {
            win.hide_overlay();
            win.focus_content();
        }
        "tab.activate" => win.activate(id(a)),
        "tab.pick" => {
            // Private windows never lead to normal ones, or the other way round.
            let w = app.all_windows().into_iter().find(|w| w.private == win.private && w.tab(id(a)).is_some())?;
            win.hide_overlay();
            w.front();
            w.activate(id(a));
            w.focus_content();
        }
        "tab.shut" => app.all_windows().into_iter().filter(|w| w.private == win.private).for_each(|w| w.close_tab(id(a))),
        "tab.sleep" => win.tab(id(a))?.sleep(),
        "tab.pip" => win.tab(id(a))?.pop_out(),
        "tab.close" => win.close_tab(id(a)),
        "tab.move" => win.place_tab(id(a), num(a, "before"), num(a, "group")),
        "tab.group" => {
            // To a group of its own, to one there is, or out of all.
            let to = a["to"].as_u64().map(|g| g as u32);
            win.group_tab(id(a), to);
            if to == Some(0) {
                win.name_group(id(a));
            }
        }
        "tab.volume" => win.tab(id(a))?.set_volume(num(a, "to")),
        "group.move" => win.place_group(id(a), num(a, "before")),
        "group.edit" => win.edit_group(id(a), a),
        "group.end" => win.end_group(id(a), a["close"] == true),
        "group.add" => {
            let t = win.new_tab("oxide://newtab/", Open::Back);
            win.group_tab(t.id, Some(id(a)));
            win.activate(t.id);
            win.focus_address();
        }
        "space.go" => {
            win.hide_overlay();
            win.go_space(a["id"].as_i64()?);
            if win.active_tab().is_some_and(|t| !t.url.borrow().starts_with("oxide://newtab")) {
                win.focus_content();
            }
        }
        "space.new" if !win.private => {
            win.hide_overlay();
            let Some(id) = app.new_space() else {
                win.note("There are as many spaces as Oxide can hold");
                return Some(Value::Null);
            };
            win.go_space(id);
            win.sync();
            // Asks for a name at its button, which is in the toolbar once that has heard of the space.
            let w = win.clone();
            defer(move || w.tell_toolbar(json!({"type": "menu", "kind": "space", "at": "#space", "more": {"end": false, "id": id, "fresh": true}})));
        }
        "space.edit" => app.edit_space(a["id"].as_i64()?, a),
        "space.delete" if !win.private => {
            win.hide_overlay();
            app.delete_space(win, a["id"].as_i64()?);
        }
        "tab.space" => win.send_tab(id(a), a["to"].as_i64()?),
        "tab.carry" => win.carry(id(a), a["x"].as_f64()?, a["y"].as_f64()?),
        "tab.stay" => win.carry_ends(),
        "tab.drop" => win.let_go(id(a), (a["x"].as_f64()?, a["y"].as_f64()?), (a["gx"].as_f64()?, a["gy"].as_f64()?)),
        "tab.window" => win.tab_to_window(id(a)),
        "split.join" => win.join(win.active.get(), id(a)),
        "split.part" => win.part(id(a)),
        "tab.pin" => win.pin_tab(id(a), a["on"] == true),
        "tab.mute" => {
            if let Some(t) = win.tab(id(a)) {
                t.set_muted(a["on"] == true);
            }
        }
        "tab.reload" => {
            if let Some(v) = win.tab(id(a)).and_then(|t| t.view()) {
                let _ = unsafe { v.web.Reload() };
            }
        }
        "tab.duplicate" => {
            if let Some(t) = win.tab(id(a)) {
                let url = t.address();
                win.new_tab(if url.is_empty() { "oxide://newtab/" } else { &url }, Open::Front);
            }
        }
        "tab.closeOthers" | "tab.closeRight" => {
            let keep = id(a);
            let ids: Vec<(u32, bool)> = win.tabs.borrow().iter().map(|t| (t.id, t.pinned.get())).collect();
            let at = ids.iter().position(|t| t.0 == keep)?;
            win.activate(keep);
            for (i, (t, pinned)) in ids.iter().enumerate() {
                if *t != keep && !pinned && (cmd == "tab.closeOthers" || i > at) {
                    win.close_tab(*t);
                }
            }
        }

        "suggest" => {
            let text = s(a, "text");
            let items = menus::suggestions(win, text, a["fill"] == true);
            if items.is_empty() {
                win.hide_overlay();
            } else {
                win.open_overlay("suggest", &a["rect"], json!({"items": items, "sel": 0}));
                menus::ask_ideas(win, text, &items);
            }
            return Some(Value::Array(items));
        }
        "suggest.sel" => win.overlay.send(&json!({"type": "sel", "sel": a["sel"]})),
        "suggest.pick" => win.tell_toolbar(json!({"type": "pick", "kind": a["kind"], "id": a["id"], "url": a["url"], "newTab": a["newTab"]})),
        "suggest.forget" => app.forget(s(a, "url")),

        "menu" => {
            let kind = s(a, "kind").to_string();
            if kind == "trail" {
                // The engine has to be asked for this one.
                let (me, rect) = (win.clone(), a["rect"].clone());
                win.active_tab()?.trail(s(a, "way") == "back", move |items| me.open_overlay("trail", &rect, json!({"items": items})));
                return Some(Value::Null);
            }
            let data = menus::data(win, &kind, a)?;
            if a["again"] == true { win.turn_overlay(&kind, data) } else { win.open_overlay(&kind, &a["rect"], data) }
            if let ("site", Some(t)) = (kind.as_str(), win.active_tab()) {
                let (me, at) = (win.clone(), tools::origin(&t.address()));
                if let Some(p) = t.view().and_then(|v| v.profile()) {
                    tools::permissions(&p, move |all| {
                        let own: serde_json::Map<String, Value> = all.iter().filter(|p| tools::origin(s(p, "origin")) == at).map(|p| (s(p, "kind").to_string(), p["state"].clone())).collect();
                        if !own.is_empty() {
                            me.overlay.send(&json!({"type": "update", "kind": "site", "data": {"perms": own}}));
                        }
                    });
                }
            }
        }
        "closed.open" => {
            win.hide_overlay();
            win.reopen(a["at"].as_u64().map(|i| i as usize));
        }
        "closed.clear" => win.clear_closed(),
        "trail.go" => {
            win.hide_overlay();
            let v = win.active_tab()?.view()?;
            v.cdp("Page.navigateToHistoryEntry", &json!({"entryId": a["id"].as_i64()?}), |_| {});
            win.focus_content();
        }
        "edit.do" => {
            let what = s(a, "what");
            win.hide_overlay();
            let text = if what == "paste" || what == "go" { tools::read_clipboard() } else { String::new() };
            if what == "go" {
                let t = app.settings.borrow().resolve(&text)?;
                win.active_tab()?.go_target(&t);
                win.focus_content();
            } else {
                win.tell_toolbar(json!({"type": "edit", "what": what, "text": text}));
            }
        }
        "clip.write" => tools::write_clipboard(s(a, "text")),
        "open.private" => {
            win.hide_overlay();
            if is_web(s(a, "url")) {
                tools::open_in_window(win, s(a, "url"), true);
            }
        }
        "page.do" => win.page_do(a),
        "zap.size" => win.zap_size(a["by"].as_i64().unwrap_or(0)),
        "zap.hide" => win.zap_hide(),
        "zap.undo" => {
            let mut hidden = app.settings.borrow().hidden.clone();
            hidden.remove(s(a, "host"));
            app.update_settings(&json!({"hidden": hidden}));
            win.command("nav.reload");
        }
        "site.perm" => {
            let t = win.active_tab()?;
            let at = tools::origin(&t.address());
            tools::set_permission(&t.view()?.profile()?, &at, s(a, "kind"), s(a, "state"), || {});
        }
        "site.clear" => win.active_tab()?.clear_site(),
        "dark.site" => app.switch_site(win.private, "dark", s(a, "host"), a["on"] != true),
        "overlay.ready" => win.overlay_ready(),
        "overlay.size" => win.size_overlay(s(a, "kind"), a["w"].as_f64().unwrap_or(0.0), a["h"].as_f64().unwrap_or(0.0)),
        "overlay.hide" => {
            win.hide_overlay();
            if a["focusPage"] == true {
                win.focus_content();
            }
        }

        "shield.site" => {
            app.switch_site(win.private, "shield", s(a, "host"), a["on"] != true);
            win.command("nav.reload");
        }

        "held.open" => {
            let t = win.active_tab()?;
            let found = t.held.borrow().iter().find(|h| h.url == s(a, "url")).map(|h| (h.url.clone(), h.why == "under"));
            win.hide_overlay();
            match found.filter(|h| is_web(&h.0) || h.0.starts_with("file:") && !rules::remote_file(&h.0)) {
                Some((u, true)) => t.go(&u), // it was this tab that was to go there
                Some((u, false)) => _ = win.new_tab(&u, Open::Front),
                None => {}
            }
        }
        "cookies.site" => {
            app.switch_site(win.private, "cookies", s(a, "host"), a["on"] != true);
            win.command("nav.reload");
        }
        "popup.site" => {
            app.switch_site(win.private, "popup", s(a, "host"), a["on"] == true);
            win.command("nav.reload");
        }

        "ext.open" => win.open_ext(s(a, "id"), &a["rect"]),
        "engine.renew" => app.renew_engine(win),
        "ext.store" => app.prepare_store_ext(win, s(a, "id")),
        // The prompt says which question it shows. Another window may have asked something else since.
        "ext.confirm" | "ext.confirmRemove" if a["job"] != app.ext_job.get() => win.hide_overlay(),
        "ext.confirm" => app.confirm_ext(win),
        "ext.confirmRemove" => app.confirm_remove(win),
        _ => return None,
    }
    Some(Value::Null)
}

/// Commands both menus and internal pages may use.
fn shared(win: &Rc<Window>, cmd: &str, a: &Value) -> Option<Value> {
    let app = app();
    match cmd {
        "open" => {
            let url = s(a, "url");
            // Stored addresses only: nothing here may run script in a page.
            let ok = is_web(url) || ["oxide://", "file:", "chrome-extension://", "ftp:"].iter().any(|p| url.starts_with(p));
            if ok {
                win.hide_overlay();
                match (s(a, "where"), win.active_tab()) {
                    ("here", Some(t)) => t.go(url),
                    ("back", _) => _ = win.new_tab(url, Open::Back),
                    _ => _ = win.new_tab(url, Open::Front),
                }
            }
        }
        "bookmark.save" => {
            app.store.add_bookmark(s(a, "title"), s(a, "url"), s(a, "folder").trim());
            app.notify("bookmarks");
        }
        "bookmark.edit" => {
            app.store.edit_bookmark(a["id"].as_i64()?, s(a, "title"), s(a, "folder").trim());
            if is_web(s(a, "url")) {
                app.store.move_bookmark_to(a["id"].as_i64()?, s(a, "url"));
            }
            app.notify("bookmarks");
        }
        "bookmark.move" => {
            app.store.order_bookmark(a["id"].as_i64()?, a["before"].as_i64().unwrap_or(0));
            app.notify("bookmarks");
        }
        "bookmark.remove" => {
            app.store.remove_bookmark(a["id"].as_i64()?);
            app.notify("bookmarks");
        }
        "downloads.list" => return Some(Value::Array(downloads::list(win.private))),
        "downloads.act" => downloads::act(win, a["id"].as_i64()?, s(a, "what")),
        _ => return None,
    }
    Some(Value::Null)
}

/// Commands for internal pages shown in a tab.
fn page(win: &Rc<Window>, tab: &Rc<Tab>, from: &str, cmd: &str, a: &Value) -> Option<Value> {
    let app = app();
    match cmd {
        "settings.set" => {
            let mut change = a.as_object()?.clone();
            change.retain(|k, _| rules::page_may_set(from, k));
            app.update_settings(&Value::Object(change));
        }
        "crash.get" => return Some(json!({"url": tab.address()})),
        "crash.reload" => tab.load_again(),
        "read.get" => {
            let a = tab.article();
            let st = app.settings.borrow();
            return Some(json!({"article": a.as_ref().map(|a| &a.1), "url": a.as_ref().map(|a| &a.0),
                "settings": {"read_size": st.read_size, "read_width": st.read_width, "read_font": st.read_font, "read_paper": st.read_paper}}));
        }
        "read.leave" => tab.leave_reading(),
        "newtab" => return Some(new_tab(win)),
        "ntp.picture" => return Some(json!(app.set_picture(s(a, "data")))),
        "info" => return Some(json!({"private": win.private})),
        "go" => {
            let t = app.settings.borrow().resolve(s(a, "text"))?;
            tab.go_target(&t);
        }
        "history.list" => {
            let before = a["before"].as_i64().unwrap_or(i64::MAX);
            return Some(Value::Array(app.store.history(s(a, "query"), before, 150)));
        }
        "history.forget" => app.forget(s(a, "url")),
        "import.sources" => return Some(import::sources().iter().map(|b| json!({"name": b.name})).collect()),
        "import.run" => import::run(a["index"].as_u64()? as usize, a["history"] == true),
        "signins.sources" => return Some(signins::sources().iter().map(|b| json!({"name": b.name, "page": b.page})).collect()),
        "signins.start" => return Some(signins::start(a["index"].as_u64()? as usize, tab.space)),
        "signins.state" => return Some(signins::state()),
        "signins.stop" => signins::stop(),
        "signins.folder" => signins::show_folder(),
        "signins.copy" => signins::copy_page(),
        "default.get" => return Some(default::state()),
        "default.set" => default::register(),
        "default.undo" => default::unregister(),
        "perms.list" => list_permissions(tab),
        "perms.forget" => {
            let me = tab.clone();
            tools::set_permission(&tab.view()?.profile()?, s(a, "origin"), s(a, "kind"), "ask", move || list_permissions(&me));
        }
        "keys.list" => return Some(crate::keys::list()),
        "keys.record" => app.recording.set(if a["on"] == true { tab.id } else { 0 }),
        "settings.import" => return Some(app.import_settings(&a["settings"], a["code"] == true)),
        "clear" => {
            let what: Vec<String> = serde_json::from_value(a["what"].clone()).unwrap_or_default();
            app.clear_data(&what, a["since"].as_i64().unwrap_or(0));
        }
        "bookmarks.list" => return Some(Value::Array(app.store.bookmarks())),
        "bookmarks.import" => {
            let mut n = 0;
            for b in a["items"].as_array()? {
                if is_web(s(b, "url")) {
                    app.store.add_bookmark(s(b, "title"), s(b, "url"), s(b, "folder"));
                    n += 1;
                }
            }
            app.notify("bookmarks");
            return Some(json!(n));
        }
        "settings.get" => {
            let engines: Vec<Value> = omnibox::ENGINES.iter().map(|e| json!({"id": e.0, "name": e.1})).collect();
            let st = app.settings.borrow();
            return Some(json!({"settings": *st, "defaults": Settings::default(), "look": look::choices(&st), "themeName": st.store_theme.as_ref().map(|t| &t.name), "engines": engines, "downloadDir": downloads::folder().to_string_lossy(), "version": env!("CARGO_PKG_VERSION"),
                "update": app.update_json(),
                "private": win.private,
                "space": app.space(tab.space).filter(|_| app.usable_spaces().len() > 1).map(|s| s.name),
                "engine": app.engine_version(), "lists": app.shield.lists_json(), "listStatus": *app.list_status.borrow(), "blocked": app.blocked_total.get()}));
        }
        "shield.update" => app.update_lists(true),
        "update.check" => app.check_update(true),
        "update.restart" => app.renew_engine(win),
        "ext.list" => return Some(Value::Array(app.exts_json())),
        "ext.enable" => app.enable_ext(s(a, "id"), a["on"] == true),
        "ext.remove" => app.remove_ext(s(a, "id")),
        "ext.update" => app.prepare_store_ext(win, s(a, "id")),
        "ext.updateAll" => app.update_exts(true),
        "ext.options" => {
            let e = app.exts.borrow().iter().find(|e| e.id == s(a, "id")).and_then(|e| e.man.options.clone().map(|o| format!("chrome-extension://{}/{o}", e.id)));
            win.new_tab(&e?, Open::Front);
        }
        "downloads.folder" => {
            if let Some(dir) = downloads::pick_folder(win.hwnd) {
                app.update_settings(&json!({"download_dir": dir.to_string_lossy()}));
            }
        }
        "ext.folder" => {
            if let Some(dir) = downloads::pick_folder(win.hwnd) {
                app.prepare_folder_ext(win, &dir);
            }
        }
        _ => return shared(win, cmd, a),
    }
    Some(Value::Null)
}

fn list_permissions(tab: &Rc<Tab>) {
    let me = tab.clone();
    if let Some(p) = tab.view().and_then(|v| v.profile()) {
        tools::permissions(&p, move |list| me.send(&json!({"type": "perms", "list": list})));
    }
}

/// What the new tab page shows: the user's own shortcuts first, then sites visited often.
fn new_tab(win: &Window) -> Value {
    let app = app();
    let st = app.settings.borrow();
    let mut sites: Vec<Value> = vec![];
    if !win.private && st.ntp_sites != "none" {
        let room = st.ntp_rows as usize * 4 - 1; // the last place is for "Add shortcut"
        sites = st.pins.iter().map(|p| json!({"url": p.url, "title": p.title, "host": host_of(&p.url), "pin": true})).collect();
        if st.ntp_sites == "mixed" {
            let known = |h: &str| st.ntp_hidden.iter().any(|x| x == h) || st.pins.iter().any(|p| same_site(&p.url, &format!("https://{h}/")));
            for mut t in app.store.top_sites(60) {
                if sites.len() >= room {
                    break;
                }
                if !known(s(&t, "host")) {
                    let name = Some(s(&t, "title")).filter(|t| !t.is_empty()).unwrap_or(s(&t, "host").trim_start_matches("www.")).to_string();
                    t["title"] = json!(name);
                    t["pin"] = json!(false);
                    sites.push(t);
                }
            }
        }
    }
    json!({"private": win.private, "search": st.search_name(), "blocked": if st.ntp_blocked { app.blocked_total.get() } else { 0 }, "head": st.ntp_head, "name": st.ntp_name,
        "show": st.ntp_sites, "sites": sites, "pins": st.pins, "hidden": st.ntp_hidden})
}
