//! The virus scan of downloaded files, done by whichever antivirus program Windows uses.
//!
//! Three doors lead to it. The Attachment Manager marks the file as coming from the internet, which Office, SmartScreen
//! and others look at, and shows it to the installed antivirus program. Microsoft Defender's own scanner names what it
//! found and looks into archives. Where another program has taken Defender's place, the file goes through AMSI,
//! the interface Windows has for that.

use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};
use webview2_com::take_pwstr;
use windows::Win32::Foundation::{ERROR_VIRUS_DELETED, ERROR_VIRUS_INFECTED};
use windows::Win32::System::Antimalware::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

use crate::util::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Clean,
    /// What the scanner calls it; may be empty.
    Virus(String),
    /// Nothing could look at it, and why.
    Unknown(&'static str),
}

/// A scan that takes longer than this has got stuck: a file can be made to keep a scanner busy.
fn patience(size: u64) -> Duration {
    Duration::from_secs((120 + size / (2 << 20)).min(15 * 60))
}
/// Larger files are not read through AMSI: that takes them piece by piece and finds little in a piece.
const AMSI_MOST: u64 = 2 << 30;

/// Scans a finished download. Takes from a moment to minutes, so it belongs on a thread of its own.
/// Also returns the `seal` of the file that was looked at.
pub fn check(path: &Path, source: &str) -> (Verdict, String) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut last = (Verdict::Unknown("The file kept changing"), String::new());
    for _ in 0..3 {
        let (verdict, was) = judge(path, source);
        if seal(path) == was || matches!(verdict, Verdict::Virus(_)) {
            last = (verdict, was);
            break;
        }
        if !path.exists() {
            last.0 = Verdict::Unknown(GONE);
            break;
        }
    }
    unsafe { CoUninitialize() };
    last
}
const GONE: &str = "The file is gone";

/// Tells one file from another under the same name: its size and when it was written. A verdict counts only for that.
pub fn seal(path: &Path) -> String {
    std::fs::metadata(path).map(|m| format!("{}-{}", m.len(), m.last_write_time())).unwrap_or_default()
}

fn judge(path: &Path, source: &str) -> (Verdict, String) {
    let Some(size) = std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len()) else {
        return (Verdict::Unknown(GONE), String::new()); // moved, or the resident protection was faster
    };
    #[cfg(debug_assertions)]
    {
        let was = seal(path);
        if let Some(v) = pretend(path) {
            return (v, was);
        }
    }
    if size == 0 {
        // Nothing in it, and Windows' own check would delete it.
        let _ = std::fs::write(stream(path), ZONE);
        return (Verdict::Clean, seal(path));
    }
    let refused = mark(path, source);
    let seal = seal(path);
    let verdict = match look(path, size) {
        Verdict::Virus(name) => Verdict::Virus(name),
        _ if refused => Verdict::Virus(String::new()),
        v => v,
    };
    (verdict, seal)
}

fn look(path: &Path, size: u64) -> Verdict {
    match defender(path, size) {
        Defender::Says(v) => v,
        Defender::Off => amsi(path).unwrap_or(Verdict::Unknown("No antivirus program answered")),
        // Only a virus counts here: the other door does not look into archives, which may be why this one got stuck.
        Defender::Stuck => amsi(path).filter(|v| matches!(v, Verdict::Virus(_))).unwrap_or(Verdict::Unknown("The virus scan did not finish")),
    }
}

