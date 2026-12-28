//! Puts the browser behind the setup program: `pack <setup.exe> <browser.exe> <licenses.txt> <out.exe>`.
//! A ZIP archive is read from its end, so the result is both a program and an archive.

use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use zip::write::SimpleFileOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [setup, browser, licenses, out] = &a[..] else { return Err("pack <setup.exe> <browser.exe> <licenses.txt> <out.exe>".into()) };
    let version = env!("OXIDE_VERSION");
    let program = fs::read(browser)?;
    // The version is in the program's details. A browser left over from an earlier build must not get into this setup.
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (name, value) = (wide("ProductVersion\0"), wide(&format!("{version}\0")));
    let at = program.windows(name.len()).position(|w| w == name).ok_or("this is not the browser: it has no version")?;
    if !program[at + name.len()..].iter().skip_while(|b| **b == 0).copied().take(value.len()).eq(value.iter().copied()) {
        return Err(format!("{browser} is not version {version}. Build it anew.").into());
    }
    let start = fs::read(setup)?;
    let mut file = File::options().read(true).write(true).create(true).truncate(true).open(out)?;
    file.write_all(&start)?;
    file.seek(SeekFrom::End(0))?;
    let mut zip = zip::ZipWriter::new(file);
    let how = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(9));
    for (name, bytes) in [("Oxide.exe", &program), ("Uninstall.exe", &start), ("Licenses.txt", &fs::read(licenses)?)] {
        zip.start_file(name, how)?;
        zip.write_all(bytes)?;
    }
    zip.finish()?;
    println!("{out}: Oxide {version}, {:.1} MB", fs::metadata(out)?.len() as f64 / 1e6);
    Ok(())
}
