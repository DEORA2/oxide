//! Microsoft's engine, WebView2, which draws the pages in Oxide. Windows 11 comes with it and most of Windows 10 got it.
//! Where it is missing, Microsoft's own small installer is fetched from Microsoft, checked, and run.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use webview2_com_sys::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{CreateDirectoryW, FILE_SHARE_READ};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::work::patient;

/// Microsoft's address for the small installer, which fetches the engine for this kind of PC.
pub const FROM: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
/// Microsoft's page for people who need it, with one button.
pub const BY_HAND: &str = "https://developer.microsoft.com/microsoft-edge/webview2/consumer/";
const NOT_IT: &str = "What arrived was not Microsoft's installer, or only a part of it, so it was not opened.";
/// The file is about 2 MB. Whatever is much larger is something else.
const MOST: usize = 32 << 20;
/// The engine itself is far larger, and some connections are slow.
const PATIENCE: Duration = Duration::from_secs(30 * 60);

/// Whether the engine is there. This asks the code that Oxide itself finds it with.
pub fn there() -> bool {
    unsafe {
        let mut version = PWSTR::null();
        let found = GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version).is_ok() && !version.is_null() && !version.is_empty();
        CoTaskMemFree(Some(version.0.cast()));
        found
    }
}

/// Gets the engine unless it is there, or says in a sentence why not.
pub fn get(from: &str) -> Result<(), String> {
    if there() {
        return Ok(());
    }
    let bytes = fetch(from)?;
    let folder = Folder::new()?;
    let at = folder.0.join("MicrosoftEdgeWebview2Setup.exe");
    let broken = |e: std::io::Error| format!("Microsoft's installer could not be saved: {e}");
    OpenOptions::new().write(true).create_new(true).open(&at).and_then(|mut f| f.write_all(&bytes)).map_err(broken)?;
    // From here until it has ended nobody can change the file: what is checked is what runs.
    let held = patient(Duration::from_secs(5), || OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&at)).map_err(broken)?;
    if !from_microsoft(&at, &held) {
        return Err(NOT_IT.into());
    }
    let mut run = Command::new(&at).args(["/silent", "/install"]).current_dir(&folder.0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("Microsoft's installer did not start: {e}"))?;
    let end = Instant::now() + PATIENCE;
    let code = loop {
        match run.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(200)),
            _ => return Err("Microsoft's installer is still busy. Try again when it is done.".into()),
        }
    };
    drop(held);
    for _ in 0..15 {
        if there() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(format!("Microsoft's installer ended without installing it (code {code:#x})."))
}

/// A new folder that only this user may write to, or only administrators if one runs this. It goes when it is dropped.
/// With an administrator's rights it does not lie in the user's own folder for such things, which any program of the user
/// could make lead somewhere else between the check and the start.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Result<Self, String> {
        let odd = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos());
        let at = if elevated() { windows_folder()?.join("Temp") } else { std::env::temp_dir() }.join(format!("oxide-engine-{}-{odd}", std::process::id()));
        unsafe {
            let mut who = PSECURITY_DESCRIPTOR::default();
            let made = ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)"), 1, &mut who, None).and_then(|()| {
                let how = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: who.0, bInheritHandle: false.into() };
                CreateDirectoryW(&HSTRING::from(at.as_path()), Some(&how)) // fails if it exists
            });
            let _ = LocalFree(Some(HLOCAL(who.0)));
            made.map_err(|e| format!("There was no place for Microsoft's installer: {}", e.message()))?;
        }
        Ok(Self(at))
    }
}
fn elevated() -> bool {
    unsafe {
        let (mut token, mut is, mut n) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true; // the careful answer
        }
        let known = GetTokenInformation(token, TokenElevation, Some((&raw mut is).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(token);
        !known || is.TokenIsElevated != 0
    }
}
/// Asked of Windows, not of a variable that others can set.
fn windows_folder() -> Result<PathBuf, String> {
    let mut path = [0u16; 260];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut path)) } as usize;
    if n == 0 || n >= path.len() { Err("Windows does not say where its folder is.".into()) } else { Ok(String::from_utf16_lossy(&path[..n]).into()) }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = patient(Duration::from_secs(2), || fs::remove_dir_all(&self.0));
    }
}

// ---- fetching

