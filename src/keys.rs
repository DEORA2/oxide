//! Keyboard shortcuts. WebView2 reports them whichever part of the window has focus. The user can change them all.

use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use webview2_com::AcceleratorKeyPressedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::Interface;

use crate::app::{app, defer};
use crate::util::get;
use crate::window::Window;

/// Command, name in Settings, default keys, and whether the engine does the same by itself in a page.
type Action = (&'static str, &'static str, &'static [&'static str], bool);
const ACTIONS: &[(&str, &[Action])] = &[
    ("Tabs", &[
        ("tab.new", "New tab", &["Ctrl+T"], false),
        ("tab.close", "Close tab", &["Ctrl+W", "Ctrl+F4"], false),
        ("tab.reopen", "Reopen closed tab", &["Ctrl+Shift+T"], false),
        ("tab.next", "Next tab", &["Ctrl+Tab", "Ctrl+PageDown"], false),
        ("tab.prev", "Previous tab", &["Ctrl+Shift+Tab", "Ctrl+PageUp"], false),
        ("tab.last", "Last tab", &["Ctrl+9"], false),
        ("tabs.search", "Find an open tab", &["Ctrl+Shift+A"], false),
        ("space.next", "Next space", &["Ctrl+Shift+PageDown"], false),
        ("space.prev", "Previous space", &["Ctrl+Shift+PageUp"], false),
        ("tab.mute", "Mute or unmute tab", &["Ctrl+M"], false),
        ("tab.louder", "Make tab louder", &[], false),
        ("tab.quieter", "Make tab quieter", &[], false),
        ("group.new", "Put tab in a new group, or take it out", &[], false),
        ("tabs.side", "Tabs at the side or on top", &["Ctrl+Shift+Comma"], false),
        ("tabs.small", "Only icons at the side", &[], false),
    ]),
    ("Windows", &[
        ("win.new", "New window", &["Ctrl+N"], false),
        ("win.private", "New private window", &["Ctrl+Shift+N"], false),
        ("win.close", "Close window", &["Ctrl+Shift+W"], false),
        ("win.fullscreen", "Full screen", &["F11"], false),
        ("split.toggle", "Split view on or off", &["Ctrl+Shift+E"], false),
        ("split.other", "Go to the other side", &[], false),
        ("split.swap", "Swap sides", &[], false),
    ]),
    ("Getting around", &[
        ("focus.address", "Go to the address bar", &["Ctrl+L", "Ctrl+K", "Alt+D", "F6"], false),
        ("nav.back", "Back", &["Alt+Left"], true),
        ("nav.forward", "Forward", &["Alt+Right"], true),
        ("nav.reload", "Reload", &["Ctrl+R", "F5"], true),
        ("nav.home", "Home", &["Alt+Home"], false),
    ]),
    ("Page", &[
        ("page.find", "Find in page", &["Ctrl+F"], true),
        ("page.read", "Reading view", &["F9"], false),
        ("page.print", "Print", &["Ctrl+P"], true),
        ("page.save", "Save page", &["Ctrl+S"], true),
        ("page.shot", "Screenshot of what is on screen", &["Ctrl+Shift+S"], false),
        ("page.shotfull", "Screenshot of the whole page", &[], false),
        ("page.pip", "Pop out video", &[], false),
        ("zoom.in", "Zoom in", &["Ctrl+Plus", "Ctrl+Shift+Plus", "Ctrl+NumPlus", "Ctrl+Shift+NumPlus"], false),
        ("zoom.out", "Zoom out", &["Ctrl+Minus", "Ctrl+Shift+Minus", "Ctrl+NumMinus", "Ctrl+Shift+NumMinus"], false),
        ("zoom.reset", "Reset zoom", &["Ctrl+0", "Ctrl+Num0"], false),
    ]),
    ("Browser", &[
        ("bookmark.toggle", "Bookmark this page", &["Ctrl+D"], false),
        ("bookmark.bar", "Show or hide the bookmarks bar", &["Ctrl+Shift+B"], false),
        ("open.bookmarks", "Bookmarks", &["Ctrl+Shift+O"], false),
        ("open.history", "History", &["Ctrl+H"], false),
        ("open.downloads", "Downloads", &["Ctrl+J"], false),
        ("open.extensions", "Extensions", &[], false),
        ("open.settings", "Settings", &[], false),
        ("open.clear", "Delete browsing data", &["Ctrl+Shift+Delete"], false),
        ("page.devtools", "Developer tools", &["F12", "Ctrl+Shift+I"], true),
        ("page.tasks", "Task manager", &["Shift+Esc"], false),
    ]),
];
/// Always there unless the user gives the key to something else.
const FIXED: &[(&str, &str)] = &[("Ctrl+1", "tab.1"), ("Ctrl+2", "tab.2"), ("Ctrl+3", "tab.3"), ("Ctrl+4", "tab.4"), ("Ctrl+5", "tab.5"), ("Ctrl+6", "tab.6"), ("Ctrl+7", "tab.7"), ("Ctrl+8", "tab.8")];

