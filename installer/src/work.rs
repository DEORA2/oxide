//! What is put on the PC and taken off again. Only the current user's places are touched, so no administrator is needed.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, ERROR_SUCCESS};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface, PCWSTR};

pub const VERSION: &str = env!("OXIDE_VERSION");
pub const EXE: &str = "Oxide.exe";
const REMOVER: &str = "Uninstall.exe";
const LICENSES: &str = "Licenses.txt";
/// Everything a setup may contain. Nothing else is ever written.
const FILES: [&str; 3] = [EXE, REMOVER, LICENSES];
const LINK: &str = "Oxide.lnk";
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Oxide";

pub enum Fault {
    /// Oxide is open, so its file cannot be replaced or deleted.
    Open,
    Other(String),
}
impl From<io::Error> for Fault {
    fn from(e: io::Error) -> Self {
        if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) { Self::Open } else { Self::Other(e.to_string()) }
    }
}
fn fault(what: &str) -> impl Fn(io::Error) -> Fault + '_ {
    move |e| match Fault::from(e) {
        Fault::Other(t) => Fault::Other(format!("{what}: {t}")),
        open => open,
    }
}

/// Where things go.
#[derive(Clone)]
pub struct Places {
    pub dir: PathBuf,
    start: PathBuf,
    desktop: PathBuf,
    /// The profile: bookmarks, history, settings.
    pub data: PathBuf,
    /// Put before every registry path. Empty except in tests.
    key: String,
}

fn known(id: &windows::core::GUID) -> Result<PathBuf, Fault> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| Fault::Other(format!("Windows does not say where its folders are: {e}")))?;
        let text = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        text.map(PathBuf::from).map_err(|e| Fault::Other(e.to_string()))
    }
}

impl Places {
    pub fn usual() -> Result<Self, Fault> {
        let local = known(&FOLDERID_LocalAppData)?;
        Ok(Self { dir: local.join(r"Programs\Oxide"), start: known(&FOLDERID_Programs)?, desktop: known(&FOLDERID_Desktop)?, data: local.join("OxideBrowser"), key: String::new() })
    }
    /// For the tests: everything below one folder and one registry key.
    pub fn below(root: &Path) -> Self {
        let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Self { dir: root.join(r"Programs\Oxide"), start: root.join("Start"), desktop: root.join("Desktop"), data: root.join("OxideBrowser"), key: format!(r"Software\OxideTest\{name}\") }
    }
    pub fn exe(&self) -> PathBuf {
        self.dir.join(EXE)
    }
    /// Whether this program is the one that lies beside the installed browser.
    pub fn removes(&self) -> bool {
        std::env::current_exe().is_ok_and(|me| same(&me, &self.dir.join(REMOVER)))
    }
    fn at(&self, path: &str) -> HSTRING {
        HSTRING::from(format!("{}{path}", self.key))
    }
    fn write(&self, path: &str, name: &str, value: &str) -> Result<(), Fault> {
        let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.at(path), &HSTRING::from(name), REG_SZ.0, Some(text.as_ptr().cast()), (text.len() * 2) as u32) };
        r.ok().map_err(|e| Fault::Other(format!("The entry in Windows' list of apps could not be written: {e}")))
    }
    fn write_number(&self, path: &str, name: &str, value: u32) {
        let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.at(path), &HSTRING::from(name), REG_DWORD.0, Some((&raw const value).cast()), 4) };
    }
    fn read(&self, path: &str, name: &str) -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut n = size_of_val(&buf) as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &self.at(path), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut n)) };
        (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
    }
    pub fn on_desktop(&self) -> bool {
        ours(&self.desktop, &self.exe())
    }
    /// The version that is installed now.
    pub fn installed(&self) -> Option<String> {
        self.exe().is_file().then(|| self.read(ENTRY, "DisplayVersion")).flatten()
    }
}

/// Whether version `a` is newer than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    let n = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