struct Net(*mut c_void);
impl Net {
    fn of(h: *mut c_void) -> windows::core::Result<Self> {
        if h.is_null() { Err(windows::core::Error::from_thread()) } else { Ok(Self(h)) }
    }
}
impl Drop for Net {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn fetch(address: &str) -> Result<Vec<u8>, String> {
    let (secure, rest) = match (address.strip_prefix("https://"), address.strip_prefix("http://")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r), // only the tests' own address
        _ => return Err("That is no address.".into()),
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = host.split_once(':').map_or((host, if secure { 443 } else { 80 }), |(h, p)| (h, p.parse().unwrap_or(0)));
    let (status, bytes) = ask(host, port, &format!("/{path}"), secure).map_err(|e| match e.code().0 as u32 & 0xffff {
        12002 | 12007 | 12029 | 12030 | 12031 | 12152 => "This PC could not reach Microsoft. Check the internet connection.".to_string(),
        12175 => "The connection to Microsoft was not secure. Check the date and time of this PC.".into(),
        n => format!("Microsoft's installer could not be downloaded (error {n})."), // Windows has no words for most of these
    })?;
    match status {
        200 if bytes.len() > MOST => Err(NOT_IT.into()),
        200 => Ok(bytes),
        407 => Err("The proxy of this network wants a sign-in that Setup cannot give.".into()),
        n => Err(format!("Microsoft's server answered with error {n}.")),
    }
}

/// Windows follows redirects, but never from a secure address to one that is not.
fn ask(host: &str, port: u16, path: &str, secure: bool) -> windows::core::Result<(u32, Vec<u8>)> {
    unsafe {
        let session = Net::of(WinHttpOpen(w!("Oxide Setup"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000)?;
        let server = Net::of(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Net::of(WinHttpOpenRequest(server.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&raw mut status).cast()), &mut n, std::ptr::null_mut())?;
        let (mut all, mut part) = (vec![], vec![0u8; 64 << 10]);
        while status == 200 && all.len() <= MOST {
            let mut got = 0u32;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut got)?;
            if got == 0 {
                break;
            }
            all.extend_from_slice(&part[..got as usize]);
        }
        Ok((status, all))
    }
}

// ---- checking

/// Whether the file is whole, signed by Microsoft Corporation, and that signature leads to Microsoft's own root.
fn from_microsoft(path: &Path, file: &File) -> bool {
    unsafe {
        let name = HSTRING::from(path);
        let mut what = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(name.as_ptr()), hFile: HANDLE(file.as_raw_handle()), ..Default::default() };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut what },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let (nobody, mut how) = (HWND(INVALID_HANDLE_VALUE.0), WINTRUST_ACTION_GENERIC_VERIFY_V2);
        let good = WinVerifyTrust(nobody, &mut how, (&raw mut data).cast()) == 0 && by_microsoft(data.hWVTStateData);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(nobody, &mut how, (&raw mut data).cast());
        good
    }
}
unsafe fn by_microsoft(state: HANDLE) -> bool {
    unsafe {
        let all = WTHelperProvDataFromStateData(state);
        if all.is_null() {
            return false;
        }
        let signer = WTHelperGetProvSignerFromChain(all, 0, false, 0);
        if signer.is_null() || (*signer).pChainContext.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
            return false;
        }
        let mut name = [0u16; 128];
        let n = CertGetNameStringW((*(*signer).pasCertChain).pCert, CERT_NAME_ATTR_TYPE, 0, Some(szOID_ORGANIZATION_NAME.0.cast()), Some(&mut name));
        // Microsoft has an older root and a newer one, each asked for in its own way.
        String::from_utf16_lossy(&name[..(n as usize).saturating_sub(1)]) == "Microsoft Corporation"
            && [CERT_CHAIN_POLICY_FLAGS(0), MICROSOFT_ROOT_CERT_CHAIN_POLICY_CHECK_APPLICATION_ROOT_FLAG].into_iter().any(|flags| {
                let ask = CERT_CHAIN_POLICY_PARA { cbSize: size_of::<CERT_CHAIN_POLICY_PARA>() as u32, dwFlags: flags, ..Default::default() };
                let mut said = CERT_CHAIN_POLICY_STATUS { cbSize: size_of::<CERT_CHAIN_POLICY_STATUS>() as u32, ..Default::default() };
                CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_MICROSOFT_ROOT, (*signer).pChainContext, &ask, &mut said).as_bool() && said.dwError == 0
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passes(path: &Path) -> bool {
        from_microsoft(path, &File::open(path).unwrap())
    }

    #[test]
    fn only_whole_files_from_microsoft_pass() {
        let app = |p: &str| PathBuf::from(p);
        // Programs of the engine itself, signed as its installer is.
        let mut own: Vec<PathBuf> = fs::read_dir(r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application").unwrap().flatten().map(|e| e.path().join("msedgewebview2.exe")).filter(|p| p.is_file()).collect();
        own.push(app(r"C:\Program Files (x86)\Microsoft\EdgeUpdate\MicrosoftEdgeUpdate.exe"));
        assert!(own.len() > 1 && own.iter().all(|p| passes(p)), "{own:?}");

        let dir = Folder::new().unwrap();
        let mut bytes = fs::read(&own[own.len() - 1]).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        let changed = dir.0.join("changed.exe");
        fs::write(&changed, &bytes).unwrap();
        assert!(!passes(&changed), "one bit is different");
        assert!(!passes(&std::env::current_exe().unwrap()), "not signed at all");
        // Signed, and rightly so, but by someone else.
        for other in [r"C:\Program Files\nodejs\node.exe", r"C:\Program Files\Git\cmd\git.exe"].map(app).iter().filter(|p| p.is_file()) {
            assert!(!passes(other), "{}", other.display());
        }
        let at = dir.0.clone();
        drop(dir);
        assert!(!at.exists());
    }

    #[test]
    fn a_failed_download_says_why() {
        assert!(fetch("ftp://a/b").is_err());
        assert!(fetch("http://127.0.0.1:9/x").unwrap_err().contains("could not reach Microsoft"));
    }
}
