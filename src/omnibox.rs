//! Turns whatever was typed in the address bar into a URL.

use url::Url;

/// Id, name, search address, and where the engine answers with ideas for unfinished text.
pub const ENGINES: &[(&str, &str, &str, &str)] = &[
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s", "https://duckduckgo.com/ac/?q=%s&type=list"),
    ("google", "Google", "https://www.google.com/search?q=%s", "https://suggestqueries.google.com/complete/search?client=firefox&q=%s"),
    ("bing", "Bing", "https://www.bing.com/search?q=%s", "https://api.bing.com/osjson.aspx?query=%s"),
    ("brave", "Brave Search", "https://search.brave.com/search?q=%s", "https://search.brave.com/api/suggest?q=%s"),
    ("startpage", "Startpage", "https://www.startpage.com/sp/search?query=%s", "https://www.startpage.com/osuggestions?q=%s"),
];

/// Schemes that open as typed. `javascript:` is left out on purpose: pasting one is a common scam.
const OPENABLE: &[&str] = &[
    "http", "https", "file", "oxide", "about", "chrome-extension", "blob", "data", "ftp", "mailto",
];

#[derive(Debug, PartialEq, Clone)]
pub enum Target {
    Url(String),
    /// A bare host we upgraded to https; `http://` is worth trying if it cannot connect.
    Upgraded(String),
    Search(String),
}

impl Target {
    pub fn url(&self) -> &str {
        match self {
            Target::Url(u) | Target::Upgraded(u) | Target::Search(u) => u,
        }
    }
}

pub fn search_url(template: &str, query: &str) -> String {
    let q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    template.replace("%s", &q)
}

pub fn resolve(input: &str, search_template: &str) -> Option<Target> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    let search = || Some(Target::Search(search_url(search_template, text)));

    // C:\path\file.html
    let b = text.as_bytes();
    if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        return Url::from_file_path(text).ok().map(|u| Target::Url(u.into()));
    }

    if let Some((scheme, rest)) = text.split_once(':') {
        let s = scheme.to_ascii_lowercase();
        if OPENABLE.contains(&s.as_str()) && !rest.is_empty() {
            return match Url::parse(text) {
                Ok(u) => Some(Target::Url(u.into())),
                Err(_) => search(),
            };
        }
    }

    if text.contains(char::is_whitespace) {
        return search();
    }

    let host_port = text.split(['/', '?', '#']).next().unwrap_or("");
    let (host, port) = split_port(host_port);
    if port == Some(None) {
        return search(); // "foo:bar" is not a host and port
    }
    let local = host.eq_ignore_ascii_case("localhost")
        || host.to_ascii_lowercase().ends_with(".localhost")
        || host.starts_with('[')
        || host.parse::<std::net::Ipv4Addr>().is_ok();
    if local {
        return match Url::parse(&format!("http://{text}")) {
            Ok(u) => Some(Target::Url(u.into())),
            Err(_) => search(),
        };
    }
    let dotted = looks_like_domain(host);
    if dotted || (port.is_some() && !host.is_empty()) || (text.ends_with('/') && !host.is_empty()) {
        if let Ok(u) = Url::parse(&format!("https://{text}")) {
            return Some(Target::Upgraded(u.into()));
        }
    }
    search()
}

/// `None` = no port, `Some(None)` = something after the colon that is not a port.
fn split_port(s: &str) -> (&str, Option<Option<u16>>) {
    if s.starts_with('[') {
        return (s, None);
    }
    match s.rsplit_once(':') {
        Some((h, p)) => (h, Some(p.parse().ok())),
        None => (s, None),
    }
}

fn looks_like_domain(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|l| l.is_empty() || l.len() > 63) {
        return false;
    }
    let ok = |l: &&str| l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    let tld = labels[labels.len() - 1];
    // "3.14" and "v1.2" are searches; "example.com" and "xn--p1ai" endings are sites.
    labels.iter().all(ok) && tld.chars().count() >= 2 && !tld.chars().any(|c| c.is_ascii_digit() && !tld.starts_with("xn--"))
}

