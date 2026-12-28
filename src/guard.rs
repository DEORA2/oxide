//! Protection of Oxide's own process, set up before anything else runs. The pages themselves live in the engine's sandbox.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::core::{BSTR, Interface, Result};

use crate::util::h;

static TESTING: AtomicBool = AtomicBool::new(false);

/// Whether this run uses a throwaway profile named on the command line. Only then do the tests' switches count.
pub fn testing() -> bool {
    TESTING.load(Ordering::Relaxed)
}
/// A value the tests pass in through the environment. Nothing in normal use reads the environment for this.
pub fn test_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|_| testing())
}

/// The very first thing `main` does.
pub fn first() {
    unsafe {
        // Libraries come from Windows' own folder, never from the folder the program lies in: that may be Downloads,
        // where a page can put a file with the right name. The linker flag in build.rs covers those loaded before this.
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        // No code that hooks itself into every program, and no fonts from strange places.
        let on = 1u32;
        let _ = SetProcessMitigationPolicy(ProcessExtensionPointDisablePolicy, (&raw const on).cast(), 4);
        let _ = SetProcessMitigationPolicy(ProcessFontDisablePolicy, (&raw const on).cast(), 4);
    }
}

/// Variables that would swap the engine or open it to other programs are for the tests only.
/// `asked` is the profile folder from the command line, `usual` the one in normal use.
pub fn clean_environment(asked: Option<&Path>, usual: &Path) {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.into()));
    TESTING.store(asked.is_some_and(|d| real(d) != real(usual)), Ordering::Relaxed);
    if testing() {
        return;
    }
    let bad: Vec<_> = std::env::vars_os().map(|v| v.0).filter(|n| n.to_string_lossy().to_uppercase().starts_with("WEBVIEW2_")).collect();
    for n in bad {
        // Sound here: no other thread runs yet.
        unsafe { std::env::remove_var(n) };
    }
}

/// Whether Oxide has administrator rights it does not need, while a normal way to run exists.
fn elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let (mut kind, mut n) = (TOKEN_ELEVATION_TYPE::default(), 0);
        let r = GetTokenInformation(token, TokenElevationType, Some((&raw mut kind).cast()), size_of::<TOKEN_ELEVATION_TYPE>() as u32, &mut n);
        let _ = CloseHandle(token);
        r.is_ok() && kind == TokenElevationTypeFull
    }
}

/// Started as administrator, Oxide starts itself again without those rights, and everything it opens stays without them.
/// Gives true if the new copy is on its way.
pub fn step_down() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let force = cfg!(debug_assertions) && test_var("OXIDE_TEST_LOWER").is_some();
    if args.iter().any(|a| a == LOWERED) || !(elevated() || force) {
        return false;
    }
    let mut all = vec![LOWERED.to_string()];
    all.extend(args);
    let Ok(exe) = std::env::current_exe() else { return false };
    let line = all.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    unsafe { start_through_explorer(&exe, &line) }.inspect_err(|e| eprintln!("step down: {e}")).is_ok()
}
pub const LOWERED: &str = "--lowered";

/// Quotes one argument the way programs take a command line apart again.
fn quote(a: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out + "\""
}

/// Explorer runs with the user's normal rights, and what it starts gets the same.
unsafe fn start_through_explorer(exe: &PathBuf, args: &str) -> Result<()> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let (none, mut hwnd) = (VARIANT::default(), 0);
        let desktop = windows.FindWindowSW(&none, &none, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let view: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = view.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        shell.ShellExecute(&BSTR::from(h(exe.to_string_lossy()).to_string().as_str()), &VARIANT::from(args), &none, &none, &none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_survive_the_trip() {
        assert_eq!(quote(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote("https://a.b/?q=1&x"), "\"https://a.b/?q=1&x\"");
    }
}
