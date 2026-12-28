//! How the browser looks: turns the appearance settings into the style sheet its own pages load as
//! `/look.css`. All colour arithmetic lives here, so a theme can never leave text hard to read.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write;

use crate::store::Settings;

pub type Rgb = [u8; 3];

/// Id, name, tint for the greys, and accent. No tint keeps the plain iron greys.
const PALETTES: &[(&str, &str, Option<&str>, &str)] = &[
    ("iron", "Iron", None, "#b0451a"),
    ("ocean", "Ocean", Some("#1c6fd1"), "#1f6feb"),
    ("forest", "Forest", Some("#1f7a45"), "#1f7a45"),
    ("plum", "Plum", Some("#8a3fb5"), "#8a3fb5"),
    ("rose", "Rose", Some("#c8325f"), "#c8325f"),
    ("sand", "Sand", Some("#b9822e"), "#9a6412"),
    ("teal", "Teal", Some("#0f7f86"), "#0f7f86"),
    ("black", "Black", None, "#b0451a"),
];

pub const ACCENTS: &[(&str, &str)] = &[
    ("Rust", "#b0451a"), ("Red", "#d13438"), ("Orange", "#c25a00"), ("Gold", "#9a6b00"), ("Green", "#23804a"), ("Teal", "#0f7f7f"),
    ("Blue", "#1f6feb"), ("Indigo", "#5457d6"), ("Purple", "#8a45c9"), ("Pink", "#c4337a"), ("Graphite", "#5b6470"),
];

/// Colours of a Chrome Web Store theme, by the names its manifest uses.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct StoreTheme {
    pub name: String,
    pub colors: BTreeMap<String, Rgb>,
}

struct Scheme {
    strip: Rgb,
    surface: Rgb,
    raised: Rgb,
    field: Rgb,
    line: Rgb,
    text: Rgb,
    muted: Rgb,
    strip_text: Rgb,
    accent: Rgb,
    accent_text: Rgb,
    /// The soft accent is a little stronger on dark.
    soft: bool,
    good: Rgb,
    bad: Rgb,
}