const TRACKING: &[&str] = &[
    "fbclid", "gclid", "gclsrc", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid",
    "igshid", "igsh", "mc_eid", "mc_cid", "mkt_tok", "oly_anon_id", "oly_enc_id", "vero_id", "_hsenc",
    "_hsmi", "__hssc", "__hstc", "__hsfp", "hsctatracking", "wickedid", "rb_clickid", "s_cid",
    "ml_subscriber", "ml_subscriber_hash", "_openstat", "srsltid",
];

/// Removes known tracking parameters. `None` when there is nothing to remove.
pub fn strip_tracking(url: &str) -> Option<String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) || !url.contains('?') {
        return None;
    }
    let mut u = Url::parse(url).ok()?;
    let query = u.query()?.to_string();
    // Work on the raw text so untouched parameters keep their exact encoding.
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| {
            let k = kv.split('=').next().unwrap_or("").to_ascii_lowercase();
            !(k.starts_with("utm_") || TRACKING.contains(&k.as_str()))
        })
        .collect();
    let new = kept.join("&");
    if new == query {
        return None;
    }
    u.set_query(if new.is_empty() { None } else { Some(&new) });
    Some(u.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: &str = "https://s.test/?q=%s";

    fn go(s: &str) -> Target {
        resolve(s, T).unwrap()
    }

    #[test]
    fn hosts_are_upgraded_to_https() {
        assert_eq!(go("example.com"), Target::Upgraded("https://example.com/".into()));
        assert_eq!(go(" example.com/a b".trim_end_matches(" b")), Target::Upgraded("https://example.com/a".into()));
        assert_eq!(go("example.com:8443/x"), Target::Upgraded("https://example.com:8443/x".into()));
        assert_eq!(go("nas:5000"), Target::Upgraded("https://nas:5000/".into()));
        assert_eq!(go("router/"), Target::Upgraded("https://router/".into()));
    }

    #[test]
    fn local_addresses_stay_http() {
        assert_eq!(go("localhost:3000"), Target::Url("http://localhost:3000/".into()));
        assert_eq!(go("192.168.1.1"), Target::Url("http://192.168.1.1/".into()));
        assert_eq!(go("[::1]:80/x"), Target::Url("http://[::1]/x".into()));
    }

    #[test]
    fn searches() {
        assert_eq!(go("rust lang"), Target::Search("https://s.test/?q=rust+lang".into()));
        assert_eq!(go("weather"), Target::Search("https://s.test/?q=weather".into()));
        assert_eq!(go("3.14"), Target::Search("https://s.test/?q=3.14".into()));
        assert_eq!(go("a&b=c d"), Target::Search("https://s.test/?q=a%26b%3Dc+d".into()));
        assert_eq!(go("std::vec"), Target::Search("https://s.test/?q=std%3A%3Avec".into()));
        assert!(resolve("   ", T).is_none());
    }

    #[test]
    fn script_urls_never_run() {
        assert!(matches!(go("javascript:alert(1)"), Target::Search(_)));
        assert!(matches!(go("JavaScript:alert(1)"), Target::Search(_)));
    }

    #[test]
    fn explicit_schemes_and_paths() {
        assert_eq!(go("http://example.com"), Target::Url("http://example.com/".into()));
        assert_eq!(go("oxide://settings"), Target::Url("oxide://settings".into()));
        assert!(go(r"C:\a\b.html").url().starts_with("file:///C:/a/b.html"));
    }

    #[test]
    fn tracking_parameters() {
        assert_eq!(strip_tracking("https://a.com/?utm_source=x&id=5&fbclid=1").as_deref(), Some("https://a.com/?id=5"));
        assert_eq!(strip_tracking("https://a.com/p?gclid=1#top").as_deref(), Some("https://a.com/p#top"));
        assert_eq!(strip_tracking("https://a.com/?q=a%20b+c"), None);
        assert_eq!(strip_tracking("https://a.com/?q=a%20b&utm_id=1").as_deref(), Some("https://a.com/?q=a%20b"));
    }
}
