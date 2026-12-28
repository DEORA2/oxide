//! Offering Oxide to Windows as the default browser. Nothing is added unless the user presses the button,
//! and "Undo" removes every key again. Windows itself asks the user to confirm the choice.

use serde_json::{Value, json};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

use crate::util::h;

const CLASS: &str = "OxideHTML";
const CHOICE: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";

/// The tests write below a key of their own instead of the real places.
fn at(path: &str) -> String {
    match crate::guard::test_var("OXIDE_TEST_KEY") {
        Some(k) => format!(r"Software\{k}\{path}"),
        None => path.into(),
    }
}

fn write(path: &str, name: &str, value: &str) {
    let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let (key, name) = (h(at(path)), h(name));
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, Some(text.as_ptr().cast()), (text.len() * 2) as u32) };
    if r != ERROR_SUCCESS {
        eprintln!("registry {path}: {r:?}");
    }
}

fn read(path: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &h(at(path)), &h(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut n)) };
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
}

fn command() -> String {
    // Windows puts the address in as it is. After --open nothing counts as an option, whatever quotes it contains.
    format!("\"{}\" --open \"%1\"", std::env::current_exe().unwrap_or_default().display())
}

/// Versions before 0.2 registered a command that let an address with quotes in it add options.
pub fn renew() {
    let place = format!(r"Software\Classes\{CLASS}\shell\open\command");
    if read(&place, "").is_some_and(|r| r == command().replace(" --open", "")) {
        write(&place, "", &command());
    }
}

pub fn state() -> Value {
    let registered = read(&format!(r"Software\Classes\{CLASS}\shell\open\command"), "");
    let chosen = read(CHOICE, "ProgId").is_some_and(|p| p == CLASS);
    json!({"isDefault": chosen && registered.is_some(), "registered": registered.is_some(), "moved": registered.is_some_and(|r| r != command())})
}

pub fn register() {
    let exe = std::env::current_exe().unwrap_or_default().display().to_string();
    let class = format!(r"Software\Classes\{CLASS}");
    let client = r"Software\Clients\StartMenuInternet\Oxide";
    write(&class, "", "Oxide page");
    write(&class, "URL Protocol", "");
    write(&format!(r"{class}\DefaultIcon"), "", &format!("{exe},0"));
    write(&format!(r"{class}\shell\open\command"), "", &command());
    write(client, "", "Oxide");
    write(&format!(r"{client}\DefaultIcon"), "", &format!("{exe},0"));
    write(&format!(r"{client}\shell\open\command"), "", &format!("\"{exe}\""));
    let caps = format!(r"{client}\Capabilities");
    write(&caps, "ApplicationName", "Oxide");
    write(&caps, "ApplicationDescription", "A web browser with ad and tracker blocking");
    write(&caps, "ApplicationIcon", &format!("{exe},0"));
    for k in ["http", "https"] {
        write(&format!(r"{caps}\URLAssociations"), k, CLASS);
    }
    for k in [".htm", ".html"] {
        write(&format!(r"{caps}\FileAssociations"), k, CLASS);
    }
    write(r"Software\RegisteredApplications", "Oxide", &caps);
    told();
    if crate::guard::test_var("OXIDE_TEST_KEY").is_none() {
        unsafe { ShellExecuteW(None, &h("open"), &h("ms-settings:defaultapps?registeredAppUser=Oxide"), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    }
}

pub fn unregister() {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &h(at(&format!(r"Software\Classes\{CLASS}"))));
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &h(at(r"Software\Clients\StartMenuInternet\Oxide")));
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &h(at(r"Software\RegisteredApplications")), &h("Oxide"));
    }
    told();
}

/// Tells the list of installed apps which version is there now, if it is about the copy at `exe`.
pub fn listed_as(version: &str, exe: &std::path::Path) {
    let entry = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Oxide";
    let same = |place: String| std::fs::canonicalize(place).ok().zip(exe.parent().and_then(|p| p.canonicalize().ok())).is_some_and(|(a, b)| a == b);
    if read(entry, "InstallLocation").is_some_and(same) {
        write(entry, "DisplayVersion", version);
    }
}

fn told() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