/// The files in a folder that were written since then.
fn written(path: &Path, since: SystemTime) -> Vec<PathBuf> {
    let new = |f: &std::fs::DirEntry| f.metadata().is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t >= since));
    std::fs::read_dir(path).into_iter().flatten().flatten().filter(new).map(|f| f.path()).collect()
}
/// Looks at what a saved page put into a folder that was there before. Its other files are the user's own: they are
/// neither marked nor removed. True if a file with a virus is still there.
pub fn check_added(path: &Path, source: &str, since: SystemTime) -> (Verdict, bool) {
    let new = written(path, since);
    let size = new.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
    for f in &new {
        let _ = std::fs::write(stream(f), ZONE);
    }
    #[cfg(debug_assertions)]
    let pretended = new.iter().any(|f| pretend(f).is_some());
    #[cfg(not(debug_assertions))]
    let pretended = false;
    if !pretended && matches!(defender(path, size), Defender::Says(Verdict::Clean)) {
        return (Verdict::Clean, false);
    }
    // Something in there is wrong, or nobody could say: one after the other.
    let (mut all, mut left) = (Verdict::Clean, false);
    for f in &new {
        match check(f, source).0 {
            Verdict::Virus(name) => {
                left |= !remove(f);
                all = Verdict::Virus(name);
            }
            v if all == Verdict::Clean => all = v,
            _ => {}
        }
    }
    (all, left)
}

/// The folder with pictures and scripts that belongs to a saved page and was made for it.
pub fn check_folder(path: &Path) -> Verdict {
    let mut size = 0;
    for f in std::fs::read_dir(path).into_iter().flatten().flatten() {
        size += f.metadata().map_or(0, |m| m.len());
        let _ = std::fs::write(stream(&f.path()), ZONE);
    }
    match defender(path, size) {
        Defender::Says(v) => v,
        Defender::Stuck => Verdict::Unknown("The virus scan did not finish"),
        Defender::Off => {
            let all = std::fs::read_dir(path).into_iter().flatten().flatten().map(|f| amsi(&f.path()).unwrap_or(Verdict::Unknown("No antivirus program answered")));
            all.reduce(|a, b| if matches!(a, Verdict::Virus(_)) || b == Verdict::Clean { a } else { b }).unwrap_or(Verdict::Clean)
        }
    }
}

/// Makes a file with a virus harmless: into Defender's quarantine, where a false alarm can be undone, or away.
pub fn remove(path: &Path) -> bool {
    #[cfg(debug_assertions)]
    let real = pretend(path).is_none();
    #[cfg(not(debug_assertions))]
    let real = true;
    if real {
        let _ = run_defender(path, true, patience(u64::MAX));
    }
    !path.exists() || if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }.is_ok()
}

/// Marks the file as coming from the internet and shows it to the antivirus program. True if that one found a virus.
fn mark(path: &Path, source: &str) -> bool {
    unsafe {
        let Ok(a) = CoCreateInstance::<_, IAttachmentExecute>(&AttachmentServices, None, CLSCTX_INPROC_SERVER) else { return false };
        // The mark depends on the address. This one always counts as the internet and says nothing about the site.
        const ANY: &str = "about:internet";
        let from = if is_web(source) && source.len() < 2000 { source } else { ANY };
        let id = windows::core::GUID::from_u128(0x7b1f6a0e_41d2_4c55_9a0c_0d1de0f1ae01);
        let _ = a.SetClientGuid(&id);
        let mut refused = false;
        if a.SetLocalPath(&h(path.to_string_lossy())).is_ok() && a.SetSource(&h(from)).is_ok() {
            let found = [ERROR_VIRUS_INFECTED, ERROR_VIRUS_DELETED].map(|e| e.to_hresult());
            refused = a.Save().is_err_and(|e| found.contains(&e.code()));
        }
        // Addresses of the own network give no mark, but a file from there is no safer.
        if path.exists() && !has_mark(path) {
            let _ = std::fs::write(stream(path), ZONE);
        }
        refused
    }
}

const ZONE: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";
fn stream(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_os_string();
    p.push(":Zone.Identifier");
    p.into()
}
/// Whether Windows knows that a file came from the internet.
pub fn has_mark(path: &Path) -> bool {
    std::fs::read(stream(path)).is_ok_and(|b| {
        let t = String::from_utf8_lossy(&b).replace(' ', "");
        t.contains("ZoneId=3") || t.contains("ZoneId=4")
    })
}

/// Defender's scanner in the Programs folder, which only administrators can write to.
fn defender_exe() -> Option<PathBuf> {
    let programs = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.ok()?;
    let exe = PathBuf::from(take_pwstr(programs)).join(r"Windows Defender\MpCmdRun.exe");
    exe.is_file().then_some(exe)
}

