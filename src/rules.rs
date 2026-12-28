//! What pages may do to the browser and to the computer around it. Plain decisions, without the engine, so they can be tested.

use std::net::Ipv4Addr;
use url::Url;

use crate::util::is_web;

/// An address without a user name and password, which can be written to look like another site's name.
pub fn without_login(url: &str) -> String {
    if is_web(url) && url.contains('@') {
        if let Ok(mut u) = Url::parse(url) {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            return u.into();
        }
    }
    url.into()
}

/// The part of a host that one owner registered, by the public list of endings: what the address bar stresses.
pub fn owner_part(host: &str) -> &str {
    if host.contains(':') || host.parse::<Ipv4Addr>().is_ok() {
        return host;
    }
    psl::domain_str(host).unwrap_or(host)
}

// ---- the browser's own pages

/// The pages of the browser that its own pages may link to. The rest open only when Oxide itself wants them.
const LINKED: &[&str] = &["newtab", "settings", "history", "bookmarks", "downloads", "extensions"];
pub fn linked_page(url: &str) -> bool {
    url == "oxide://settings/licenses.txt" || Url::parse(url).is_ok_and(|u| u.scheme() == "oxide" && u.host_str().is_some_and(|h| LINKED.contains(&h)) && matches!(u.path(), "" | "/") && u.query().is_none() && u.port().is_none() && u.username().is_empty())
}

/// What each page of the browser may ask for. Should a mistake ever let foreign script into one of them, it gets no
/// further than what that page does anyway.
pub fn page_may(page: &str, cmd: &str) -> bool {
    let own: &[&str] = match page {
        "newtab" => &["newtab", "go", "open", "info", "settings.set"],
        "history" => &["open", "history.list", "history.forget", "import.sources", "import.run"],
        "bookmarks" => &["open", "bookmarks.list", "bookmarks.import", "bookmark.save", "bookmark.edit", "bookmark.remove", "bookmark.move", "import.sources", "import.run"],
        "downloads" => &["open", "downloads.list", "downloads.act", "downloads.folder"],
        "extensions" => &["open", "info", "ext.list", "ext.enable", "ext.remove", "ext.update", "ext.updateAll", "ext.options", "ext.folder"],
        "settings" => &["open", "info", "settings.get", "settings.set", "settings.import", "ntp.picture", "clear", "default.get", "default.set", "default.undo", "downloads.folder", "perms.list", "perms.forget",
            "shield.update", "update.check", "update.restart", "keys.list", "keys.record", "import.sources", "import.run", "signins.sources", "signins.start", "signins.state", "signins.stop", "signins.folder", "signins.copy"],
        "reader" => &["read.get", "read.leave", "settings.set"],
        "crash" => &["crash.get", "crash.reload"],
        _ => &[],
    };
    own.contains(&cmd)
}
/// Settings that a page other than Settings may change.
pub fn page_may_set(page: &str, key: &str) -> bool {
    match page {
        "settings" => key != "download_dir", // only through the dialog of Windows, which the page cannot answer
        "newtab" => key == "pins" || key.starts_with("ntp_"),
        "reader" => key.starts_with("read_"),
        _ => false,
    }
}

// ---- files

/// Whether a `file:` address leads to another computer. Asking for one sends a proof of the Windows password there.
/// Only a drive letter and a path count as this computer.
pub fn remote_file(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return url.trim_start().get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) };
    if u.scheme() != "file" {
        return false;
    }
    let p = u.path().as_bytes();
    let drive = p.len() >= 3 && p[0] == b'/' && p[1].is_ascii_alphabetic() && p[2] == b':' && (p.len() == 3 || p[3] == b'/');
    !drive || u.host_str().is_some_and(|h| !h.is_empty())
}
/// Whether a file may open here only after a question. Websites cannot open files, but an extension can, and then read
/// them. A file that was dropped on the page looks the same to Oxide. Files may lead to other files.
pub fn ask_for_file(url: &str, page: &str) -> bool {
    let file = |u: &str| u.trim_start().get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    file(url) && !file(page)
}
/// Pages from the same file server may go on using it.
pub fn same_server(a: &str, b: &str) -> bool {
    let host = |u: &str| Url::parse(u).ok().filter(|u| u.scheme() == "file").and_then(|u| u.host_str().map(str::to_lowercase)).filter(|h| !h.is_empty());
    host(a).is_some() && host(a) == host(b)
}

