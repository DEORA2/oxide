use std::time::Duration;
use webview2_com::take_pwstr;
use windows::core::{BOOL, HSTRING, PWSTR, Result};

pub fn h(s: impl AsRef<str>) -> HSTRING {
    HSTRING::from(s.as_ref())
}

/// Reads a string property; WebView2 getters fill an out pointer that we then own.
pub fn get_str(f: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut p = PWSTR::null();
    match f(&mut p) {
        Ok(()) => take_pwstr(p),
        Err(_) => String::new(),
    }
}

pub fn get_bool(f: impl FnOnce(*mut BOOL) -> Result<()>) -> bool {
    let mut b = BOOL(0);
    f(&mut b).is_ok() && b.as_bool()
}

pub fn get<T: Default>(f: impl FnOnce(*mut T) -> Result<()>) -> T {
    let mut v = T::default();
    let _ = f(&mut v);
    v
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The part of a host name one owner controls: `www.bbc.co.uk` gives `bbc.co.uk`. `ui/clicks.js` has the same rule.
pub fn site_of(host: &str) -> &str {
    let dots: Vec<usize> = host.match_indices('.').map(|(i, _)| i).collect();
    if dots.len() < 2 || host.contains(':') || host.bytes().all(|b| b == b'.' || b.is_ascii_digit()) {
        return host;
    }
    let n = dots.len();
    let (top, second) = (&host[dots[n - 1] + 1..], &host[dots[n - 2] + 1..dots[n - 1]]);
    let shared = top.len() == 2 && ["co", "com", "net", "org", "gov", "gob", "edu", "ac", "or", "ne", "go", "nom"].contains(&second);
    match (shared, n) {
        (false, _) => &host[dots[n - 2] + 1..],
        (true, 2) => host,
        (true, _) => &host[dots[n - 3] + 1..],
    }
}

pub fn same_site(a: &str, b: &str) -> bool {
    site_of(&host_of(a)) == site_of(&host_of(b))
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn host_of(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// Text without the invisible characters that turn the direction of writing, which make `exe.pdf` out of `fdp.exe`.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')).collect()
}

pub fn is_web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// A plain-http address on this computer, which only the tests use.
pub fn is_loopback(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "http" && u.host_str() == Some("127.0.0.1") && u.port().is_some() && u.username().is_empty() && u.password().is_none())
}

/// Whether a key or a button was pressed, or the mouse moved, within the last second. In any program.
pub fn just_pressed() -> bool {
    use windows::Win32::{System::SystemInformation::GetTickCount, UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO}};
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut last).as_bool() && GetTickCount().wrapping_sub(last.dwTime) < 1000 }
}

pub fn no_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// Blocking HTTPS GET for worker threads. Uses the Windows TLS stack and certificate store.
pub fn fetch(url: &str, limit: u64) -> std::result::Result<Vec<u8>, String> {
    fetch_within(url, limit, 120)
}
pub fn fetch_within(url: &str, limit: u64, secs: u64) -> std::result::Result<Vec<u8>, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(!is_loopback(url))
        .timeout_global(Some(Duration::from_secs(secs)))
        .user_agent("OxideBrowser")
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    r.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| format!("Download failed: {e}"))
}