fn actions() -> impl Iterator<Item = &'static Action> {
    ACTIONS.iter().flat_map(|g| g.1)
}

const NAMES: &[(&str, VIRTUAL_KEY)] = &[
    ("Tab", VK_TAB), ("Esc", VK_ESCAPE), ("Enter", VK_RETURN), ("Space", VK_SPACE), ("Backspace", VK_BACK), ("Delete", VK_DELETE), ("Insert", VK_INSERT), ("Home", VK_HOME), ("End", VK_END),
    ("PageUp", VK_PRIOR), ("PageDown", VK_NEXT), ("Left", VK_LEFT), ("Right", VK_RIGHT), ("Up", VK_UP), ("Down", VK_DOWN), ("Plus", VK_OEM_PLUS), ("Minus", VK_OEM_MINUS), ("Comma", VK_OEM_COMMA),
    ("Period", VK_OEM_PERIOD), ("NumPlus", VK_ADD), ("NumMinus", VK_SUBTRACT), ("NumTimes", VK_MULTIPLY), ("NumDivide", VK_DIVIDE), ("Key1", VK_OEM_1), ("Key2", VK_OEM_2), ("Key3", VK_OEM_3), ("Key4", VK_OEM_4),
    ("Key5", VK_OEM_5), ("Key6", VK_OEM_6), ("Key7", VK_OEM_7),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Combo {
    vk: u16,
    ctrl: bool,
    shift: bool,
    alt: bool,
}

impl Combo {
    fn name(&self) -> Option<String> {
        let key = match self.vk {
            0x30..=0x39 | 0x41..=0x5a => char::from(self.vk as u8).to_string(),
            0x60..=0x69 => format!("Num{}", self.vk - 0x60),
            0x70..=0x87 => format!("F{}", self.vk - 0x6f),
            v => NAMES.iter().find(|n| n.1.0 == v)?.0.into(),
        };
        Some([(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &key)
    }

    fn parse(text: &str) -> Option<Combo> {
        let mut c = Combo { vk: 0, ctrl: false, shift: false, alt: false };
        let mut parts = text.split('+').peekable();
        while let Some(p) = parts.next() {
            match p {
                "Ctrl" => c.ctrl = true,
                "Shift" => c.shift = true,
                "Alt" => c.alt = true,
                key if parts.peek().is_none() => {
                    let one = key.as_bytes();
                    let after = |lead: &str| key.strip_prefix(lead).and_then(|n| n.parse::<u16>().ok());
                    c.vk = match (one, after("F"), after("Num"), NAMES.iter().find(|n| n.0 == key)) {
                        ([b @ (b'0'..=b'9' | b'A'..=b'Z')], ..) => u16::from(*b),
                        (_, Some(n @ 1..=24), ..) => 0x6f + n,
                        (_, _, Some(n @ 0..=9), _) => 0x60 + n,
                        (.., Some(n)) => n.1.0,
                        _ => return None,
                    };
                }
                _ => return None,
            }
        }
        (c.vk != 0).then_some(c)
    }

    /// Whether it may be a shortcut: it must not get in the way of typing or of keys that every page needs.
    fn usable(&self) -> bool {
        let f = (0x70..=0x87).contains(&self.vk);
        let typing = !self.ctrl && !self.alt && !f && !(self.shift && self.vk == VK_ESCAPE.0);
        // AltGr arrives as Ctrl+Alt and types characters on many layouts.
        let alt_gr = self.ctrl && self.alt;
        let system = self.alt && [VK_F4.0, VK_TAB.0, VK_SPACE.0, VK_ESCAPE.0].contains(&self.vk) || self.ctrl && self.vk == VK_ESCAPE.0;
        // Copy, cut, paste, undo, select all.
        let editing = self.ctrl && !self.shift && [VK_C.0, VK_X.0, VK_V.0, VK_Z.0, VK_Y.0, VK_A.0].contains(&self.vk);
        !typing && !alt_gr && !system && !editing
    }
}

/// What each key does with the user's changes taken into account.
#[derive(Default)]
pub struct Keys {
    /// The command, and whether a page's engine knows it by itself.
    map: HashMap<Combo, (&'static str, bool)>,
    /// Keys the engine would act on although the user has taken them away from that.
    freed: HashSet<Combo>,
}

pub type Own = BTreeMap<String, Vec<String>>;

impl Keys {
    pub fn new(own: &Own) -> Self {
        let mut k = Keys::default();
        for (cmd, .., ) in actions() {
            for c in own.get(*cmd).into_iter().flatten().filter_map(|t| Combo::parse(t)) {
                k.map.entry(c).or_insert((cmd, false));
            }
        }
        for (cmd, _, keys, engine) in actions() {
            for c in keys.iter().filter_map(|t| Combo::parse(t)) {
                if !own.contains_key(*cmd) {
                    k.map.entry(c).or_insert((cmd, *engine));
                } else if *engine && !k.map.contains_key(&c) {
                    k.freed.insert(c);
                }
            }
        }
        for (key, cmd) in FIXED {
            if let Some(c) = Combo::parse(key) {
                k.map.entry(c).or_insert((cmd, false));
            }
        }
        k.freed.retain(|c| !k.map.contains_key(c));
        k
    }

    /// The command for a key, or None to leave it to the page. `in_page` is false for the
    /// toolbar, where the engine's own shortcuts are off and have to be forwarded.
    fn command(&self, c: Combo, in_page: bool) -> Option<&'static str> {
        self.map.get(&c).filter(|(_, engine)| !(*engine && in_page)).map(|m| m.0)
    }
}

/// Takes out of the user's shortcuts whatever makes no sense, and gives each key to one command only.
pub fn fix(own: &mut Own) {
    let mut seen = HashSet::new();
    own.retain(|cmd, keys| {
        keys.retain(|k| Combo::parse(k).is_some_and(|c| c.usable() && seen.insert(c)));
        keys.truncate(4);
        actions().any(|a| a.0 == cmd)
    });
}

/// The main key of every command, for menus and tips.
pub fn labels(own: &Own) -> Value {
    let k = Keys::new(own);
    actions()
        .filter_map(|(cmd, _, keys, _)| {
            let all: Vec<String> = own.get(*cmd).cloned().unwrap_or_else(|| keys.iter().map(|k| k.to_string()).collect());
            // One that was given to something else no longer counts.
            all.into_iter().find(|t| Combo::parse(t).and_then(|c| k.map.get(&c)).is_some_and(|m| m.0 == *cmd)).map(|t| (cmd.to_string(), json!(t)))
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// Everything Settings shows about shortcuts.
pub fn list() -> Value {
    ACTIONS.iter().map(|(name, all)| json!({"name": name, "keys": all.iter().map(|(cmd, text, keys, _)| json!({"cmd": cmd, "name": text, "keys": keys})).collect::<Vec<_>>()})).collect()
}

fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(i32::from(k.0)) < 0 }
}

/// `win` finds the window the keys are meant for.
pub fn handler(win: impl Fn() -> Option<Rc<Window>> + 'static, in_page: bool) -> ICoreWebView2AcceleratorKeyPressedEventHandler {
    AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let (Some(args), Some(win)) = (args, win()) else { return Ok(()) };
        unsafe {
            let kind: COREWEBVIEW2_KEY_EVENT_KIND = get(|p| args.KeyEventKind(p));
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                return Ok(());
            }
            let vk: u32 = get(|p| args.VirtualKey(p));
            let c = Combo { vk: vk as u16, ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU) };
            let a = app();
            // Settings is waiting for the keys of a new shortcut.
            if in_page && a.recording.get() != 0 && a.recording.get() == win.active.get() {
                let plain = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| k.0 == c.vk) || !(c.ctrl || c.alt || (0x70..=0x87).contains(&c.vk) || c.shift && c.vk == VK_ESCAPE.0);
                if !plain {
                    args.SetHandled(true)?;
                    if let Some(t) = win.active_tab() {
                        let used = a.keys.borrow().map.get(&c).and_then(|m| actions().find(|x| x.0 == m.0)).map(|x| json!({"cmd": x.0, "name": x.1}));
                        t.send(&json!({"type": "key", "key": c.name(), "ok": c.name().is_some() && c.usable(), "used": used}));
                    }
                }
                return Ok(());
            }
            if c.vk == VK_ESCAPE.0 && win.full_by.get() != 0 {
                // Not taken from the engine, which has to leave full screen as well. The page cannot stop this.
                let win = win.clone();
                defer(move || win.end_page_fullscreen());
                return Ok(());
            }
            let keys = a.keys.borrow();
            if let Some(cmd) = keys.command(c, in_page) {
                args.SetHandled(true)?;
                let status: COREWEBVIEW2_PHYSICAL_KEY_STATUS = get(|p| args.PhysicalKeyStatus(p));
                let repeats = ["tab.next", "tab.prev", "tab.louder", "tab.quieter"].contains(&cmd) || cmd.starts_with("zoom.");
                if repeats || !status.WasKeyDown.as_bool() {
                    let win: Rc<Window> = win;
                    defer(move || win.command(cmd));
                }
            } else if in_page && keys.freed.contains(&c) {
                // The page may have the key, the engine may not.
                args.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()?.SetIsBrowserAcceleratorKeyEnabled(false)?;
            }
        }
        Ok(())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: &Keys, text: &str, in_page: bool) -> Option<&'static str> {
        k.command(Combo::parse(text).unwrap(), in_page)
    }
    fn own(list: &[(&str, &[&str])]) -> Own {
        list.iter().map(|(c, k)| (c.to_string(), k.iter().map(|k| k.to_string()).collect())).collect()
    }

    #[test]
    fn page_keeps_its_own_shortcuts() {
        let k = Keys::new(&Own::new());
        assert_eq!(key(&k, "Ctrl+T", true), Some("tab.new"));
        assert_eq!(key(&k, "Ctrl+F", true), None);
        assert_eq!(key(&k, "Ctrl+F", false), Some("page.find"));
        assert_eq!(key(&k, "T", true), None);
        assert_eq!(key(&k, "Ctrl+Alt+L", true), None);
        assert_eq!(key(&k, "Ctrl+3", true), Some("tab.3"));
    }

    #[test]
    fn names_and_keys_match() {
        for a in actions() {
            for t in a.2 {
                let c = Combo::parse(t).unwrap_or_else(|| panic!("{t}"));
                assert_eq!(c.name().as_deref(), Some(*t));
                assert!(c.usable(), "{t}");
            }
        }
        assert!(["", "Ctrl", "Ctrl+", "Ctrl+Foo", "F25", "Strg+T", "Num10", "T+Ctrl"].iter().all(|t| Combo::parse(t).is_none()));
    }

    #[test]
    fn no_default_is_given_twice() {
        let mut seen = HashSet::new();
        for t in actions().flat_map(|a| a.2.iter()) {
            assert!(seen.insert(t), "{t}");
        }
    }

    #[test]
    fn the_users_shortcuts_come_first() {
        let mut o = own(&[("tab.new", &["Ctrl+F"]), ("page.find", &["F3", "Ctrl+C", "T"]), ("page.print", &[]), ("nonsense", &["F2"]), ("win.new", &["F3"])]);
        fix(&mut o);
        assert_eq!(o, own(&[("tab.new", &["Ctrl+F"]), ("page.find", &["F3"]), ("page.print", &[]), ("win.new", &[])]));
        let k = Keys::new(&o);
        assert_eq!((key(&k, "Ctrl+F", true), key(&k, "Ctrl+T", true), key(&k, "F3", true)), (Some("tab.new"), None, Some("page.find")));
        assert!(k.freed.contains(&Combo::parse("Ctrl+P").unwrap()) && !k.freed.contains(&Combo::parse("Ctrl+F").unwrap()));
        let l = labels(&o);
        assert_eq!((l["tab.new"].as_str(), l["page.find"].as_str(), l["page.print"].as_str(), l["tab.close"].as_str()), (Some("Ctrl+F"), Some("F3"), None, Some("Ctrl+W")));
    }
}