// ---- other programs

/// Parts of Windows that answer to an address but that no website needs, and that have run foreign code before.
const NEVER: &[&str] = &[
    "ms-msdt", "search", "search-ms", "ms-officecmd", "ms-appinstaller", "ms-cxh", "ms-cxh-full", "ms-help", "ms-its", "its", "mk", "hcp", "shell", "file", "res", "ldap", "ldaps", "jar", "vbscript",
    "javascript", "ie.http", "ie.https", "ie.ftp", "windowsdefender", "ms-settings", "ms-search", "ms-quick-assist", "ms-virtualtouchpad", "ms-cmd", "cmd", "powershell", "telnet", "rlogin", "tn3270", "wsreset",
    "microsoft-edge", "microsoft-edge-holographic", "oxide", "read", "ms-gamingoverlay", "ms-gamebar", "ms-inputapp", "ms-screenclip", "ms-screensketch", "ms-perception-simulation", "ms-contact-support", "ms-wpc", "ms-unistore-email",
];
/// Whether a page may ask to start another program with this address. The engine still asks the user.
pub fn may_start_program(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else { return false };
    let scheme = scheme.trim().to_ascii_lowercase();
    if NEVER.contains(&scheme.as_str()) {
        return false;
    }
    // Office takes orders with addresses in them: "ofe|u|https://…", or the address alone. From a website each has to be on the web.
    const OFFICE: &[&str] = &["ms-word", "ms-excel", "ms-powerpoint", "ms-visio", "ms-access", "ms-project", "ms-publisher", "ms-spd", "ms-infopath"];
    let rest = percent_encoding::percent_decode_str(rest).decode_utf8_lossy().trim().to_lowercase();
    if OFFICE.contains(&scheme.as_str()) || scheme.starts_with("ms-") && rest.contains("|u|") {
        let there = |p: &str| p.contains(':') || p.contains('\\') || p.contains("//");
        return if rest.contains('|') { rest.split('|').all(|p| !there(p) || p.starts_with("https://")) } else { rest.starts_with("https://") };
    }
    true
}

// ---- pages without an address of their own

/// The website answerable for a page. `about:blank`, `data:` and `blob:` pages have none of their own: another page made them.
pub fn owner(page: &str, opener: &str, before: &str) -> String {
    if let Some(inner) = page.strip_prefix("blob:").filter(|u| is_web(u)) {
        return Url::parse(inner).map(|u| u[..url::Position::BeforePath].to_string() + "/").unwrap_or_default();
    }
    let nameless = page.is_empty() || ["about:", "data:", "blob:"].iter().any(|s| page.starts_with(s));
    if !nameless {
        return page.into();
    }
    [opener, before].into_iter().find(|p| is_web(p)).unwrap_or_default().into()
}