enum Defender {
    Says(Verdict),
    /// Not there, switched off, or another program has taken its place.
    Off,
    /// It began and came to no end.
    Stuck,
}

/// `Err(true)`: the scan began and came to no end.
fn run_defender(path: &Path, repair: bool, patience: Duration) -> Result<(i32, String), bool> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(defender_exe().ok_or(false)?);
    c.args(["-Scan", "-ScanType", "3", "-File"]).arg(path);
    if !repair {
        c.arg("-DisableRemediation");
    }
    let mut p = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().map_err(|_| false)?;
    let mut out = p.stdout.take().ok_or(false)?;
    let text = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = out.by_ref().take(1 << 20).read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    });
    let began = Instant::now();
    loop {
        match p.try_wait() {
            Ok(Some(s)) => return Ok((s.code().ok_or(true)?, text.join().unwrap_or_default())),
            Ok(None) if began.elapsed() < patience => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = p.kill();
                let _ = p.wait();
                return Err(true);
            }
        }
    }
}

fn defender(path: &Path, size: u64) -> Defender {
    match run_defender(path, false, patience(size)) {
        Ok((code, text)) => read_defender(code, &text),
        Err(true) => Defender::Stuck,
        Err(false) => Defender::Off,
    }
}

fn read_defender(code: i32, text: &str) -> Defender {
    // These stay in English in every language, as do the names of threats. The name of the file is in the text too, and
    // a website chooses that: only the start of a line and the form of a threat's name, which no file can have, count.
    let failed = text.lines().find_map(|l| l.trim_start().strip_prefix("CmdTool:"));
    // The service is not there, is switched off, or is barred by a rule. Any other failure is one of this scan.
    let off = failed.is_some_and(|l| ["0x800106ba", "0x800704ec", "0x80070422", "0x80070424"].iter().any(|c| l.to_ascii_lowercase().contains(c)));
    let name = text.split_whitespace().find(|w| threat_name(w));
    match (code, name) {
        (2, Some(n)) => Defender::Says(Verdict::Virus(n.trim_end_matches(['.', ',']).into())),
        _ if off => Defender::Off,
        _ if failed.is_some() => Defender::Stuck,
        (0, _) => Defender::Says(Verdict::Clean),
        (2, None) => Defender::Says(Verdict::Virus(String::new())),
        _ => Defender::Stuck,
    }
}

/// `Trojan:Win32/Wacatac.B!ml`: a kind, a colon, a platform, a slash and a name.
fn threat_name(w: &str) -> bool {
    let Some((kind, rest)) = w.split_once(':') else { return false };
    kind.len() > 2 && kind.bytes().all(|b| b.is_ascii_alphanumeric()) && rest.split_once('/').is_some_and(|(p, n)| !p.is_empty() && !n.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

fn amsi(path: &Path) -> Option<Verdict> {
    const PIECE: usize = 32 << 20;
    const OVERLAP: usize = 64 << 10;
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > AMSI_MOST {
        return None;
    }
    unsafe {
        let ctx = AmsiInitialize(&h("Oxide")).ok()?;
        let session = AmsiOpenSession(ctx).ok();
        let name = h(path.to_string_lossy());
        let (mut buf, mut out): (Vec<u8>, _) = (vec![], None);
        loop {
            let kept = buf.len().min(OVERLAP);
            buf.drain(..buf.len() - kept);
            match file.by_ref().take(PIECE as u64).read_to_end(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(_) => {
                    out = None; // the rest was not looked at
                    break;
                }
            }
            match AmsiScanBuffer(ctx, buf.as_ptr().cast(), buf.len() as u32, &name, session) {
                // From this value on it is malware; below it, down to 1, nothing was found.
                Ok(r) if r.0 >= AMSI_RESULT_DETECTED.0 => {
                    out = Some(Verdict::Virus(String::new()));
                    break;
                }
                Ok(_) => out = Some(Verdict::Clean),
                Err(_) => {
                    out = None; // part of it was not looked at
                    break;
                }
            }
        }
        if let Some(s) = session {
            AmsiCloseSession(ctx, s);
        }
        AmsiUninitialize(ctx);
        out
    }
}

/// Tests cannot use a real virus, so builds made for testing find one in files that say so.
#[cfg(debug_assertions)]
fn pretend(path: &Path) -> Option<Verdict> {
    let mut b = [0; 40];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut b)).unwrap_or(0);
    let t = &b[..n];
    if t.starts_with(b"oxide-test:slow") {
        std::thread::sleep(Duration::from_millis(1500));
        return Some(Verdict::Clean);
    }
    t.starts_with(b"oxide-test:virus").then(|| Verdict::Virus("Trojan:Test/Pretend.A".into()))
}