pub fn parse(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}
fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn rgb(s: &str) -> Rgb {
    parse(s).unwrap_or_default()
}
/// `t` = 0 gives `a`, 1 gives `b`.
fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (f64::from(a[i]) * (1.0 - t) + f64::from(b[i]) * t).round() as u8)
}
fn light(c: Rgb) -> f64 {
    let f = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
/// Contrast as WCAG 2 defines it, from 1 to 21.
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Moves `c` towards `to` until it reads well on every background, each with the contrast it needs.
fn fit(c: Rgb, to: Rgb, on: &[(Rgb, f64)]) -> Rgb {
    (0..=25).map(|i| mix(c, to, f64::from(i) * 0.04)).find(|c| on.iter().all(|(b, n)| contrast(*c, *b) >= *n)).unwrap_or(to)
}

const WHITE: Rgb = [255; 3];
const BLACK: Rgb = [0; 3];
/// Dark text for bright accents.
const INK: Rgb = [0x14, 0x16, 0x1a];

impl Scheme {
    /// Makes accent and quiet text readable on the surfaces chosen so far.
    fn finish(mut self, seed: Rgb, dark: bool) -> Self {
        let far = if dark { WHITE } else { BLACK };
        let seed = if dark {
            // Keep it vivid on dark: brighten to full strength before mixing in white.
            let top = f64::from(*seed.iter().max().unwrap_or(&1)).max(1.0);
            seed.map(|v| (f64::from(v) * 255.0 / top).round() as u8)
        } else {
            seed
        };
        let soft = |c: Rgb| mix(self.surface, c, if dark { 0.15 } else { 0.10 });
        self.accent = (0..=25).map(|i| mix(seed, far, f64::from(i) * 0.04))
            .find(|c| [self.surface, self.raised, self.field, soft(*c)].iter().all(|b| contrast(*c, *b) >= 4.5) && contrast(*c, self.strip) >= 3.0)
            .unwrap_or(far);
        self.accent_text = if contrast(WHITE, self.accent) > contrast(INK, self.accent) { WHITE } else { INK };
        self.muted = fit(self.muted, self.text, &[(self.surface, 4.5), (self.raised, 4.5), (self.field, 4.5)]);
        let hovered = mix(self.strip, self.text, 0.07);
        self.strip_text = fit(mix(self.text, self.strip, if dark { 0.25 } else { 0.20 }), self.text, &[(self.strip, 4.5), (hovered, 4.5)]);
        self
    }

    fn new(tint: Option<Rgb>, black: bool, seed: Rgb, dark: bool) -> Self {
        let c = |light: &str, night: &str| rgb(if dark { night } else { light });
        let mut s = Scheme {
            strip: c("#d3d8dd", "#1a1c1f"), surface: c("#f7f8f9", "#26292d"), raised: c("#ffffff", "#2e3237"), field: c("#e8ebee", "#1b1d20"),
            line: c("#dce0e4", "#393e44"), text: c("#1d2125", "#eceef0"), muted: c("#59626b", "#a0a8b0"),
            strip_text: BLACK, accent: BLACK, accent_text: BLACK, soft: dark, good: c("#2c7a4b", "#6cc48d"), bad: c("#b3261e", "#ff8a80"),
        };
        if black && dark {
            (s.strip, s.surface, s.raised, s.field, s.line) = (BLACK, rgb("#0f1012"), rgb("#1a1c1f"), rgb("#050506"), rgb("#2a2d32"));
        }
        if let Some(t) = tint {
            let (a, b, r, f, l) = if dark { (0.16, 0.14, 0.14, 0.12, 0.18) } else { (0.20, 0.045, 0.0, 0.09, 0.12) };
            (s.strip, s.surface, s.raised, s.field, s.line) = (mix(s.strip, t, a), mix(s.surface, t, b), mix(s.raised, t, r), mix(s.field, t, f), mix(s.line, t, l));
        }
        s.finish(seed, dark)
    }

    /// A store theme has one look of its own, whatever Windows is set to.
    fn store(t: &StoreTheme, accent: Option<Rgb>) -> (Self, bool) {
        let get = |k: &str| t.colors.get(k).copied();
        let surface = get("toolbar").or(get("frame")).unwrap_or(rgb("#f7f8f9"));
        let dark = light(surface) < 0.18;
        let far = if dark { WHITE } else { BLACK };
        let strip = get("frame").unwrap_or(mix(surface, BLACK, 0.12));
        let raised = mix(surface, WHITE, if dark { 0.06 } else { 0.6 });
        let field = mix(surface, far, 0.07);
        let text = fit(get("tab_text").or(get("toolbar_text")).or(get("bookmark_text")).unwrap_or(far), far, &[(surface, 7.0), (raised, 7.0), (field, 6.0)]);
        let on_strip = if light(strip) < 0.18 { WHITE } else { BLACK };
        let seed = accent.or(get("ntp_link")).or(get("toolbar_button_icon")).unwrap_or(strip);
        let mut s = Scheme {
            strip, surface, raised, field, line: mix(surface, text, 0.14), text, muted: mix(text, surface, 0.35),
            strip_text: BLACK, accent: BLACK, accent_text: BLACK, soft: dark,
            good: if dark { rgb("#6cc48d") } else { rgb("#2c7a4b") }, bad: if dark { rgb("#ff8a80") } else { rgb("#b3261e") },
        }.finish(seed, dark);
        s.strip_text = fit(get("tab_background_text").unwrap_or(on_strip), on_strip, &[(strip, 4.5)]);
        (s, dark)
    }

    fn css(&self) -> String {
        let mut o = String::new();
        for (k, c) in [("strip", self.strip), ("surface", self.surface), ("raised", self.raised), ("field", self.field), ("line", self.line), ("text", self.text),
            ("muted", self.muted), ("strip-text", self.strip_text), ("accent", self.accent), ("accent-text", self.accent_text), ("good", self.good), ("bad", self.bad)] {
            let _ = write!(o, "--{k}:{};", hex(c));
        }
        let _ = write!(o, "--accent-soft:{}{};", hex(self.accent), if self.soft { "26" } else { "1a" });
        o
    }
}

/// Light and dark, or the same twice for a store theme.
fn schemes(st: &Settings, palette: &str) -> [(Scheme, bool); 2] {
    let accent = parse(&st.accent);
    if let (Some(t), "store") = (&st.store_theme, palette) {
        return [Scheme::store(t, accent), Scheme::store(t, accent)];
    }
    let own = parse(palette);
    let p = PALETTES.iter().find(|p| p.0 == palette).unwrap_or(&PALETTES[0]);
    let tint = own.or(p.2.map(rgb));
    let seed = accent.or(own).unwrap_or(rgb(p.3));
    [false, true].map(|dark| (Scheme::new(tint, p.0 == "black", seed, dark), dark))
}

pub fn has_palette(id: &str) -> bool {
    id == "store" || parse(id).is_some() || PALETTES.iter().any(|p| p.0 == id)
}

/// Heights of the tab strip, the address row and the bookmarks bar in CSS pixels.
pub fn rows(st: &Settings) -> (f64, f64, f64) {
    let (strip, bar, marks) = tab_rows(st);
    (if st.tabs_place == "side" { 0.0 } else { strip }, bar, marks)
}
fn tab_rows(st: &Settings) -> (f64, f64, f64) {
    match st.density.as_str() {
        "compact" => (34.0, 38.0, 28.0),
        "roomy" => (46.0, 52.0, 38.0),
        _ => (40.0, 44.0, 32.0),
    }
}

/// How long animations take, as a factor. 0 is off.
pub fn pace(st: &Settings) -> f64 {
    match st.motion.as_str() {
        "off" => 0.0,
        "quick" => 0.6,
        "relaxed" => 1.6,
        _ => 1.0,
    }
}

/// The style sheet for a page of the browser; `host` is the page's name.
pub fn css(st: &Settings, host: &str) -> String {
    let mut o = String::new();
    let [(day, dark), (night, _)] = schemes(st, &st.palette);
    let _ = writeln!(o, ":root{{{}}}", day.css());
    if st.palette == "store" && st.store_theme.is_some() {
        let _ = writeln!(o, ":root:not(.private){{color-scheme:{}}}", if dark { "dark" } else { "light" });
    }
    let _ = writeln!(o, "@media (prefers-color-scheme:dark){{:root{{{}}}}}", night.css());

    let (strip, bar, marks) = tab_rows(st);
    let (tool, field, row) = match st.density.as_str() {
        "compact" => (28, 30, 28),
        "roomy" => (36, 40, 38),
        _ => (32, 34, 32),
    };
    let (radius, tab, below) = match st.tab_shape.as_str() {
        "pill" => ("8px", strip - 9.0, 4),
        "square" => ("0", strip - 5.0, 0),
        _ => ("8px 8px 0 0", strip - 5.0, 0),
    };
    let _ = writeln!(o, ":root{{--strip-h:{strip}px;--bar-h:{bar}px;--marks-h:{marks}px;--tool:{tool}px;--address-h:{field}px;--row-h:{row}px;\
        --tab-w:{}px;--tab-r:{radius};--tab-h:{tab}px;--tab-max:{}px;--tab-mb:{below}px;--side-w:{}px;--pace:{}}}", st.tab_width, if below == 0 { strip } else { tab }, crate::deck::side_width(st), pace(st));
    if st.motion == "auto" {
        o += "@media (prefers-reduced-motion:reduce){:root{--pace:0}}\n";
    }
    if host == "newtab" || host.is_empty() {
        o += &new_tab(st);
    }
    // Own styles never apply to Settings, so a mistake can always be undone there.
    if host != "settings" && !st.ui_css.is_empty() {
        o += &st.ui_css;
    }
    o
}

/// The new tab page's background, with text that stays readable on it.
fn new_tab(st: &Settings) -> String {
    let text_on = |colors: &[Rgb]| {
        let worst = |t: Rgb| colors.iter().map(|c| contrast(t, *c)).fold(21.0, f64::min);
        if worst(WHITE) >= worst(INK) { WHITE } else { INK }
    };
    let (bg, text) = match st.ntp_bg.as_str() {
        "color" => {
            let c = rgb(&st.ntp_color);
            (hex(c), text_on(&[c]))
        }
        "gradient" => {
            let (a, b) = (rgb(&st.ntp_color), rgb(&st.ntp_color2));
            let t = text_on(&[a, mix(a, b, 0.5), b]);
            let far = if t == WHITE { BLACK } else { WHITE };
            let ok = |c: Rgb| fit(c, far, &[(t, 4.5)]);
            (format!("linear-gradient(160deg,{},{})", hex(ok(a)), hex(ok(b))), t)
        }
        "picture" if st.ntp_picture > 0 => {
            let dim = f64::from(st.ntp_dim) / 100.0;
            (format!("linear-gradient(rgb(0 0 0/{dim}),rgb(0 0 0/{dim})),url(/background?{}) center/cover", st.ntp_picture), WHITE)
        }
        _ => return String::new(),
    };
    format!(":root:not(.private) .new{{background:{bg};--on:{};--panel:color-mix(in srgb,var(--surface) 82%,transparent)}}\n", hex(text))
}

/// What the Settings page needs to draw its choices.
pub fn choices(st: &Settings) -> Value {
    let card = |id: &str, name: &str| {
        let [a, b] = schemes(st, id).map(|(s, _)| json!([hex(s.strip), hex(s.surface), hex(s.field), hex(s.text), hex(s.accent)]));
        json!({"id": id, "name": name, "light": a, "dark": b})
    };
    let plain = Settings { accent: String::new(), ..st.clone() };
    let mut palettes: Vec<Value> = PALETTES.iter().map(|p| {
        let [a, b] = schemes(&plain, p.0).map(|(s, _)| json!([hex(s.strip), hex(s.surface), hex(s.field), hex(s.text), hex(s.accent)]));
        json!({"id": p.0, "name": p.1, "light": a, "dark": b})
    }).collect();
    if let Some(t) = &st.store_theme {
        palettes.push(card("store", &t.name));
    }
    let used = schemes(st, &st.palette).map(|(s, _)| hex(s.accent));
    json!({"palettes": palettes, "accents": ACCENTS.iter().map(|(n, c)| json!({"name": n, "color": c})).collect::<Vec<_>>(), "used": used, "onNewTab": on_new_tab(st)})
}

/// The main colours of a store theme, for the question whether to use it.
pub fn preview(t: &StoreTheme) -> Value {
    let (s, _) = Scheme::store(t, None);
    json!({"strip": hex(s.strip), "surface": hex(s.surface), "field": hex(s.field), "text": hex(s.text), "accent": hex(s.accent)})
}

/// Text on the new tab page's background, for the small copy of it in Settings.
fn on_new_tab(st: &Settings) -> String {
    let css = new_tab(st);
    css.split_once("--on:").and_then(|c| c.1.split(';').next()).unwrap_or("").to_string()
}

/// Reads the colours out of a theme's manifest. Chrome skips anything that is not a colour, and so does this.
pub fn read_theme(name: &str, theme: &Value) -> StoreTheme {
    let colors = theme["colors"].as_object().into_iter().flatten().filter_map(|(k, v)| {
        let v = v.as_array().filter(|v| v.len() == 3 || v.len() == 4)?;
        let c: Vec<u8> = v[..3].iter().filter_map(|n| n.as_f64().filter(|n| (0.0..=255.0).contains(n)).map(|n| n as u8)).collect();
        Some((k.clone(), c.try_into().ok()?))
    }).collect();
    StoreTheme { name: name.chars().take(60).collect(), colors }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(s: &Scheme, what: &str) {
        for (n, b) in [("surface", s.surface), ("raised", s.raised), ("field", s.field)] {
            for (m, c) in [("accent", s.accent), ("muted", s.muted), ("text", s.text)] {
                assert!(contrast(c, b) >= 4.5, "{what}: {m} on {n} is {:.2}", contrast(c, b));
            }
        }
        assert!(contrast(s.strip_text, s.strip) >= 4.5, "{what}: tab titles");
        assert!(contrast(s.accent_text, s.accent) >= 4.5, "{what}: text on the accent");
        assert!(contrast(s.accent, s.strip) >= 3.0, "{what}: accent on the strip");
    }

    #[test]
    fn labels_of_tab_groups_are_readable() {
        let [bar, menu] = [include_str!("../ui/chrome.css"), include_str!("../ui/overlay.css")];
        for name in crate::deck::COLORS {
            let from = |css: &str| css.split(&format!("[data-color={name}] {{ --g: ")).nth(1).map(|t| t[..7].to_string()).unwrap_or_default();
            let c = parse(&from(bar)).unwrap_or_else(|| panic!("{name}"));
            assert!(contrast(WHITE, c) >= 4.5, "{name}: {:.2}", contrast(WHITE, c));
            assert_eq!(from(bar), from(menu));
        }
    }

    #[test]
    fn every_colour_choice_stays_readable() {
        let steps = [0u8, 51, 102, 153, 204, 255];
        for p in PALETTES {
            for r in steps { for g in steps { for b in steps {
                let st = Settings { palette: p.0.into(), accent: hex([r, g, b]), ..Default::default() };
                for (s, dark) in &schemes(&st, p.0) {
                    check(s, &format!("{} {} dark={dark}", p.0, st.accent));
                }
            }}}
        }
        // Any tint of the user's own.
        for r in steps { for g in steps { for b in steps {
            let id = hex([r, g, b]);
            for (s, dark) in &schemes(&Settings::default(), &id) {
                check(s, &format!("own {id} dark={dark}"));
            }
        }}}
    }

    #[test]
    fn store_themes_are_readable_too() {
        // The second is unreadable as shipped: grey on grey.
        for colors in [json!({"frame": [20, 30, 60], "toolbar": [240, 240, 250], "tab_text": [0, 0, 0]}), json!({"frame": [90, 90, 90], "toolbar": [120, 120, 120], "tab_text": [125, 125, 125]}),
            json!({"toolbar": [10, 10, 10], "junk": "red", "ntp_link": [1, 2]}), json!({})] {
            let t = read_theme("Night", &json!({"colors": colors}));
            let (s, _) = Scheme::store(&t, None);
            assert!(contrast(s.text, s.surface) >= 4.5 && contrast(s.strip_text, s.strip) >= 4.5 && contrast(s.muted, s.surface) >= 4.0, "{colors}");
        }
    }

    #[test]
    fn own_styles_leave_settings_alone() {
        let st = Settings { ui_css: ".tab{color:red}".into(), ..Default::default() };
        assert!(css(&st, "chrome").contains(".tab{color:red}"));
        assert!(!css(&st, "settings").contains(".tab{color:red}"));
    }
}
