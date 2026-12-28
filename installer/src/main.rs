//! Oxide Setup. With the browser packed behind it, it installs; without, it is the program that removes Oxide.
//!
//! Where Microsoft's engine is missing, it gets that as well.
//!
//! `--quiet` does the work without a window. `--no-desktop` leaves out the desktop shortcut.
#![windows_subsystem = "windows"]

mod engine;
mod ui;
mod work;

use std::path::PathBuf;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use work::{Fault, Places};

fn main() {
    unsafe {
        // Libraries come from Windows' own folder, not from Downloads, where this file probably lies.
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    let root = args.iter().find_map(|a| a.strip_prefix("--test-root=")).map(PathBuf::from);
    if root.is_none() {
        // Oxide removes these before it starts its engine, so they must not decide here whether there is one.
        // No other thread runs yet.
        for name in std::env::vars_os().map(|v| v.0).filter(|n| n.to_string_lossy().to_uppercase().starts_with("WEBVIEW2_")) {
            unsafe { std::env::remove_var(name) };
        }
    }
    // The tests bring their own server. What comes from it has to be signed by Microsoft all the same.
    let server = args.iter().find_map(|a| a.strip_prefix("--test-engine=")).filter(|a| root.is_some() && a.starts_with("http://127.0.0.1:"));
    let engine = server.unwrap_or(engine::FROM).to_string();
    let places = match root.map_or_else(Places::usual, |r| Ok(Places::below(&r))) {
        Ok(p) => p,
        Err(e) => end(&text(&e), has("--quiet")),
    };
    let package = work::package();
    if package.is_none() && !places.removes() {
        end("This setup file is not complete. Get it once more.", has("--quiet")); // a download that was cut off
    }
    if has("--quiet") {
        let r = match package {
            Some(p) => work::install(&places, p, !has("--no-desktop"), |_| {}).map(|said| {
                if let Some(t) = said {
                    eprintln!("{t}");
                }
                engine::get(&engine).err().map(|why| format!("Oxide is installed, but Microsoft's engine WebView2 is missing. {why}"))
            }),
            None => work::remove(&places, has("--delete-data")),
        };
        match r {
            Ok(None) => return,
            Ok(Some(left)) => end(&left, true),
            Err(e) => end(&text(&e), true),
        }
    }
    if let Err(e) = ui::show(places, package, engine) {
        end(&format!("The window could not be opened: {e}"), false);
    }
}

fn text(e: &Fault) -> String {
    match e {
        Fault::Open => "Oxide is open. Close it first.".into(),
        Fault::Other(t) => t.clone(),
    }
}

fn end(why: &str, quiet: bool) -> ! {
    if quiet {
        eprintln!("{why}");
    } else {
        unsafe { MessageBoxW(None, &HSTRING::from(why), w!("Oxide Setup"), MB_OK | MB_ICONERROR) };
    }
    std::process::exit(1);
}