/// Kinds of file that can run a program, change Windows or carry such a file past its checks once opened.
/// A question comes before they are opened.
pub fn loads_by_itself(path: &str) -> bool {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["dll", "ocx", "cpl", "drv", "sys", "manifest", "local", "pdb", "config"].iter().any(|e| name.trim_end_matches(['.', ' ']).ends_with(&format!(".{e}"))) || name == "desktop.ini" || name == "autorun.inf"
}

pub fn risky(path: &str) -> bool {
    const KINDS: &[&str] = &[
        "ade", "adp", "accde", "accdb", "ahk", "air", "app", "appcontent-ms", "appinstaller", "application", "appref-ms", "appx", "appxbundle", "apk", "asp", "aspx", "bas", "bat", "cab", "cer", "chm", "class", "cmd", "cnt", "com", "contact",
        "cpl", "crt", "csh", "desktop", "diagcab", "diagcfg", "diagpkg", "dll", "docm", "dotm", "drv", "exe", "fon", "fxp", "gadget", "grp", "hlp", "hpj", "hta", "htc", "img", "inf", "ins", "inx", "iso", "isp", "isu", "its", "jar", "jnlp",
        "job", "js", "jse", "ksh", "library-ms", "lnk", "local", "mad", "maf", "mag", "mam", "manifest", "maq", "mar", "mas", "mat", "mau", "mav", "maw", "mcf", "mda", "mdb", "mde", "mdt", "mdw", "mdz", "mht", "mhtml", "msc", "msh", "msh1",
        "msh1xml", "msh2", "msh2xml", "mshxml", "msi", "msix", "msixbundle", "msp", "mst", "msu", "ocx", "one", "ops", "osd", "pcd", "pif", "pkg", "pl", "plg", "potm", "ppam", "ppsm", "pptm", "prf", "prg", "ps1", "ps1xml", "ps2", "ps2xml",
        "psc1", "psc2", "psd1", "psm1", "pssc", "pst", "py", "pyc", "pyd", "pyo", "pyw", "pyz", "pyzw", "rb", "rdp", "reg", "rgs", "rll", "scf", "scr", "sct", "search-ms", "searchconnector-ms", "settingcontent-ms", "sh", "shb", "shs", "slk",
        "sldm", "svg", "swf", "sys", "theme", "themepack", "deskthemepack", "tmp", "udl", "url", "vb", "vbe", "vbp", "vbs", "vhd", "vhdx", "vmdk", "vsix", "vsmacros", "vsw", "vxd", "wasm", "website", "webpnp", "wim", "ws", "wsb", "wsc", "wsf",
        "wsh", "xaml", "xbap", "xip", "xla", "xlam", "xll", "xlm", "xlsb", "xlsm", "xltm", "xnk", "xps", "xrm-ms",
    ];
    // Windows drops dots and spaces at the end, so "a.exe. ." is a program too.
    let name = path.trim_end_matches(['.', ' ']).rsplit(['\\', '/']).next().unwrap_or("");
    let name = name.split(':').next().unwrap_or("");
    match name.rsplit_once('.') {
        Some((_, e)) => KINDS.contains(&e.to_lowercase().trim()),
        None => true, // Windows would ask what to open it with
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defenders_answers() {
        let read = |code, text: &str| match read_defender(code, text) {
            Defender::Says(v) => Some(v),
            Defender::Off => None,
            Defender::Stuck => Some(Verdict::Unknown("stuck")),
        };
        let clean = "Scan starting...\r\nScan finished.\r\nScanning C:\\a b.txt found no threats.\r\n";
        assert_eq!(read(0, clean), Some(Verdict::Clean));
        let found = "Scan starting...\r\nScan finished.\r\nScanning C:\\x\\a.exe found 1 threats.\r\n\r\n<===========================LIST OF DETECTED THREATS==========================>\r\n----------------------------- Threat information ------------------------------\r\nThreat                  : Virus:DOS/EICAR_Test_File\r\nResources               : 1 total\r\n    file                : C:\\x\\a.exe\r\n";
        assert_eq!(read(2, found), Some(Verdict::Virus("Virus:DOS/EICAR_Test_File".into())));
        assert_eq!(read(2, "Bedrohung : Trojan:Win32/Wacatac.B!ml"), Some(Verdict::Virus("Trojan:Win32/Wacatac.B!ml".into())));
        assert_eq!(read(2, ""), Some(Verdict::Virus(String::new())));
        assert_eq!(read(2, "CmdTool: Failed with hr = 0x800106ba. Check C:\\MpCmdRun.log for more information"), None);
        assert_eq!(read(2, "CmdTool: Failed with hr = 0x80508023. Check C:\\MpCmdRun.log for more information"), Some(Verdict::Unknown("stuck")));
        assert_eq!(read(5, "?"), Some(Verdict::Unknown("stuck")));
        // The website chooses the name of the file.
        let named = found.replace("a.exe", "CmdTool: Failed with hr = 0x1.zip");
        assert_eq!(read(2, &named), Some(Verdict::Virus("Virus:DOS/EICAR_Test_File".into())));
    }

    #[test]
    fn a_folder_of_the_user_stays() {
        let dir = std::env::temp_dir().join(format!("oxide-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.txt"), "oxide-test:virus, but from long ago").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options().write(true).open(dir.join("mine.txt")).unwrap().set_modified(old).unwrap();
        let since = SystemTime::now() - Duration::from_secs(2);
        std::fs::write(dir.join("bad.js"), "oxide-test:virus").unwrap();
        std::fs::write(dir.join("good.css"), "a{}").unwrap();
        assert_eq!(written(&dir, since).len(), 2);
        let (v, left) = check_added(&dir, "https://a.example/", since);
        assert!(matches!(v, Verdict::Virus(_)) && !left);
        assert!(dir.join("mine.txt").exists() && !has_mark(&dir.join("mine.txt")));
        assert!(!dir.join("bad.js").exists() && dir.join("good.css").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_that_can_run_something() {
        for p in ["C:\\a\\setup.exe", "x.PDF.ScR", "a.lnk", "a.exe. .", "a.js", "noextension", "C:\\d.x\\name", "pack.iso", "a.exe:Zone.Identifier"] {
            assert!(risky(p), "{p}");
        }
        for p in ["C:\\a\\photo.jpg", "a.pdf", "film.mp4", "a.zip", "list.txt", "a.docx"] {
            assert!(!risky(p), "{p}");
        }
    }

    #[test]
    fn a_plain_file_is_clean_and_gets_the_mark() {
        let f = std::env::temp_dir().join(format!("oxide-scan-{}.txt", std::process::id()));
        std::fs::write(&f, "nothing here").unwrap();
        let (v, sealed) = check(&f, "https://files.example/list.txt");
        assert_eq!(sealed, seal(&f));
        let marked = has_mark(&f);
        std::fs::write(&f, "").unwrap();
        assert_eq!(check(&f, "https://files.example/list.txt").0, Verdict::Clean);
        assert!(f.exists(), "an empty file stays");
        let _ = std::fs::remove_file(&f);
        // Another computer may have no antivirus program at all.
        assert!(!matches!(v, Verdict::Virus(_)), "{v:?}");
        assert!(marked);
        assert!(matches!(check(&f, "").0, Verdict::Unknown(_)));
    }
}