/// How many tabs a page may open in ten seconds: hardly any without a press, plenty with one.
pub fn too_many(count: u32, by_user: bool) -> bool {
    count > if by_user { 30 } else { 5 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_open_after_a_question() {
        assert!(ask_for_file("file:///C:/a.html", "https://a.com/") && ask_for_file("FILE:///C:/a.html", "oxide://newtab/") && ask_for_file("file:///C:/a", ""));
        assert!(!ask_for_file("file:///C:/b.html", "file:///C:/a.html") && !ask_for_file("https://a.com/", "https://b.com/"));
    }

    #[test]
    fn a_login_in_the_address_is_not_shown() {
        assert_eq!(without_login("https://www.paypal.com%E3%80%80@evil.example/x?a=b@c"), "https://evil.example/x?a=b@c");
        assert_eq!(without_login("https://a.com/@user"), "https://a.com/@user");
        assert_eq!(without_login("http://u:p@a.com:81/"), "http://a.com:81/");
    }

    #[test]
    fn the_registered_part_of_a_host() {
        for (host, part) in [("www.paypal.com.evil.co.uk", "evil.co.uk"), ("a.b.github.io", "b.github.io"), ("example.com", "example.com"), ("localhost", "localhost"), ("127.0.0.1", "127.0.0.1"), ("[::1]", "[::1]")] {
            assert_eq!(owner_part(host), part);
        }
    }

    #[test]
    fn pages_of_the_browser() {
        assert!(["oxide://newtab/", "oxide://settings/licenses.txt", "oxide://settings/#clear", "oxide://history"].iter().all(|u| linked_page(u)));
        assert!(["oxide://crash/", "oxide://chrome/", "oxide://overlay/", "oxide://reader/", "oxide://settings/?x", "oxide://settings/x", "https://settings/", "oxide://u@settings/"].iter().all(|u| !linked_page(u)));
        assert!(page_may("settings", "clear") && !page_may("newtab", "clear") && !page_may("crash", "open") && !page_may("evil", "open"));
        assert!(!page_may_set("settings", "download_dir") && page_may_set("newtab", "ntp_rows") && !page_may_set("newtab", "ui_css") && !page_may_set("reader", "home"));
    }

    #[test]
    fn files_on_other_computers() {
        for u in ["file:///C:/a.html", "file:///c:/", "file:///D:/x%20y/z.htm#a", "https://a.com/", "oxide://newtab/"] {
            assert!(!remote_file(u), "{u}");
        }
        for u in ["file://host/share/x", "file:////host/share", "file:////?/UNC/host/share", "file://///host/x", "file:///host", "FILE://1.2.3.4/x", "file://localhost@evil/x", "file:\\\\host\\share", "file:"] {
            assert!(remote_file(u), "{u}");
        }
        assert!(same_server("file://nas/a/b.html", "file://NAS/c.png") && !same_server("file://nas/a", "file://evil/a") && !same_server("file:///C:/a", "file:///C:/b"));
    }

    #[test]
    fn programs_a_page_may_start() {
        assert!(["mailto:a@b.c", "zoommtg://x", "ms-word:ofe|u|https://x.sharepoint.com/a%20b.docx", "ms-excel:https://a.com/a.xlsx", "ms-powerpoint:ofv|ofc|u|https://a.com/b.pptx", "tel:1", "spotify:x", "ms-teams:/l/x"].iter().all(|u| may_start_program(u)));
        assert!(["search-ms:query=x", "MS-MSDT:/id", "ms-word:ofe|u|file://evil/a.docx", "ms-excel:ofv|u|http://evil/a.xls", "ms-word:nft|u|https://a/b|u|\\\\evil\\x", "ms-word:ofe%7Cu%7Cfile://evil/a.docx", "ms-word:ofe|U|file://evil/a.docx", "ms-word:file://evil/a.docx", "ms-excel:http://evil/a.xls", "ms-word:nft|u|https://ok/a|s|file://evil/x", "ms-powerpoint:%5C%5Cevil%5Ca", "shell:startup", "nothing", "ms-appinstaller:?source=x"].iter().all(|u| !may_start_program(u)));
    }

    #[test]
    fn who_made_a_page() {
        let (a, b) = ("https://a.com/x", "https://b.com/y");
        assert_eq!(owner(a, b, ""), a);
        assert_eq!(owner("blob:https://a.com/123", b, b), "https://a.com/");
        assert_eq!(owner("about:blank", b, a), b);
        assert_eq!(owner("blob:null/1", "", a), a);
        assert_eq!(owner("data:text/html,x", "oxide://newtab/", ""), "");
        assert_eq!(owner("file:///C:/a.html", b, a), "file:///C:/a.html");
    }
}