/// Fails with `Fault::Open` while the program at `exe` runs.
fn closed(exe: &Path) -> Result<(), Fault> {
    match OpenOptions::new().write(true).share_mode(0).open(exe) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(fault("Oxide's file is in the way")(e)),
    }
}

type Package = zip::ZipArchive<io::BufReader<File>>;

/// The files are appended to this program. The one that removes Oxide has none.
pub fn package() -> Option<Package> {
    let me = File::open(std::env::current_exe().ok()?).ok()?;
    zip::ZipArchive::new(io::BufReader::new(me)).ok()
}

/// Also gives what is worth a word although it worked.
pub fn install(to: &Places, mut from: Package, desktop: bool, mut progress: impl FnMut(f32)) -> Result<Option<String>, Fault> {
    closed(&to.exe())?;
    fs::create_dir_all(&to.dir).map_err(fault("The folder for Oxide could not be made"))?;
    let fresh = |n: &str| to.dir.join(format!("{n}.new"));
    let result = (|| {
        let total: u64 = (0..from.len()).filter_map(|i| from.by_index(i).ok().map(|f| f.size())).sum::<u64>().max(1);
        let mut done = 0u64;
        for name in FILES {
            // The end of each file is only reached if its checksum is right.
            let mut file = from.by_name(name).map_err(|_| Fault::Other("This setup file is not complete. Get it once more.".into()))?;
            let mut out = File::create(fresh(name)).map_err(fault("Oxide could not be copied"))?;
            let mut part = vec![0u8; 256 << 10];
            loop {
                let n = file.read(&mut part).map_err(|e| match e.kind() {
                    io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof | io::ErrorKind::Other => Fault::Other("This setup file is damaged. Get it once more.".into()),
                    _ => fault("The setup file could not be read")(e),
                })?;
                if n == 0 {
                    break;
                }
                out.write_all(&part[..n]).map_err(fault("Oxide could not be copied"))?;
                done += n as u64;
                progress(done as f32 / total as f32);
            }
            out.sync_all().map_err(fault("Oxide could not be copied"))?;
        }
        // All there. Only now is the old version replaced, each file in one step.
        for name in FILES {
            let (new, at) = (fresh(name), to.dir.join(name));
            // A virus scanner may still be looking at it.
            patient(Duration::from_secs(5), || fs::rename(&new, &at)).map_err(fault("The new version could not take the place of the old one"))?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        for name in FILES {
            let _ = fs::remove_file(fresh(name));
        }
        return Err(e);
    }
    let remover = to.dir.join(REMOVER).display().to_string();
    let size = FILES.iter().filter_map(|n| fs::metadata(to.dir.join(n)).ok()).map(|m| m.len()).sum::<u64>() / 1024;
    for (name, value) in [
        ("DisplayName", "Oxide"),
        ("DisplayVersion", VERSION),
        ("Publisher", "Oxide"),
        ("DisplayIcon", &format!("{},0", to.exe().display())),
        ("InstallLocation", &to.dir.display().to_string()),
        ("UninstallString", &format!("\"{remover}\"")),
        ("QuietUninstallString", &format!("\"{remover}\" --quiet")),
    ] {
        to.write(ENTRY, name, value)?;
    }
    to.write_number(ENTRY, "EstimatedSize", size as u32);
    to.write_number(ENTRY, "NoModify", 1);
    to.write_number(ENTRY, "NoRepair", 1);
    // Oxide is there and can be removed again. A shortcut that Windows does not allow is no reason to say otherwise.
    let start = link(&to.start, &to.exe());
    let desktop = if desktop { link(&to.desktop, &to.exe()) } else { Ok(()) };
    let place = to.exe().display().to_string();
    Ok(match (start, desktop) {
        (Ok(()), Ok(())) => None,
        (Ok(()), Err(why)) => Some(format!("You find it in the Start menu. The desktop got no shortcut: {why}.")),
        (Err(why), Ok(())) => Some(format!("The Start menu got no entry: {why}. Oxide is here:\n{place}")),
        (Err(_), Err(why)) => Some(format!("No shortcuts could be made: {why}. Oxide is here:\n{place}")),
    })
}

/// Tries for a while, as a virus scanner may be reading what was just written. After Oxide is closed, its engine takes a moment to let go of its files.
pub fn patient<T>(time: Duration, mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let end = Instant::now() + time;
    loop {
        match act() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && Instant::now() < end => std::thread::sleep(Duration::from_millis(200)),
            r => return r,
        }
    }
}
fn gone(r: io::Result<()>) -> io::Result<()> {
    r.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

/// Takes Oxide off this PC. `data` also deletes the profile. Returns what had to stay behind.
pub fn remove(from: &Places, data: bool) -> Result<Option<String>, Fault> {
    closed(&from.exe())?;
    gone(patient(Duration::from_secs(3), || fs::remove_file(from.exe()))).map_err(fault("Oxide could not be deleted"))?;
    let mut left = vec![];
    if gone(fs::remove_file(from.dir.join(LICENSES))).is_err() {
        left.push(from.dir.join(LICENSES));
    }
    for place in [&from.start, &from.desktop] {
        let at = place.join(LINK);
        if ours(place, &from.exe()) && fs::remove_file(&at).is_err() {
            left.push(at);
        }
    }
    default_browser(from);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &from.at(ENTRY));
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    if data && from.data.join("browser.db").is_file() && gone(patient(Duration::from_secs(8), || fs::remove_dir_all(&from.data))).is_err() {
        left.push(from.data.clone());
    }
    // A running program cannot delete itself, but it can be moved. Windows clears this folder from time to time.
    if let Ok(me) = std::env::current_exe()
        && same(&me, &from.dir.join(REMOVER))
    {
        let _ = std::env::set_current_dir(std::env::temp_dir());
        if fs::rename(&me, std::env::temp_dir().join(format!("oxide-removed-{}.exe", std::process::id()))).is_err() {
            left.push(me);
        }
    } else {
        let _ = fs::remove_file(from.dir.join(REMOVER));
    }
    let _ = fs::remove_dir(&from.dir); // stays if the user put something of their own there
    Ok((!left.is_empty()).then(|| left.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")))
}

/// Takes back what Oxide's Settings registered, if it was this copy.
fn default_browser(from: &Places) {
    let class = r"Software\Classes\OxideHTML";
    let ours = from.read(&format!(r"{class}\shell\open\command"), "").is_some_and(|c| c.trim_start_matches('"').to_lowercase().starts_with(&from.exe().display().to_string().to_lowercase()));
    if ours {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &from.at(class));
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &from.at(r"Software\Clients\StartMenuInternet\Oxide"));
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &from.at(r"Software\RegisteredApplications"), &HSTRING::from("Oxide"));
        }
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.into()).to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    full(a) == full(b)
}

/// Whether the shortcut in a folder leads to this program. One of the same name that leads elsewhere is the user's own.
fn ours(folder: &Path, exe: &Path) -> bool {
    target(&folder.join(LINK)).is_some_and(|t| same(&t, exe))
}
/// Makes the shortcut, or says why there is none.
fn link(folder: &Path, exe: &Path) -> Result<(), String> {
    if folder.join(LINK).exists() && !ours(folder, exe) {
        return Err("another one named Oxide is there".into());
    }
    make_link(folder, exe).map_err(|e| e.message().trim_end_matches('.').to_string())
}
fn make_link(folder: &Path, exe: &Path) -> windows::core::Result<()> {
    let _ = fs::create_dir_all(folder);
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetDescription(&HSTRING::from("Browse the web"))?;
        if let Some(d) = exe.parent() {
            l.SetWorkingDirectory(&HSTRING::from(d))?;
        }
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(folder.join(LINK).as_path()), true)
    }
}
fn target(link: &Path) -> Option<PathBuf> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        l.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|c| *c == 0)?;
        (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}

pub fn open(what: &str) {
    unsafe { ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(what), PCWSTR::null(), PCWSTR::null(), windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(!newer("0.3.0", "0.3.0"));
        assert!(!newer("0.2.9", "0.3.0"));
    }
}
