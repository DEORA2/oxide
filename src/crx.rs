//! Chrome extension packages: download from the Chrome Web Store, check, unpack, read the manifest.

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use windows::Win32::Foundation::STATUS_SUCCESS;
use windows::Win32::Security::Cryptography::*;

const MAX_PACKAGE: u64 = 200 << 20;
const MAX_UNPACKED: u64 = 1 << 30;
const MAX_FILES: usize = 20_000;
const MAX_HEADER: usize = 1 << 20;
const MAX_JSON: u64 = 16 << 20;
const MAX_ICON: u64 = 1 << 20;

/// SHA-256 of the key the Chrome Web Store puts its own signature on every package with: `kPublisherKeyHash` in
/// Chromium's crx_verifier.cc.
const STORE_KEY: [u8; 32] = [
    0x61, 0xf7, 0xf2, 0xa6, 0xbf, 0xcf, 0x74, 0xcd, 0x0b, 0xc1, 0xfe, 0x24, 0x97, 0xcc, 0x9b, 0x04, 0x25, 0x4c, 0x65, 0x8f, 0x79, 0xf2, 0x14, 0x53, 0x92, 0x86, 0x7e, 0xa8, 0x36, 0x63, 0x67, 0xcf,
];

pub struct Crx<'a> {
    pub id: String,
    pub key: Vec<u8>,
    pub zip: &'a [u8],
}

/// Extension ids are the first 16 bytes of the key's SHA-256, written with the letters a to p.
fn id_from_hash(h: &[u8]) -> String {
    h[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect()
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Whether an address belongs to the Chrome Web Store.
pub fn is_store(url: &str) -> bool {
    url.starts_with("https://chromewebstore.google.com/")
}

/// The extension id in a Chrome Web Store page address.
pub fn store_id(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let ok = match u.host_str()? {
        "chromewebstore.google.com" => u.path().starts_with("/detail/"),
        "chrome.google.com" => u.path().starts_with("/webstore/detail/"),
        _ => false,
    };
    if !ok || u.scheme() != "https" {
        return None;
    }
    // The last one: before it comes the extension's name, which can be made to look like an id.
    u.path_segments()?.map(str::to_string).filter(|s| valid_id(s)).last()
}

fn u32le(d: &[u8], at: usize) -> Result<usize, String> {
    let b = d.get(at..at + 4).ok_or("The package is cut short")?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Length-delimited fields of a protobuf message; other field types are skipped. Nothing if it is damaged.
fn proto_fields(mut d: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    fn varint(d: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let (&b, rest) = d.split_first()?;
            *d = rest;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = vec![];
    while !d.is_empty() {
        let tag = varint(&mut d)?;
        let n = match tag & 7 {
            0 => {
                varint(&mut d)?;
                continue;
            }
            1 => 8,
            5 => 4,
            2 => usize::try_from(varint(&mut d)?).ok()?,
            _ => return None,
        };
        let (field, rest) = d.split_at_checked(n)?;
        d = rest;
        if tag & 7 == 2 {
            out.push((tag >> 3, field));
        }
    }
    Some(out)
}

/// The field with this number, if there is exactly one. Of two, another program might read the other.
fn one<'a>(fields: &[(u64, &'a [u8])], n: u64) -> Option<&'a [u8]> {
    let mut all = fields.iter().filter(|f| f.0 == n).map(|f| f.1);
    let first = all.next()?;
    all.next().is_none().then_some(first)
}

/// An ECDSA signature as Windows wants it: r and s, 32 bytes each, instead of the two DER numbers in the package.
fn plain_ecdsa(der: &[u8]) -> Option<[u8; 64]> {
    let mut left = der.strip_prefix(&[0x30, u8::try_from(der.len().checked_sub(2)?).ok()?])?;
    let mut out = [0; 64];
    for half in out.chunks_mut(32) {
        let (&n, rest) = left.strip_prefix(&[2])?.split_first()?;
        let (number, rest) = rest.split_at_checked(n.into())?;
        let digits = &number[number.iter().take_while(|b| **b == 0).count()..];
        half.get_mut(32usize.checked_sub(digits.len())?..)?.copy_from_slice(digits);
        left = rest;
    }
    left.is_empty().then_some(out)
}

/// How every P-256 key begins in the form packages use (SubjectPublicKeyInfo). The 64 bytes of the point follow.
const P256: [u8; 27] = [0x30, 0x59, 0x30, 0x13, 6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1, 6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7, 3, 0x42, 0, 4];

/// Whether `sig` is the signature of the owner of `key` under something with this SHA-256. Windows does the
/// mathematics. Whatever it does not like counts as a wrong signature.
pub fn signed_by(ecdsa: bool, key: &[u8], sig: &[u8], hash: &[u8]) -> bool {
    struct Key(BCRYPT_KEY_HANDLE);
    impl Drop for Key {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                let _ = unsafe { BCryptDestroyKey(self.0) };
            }
        }
    }
    let mut k = Key(BCRYPT_KEY_HANDLE::default());
    unsafe {
        if ecdsa {
            let (Some(point), Some(sig)) = (key.strip_prefix(&P256).filter(|p| p.len() == 64), plain_ecdsa(sig)) else { return false };
            let blob = [&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes(), &32u32.to_le_bytes(), point].concat();
            return BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut k.0, &blob, 0) == STATUS_SUCCESS
                && BCryptVerifySignature(k.0, None, hash, &sig, BCRYPT_FLAGS(0)) == STATUS_SUCCESS;
        }
        let mut n = 0;
        if CryptDecodeObjectEx(X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO, key, 0, None, None, &mut n).is_err() {
            return false;
        }
        let mut info = vec![0u64; (n as usize).max(size_of::<CERT_PUBLIC_KEY_INFO>()).div_ceil(8)]; // u64, because it has to be aligned
        if CryptDecodeObjectEx(X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO, key, 0, None, Some(info.as_mut_ptr().cast()), &mut n).is_err() {
            return false;
        }
        let info = &*info.as_ptr().cast::<CERT_PUBLIC_KEY_INFO>();
        let rsa = info.Algorithm.pszObjId.to_string().is_ok_and(|id| id == "1.2.840.113549.1.1.1");
        let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        rsa && CryptImportPublicKeyInfoEx2(X509_ASN_ENCODING, info, CRYPT_IMPORT_PUBLIC_KEY_FLAGS(0), None, &mut k.0).is_ok()
            && BCryptVerifySignature(k.0, Some((&raw const pad).cast()), hash, sig, BCRYPT_PAD_PKCS1) == STATUS_SUCCESS
    }
}

/// The tests' own store on this computer, if this is a test run.
fn test_store() -> Option<String> {
    crate::guard::test_var("OXIDE_TEST_STORE").filter(|u| crate::util::is_loopback(u))
}

/// Opens a package and checks its signatures. The tests cannot sign as the Chrome Web Store, so their store does without.
pub fn parse(d: &[u8]) -> Result<Crx<'_>, String> {
    check(d, if test_store().is_some() { None } else { Some(&STORE_KEY) })
}

/// The same rules as Chromium's crx_verifier.cc: every signature in the package must be right, one must be made with
/// the key its id comes from, and one with `publisher`.
fn check<'a>(d: &'a [u8], publisher: Option<&[u8; 32]>) -> Result<Crx<'a>, String> {
    if d.get(..4) != Some(b"Cr24") {
        return Err("This is not a Chrome extension package".into());
    }
    let format = u32le(d, 4)?;
    if format != 3 {
        return Err(format!("Package format {format} is not supported"));
    }
    let (head, zip) = d[8..].split_at_checked(4).and_then(|(n, rest)| rest.split_at_checked(u32le(n, 0).ok()?)).ok_or("The package is cut short")?;
    // These mark the end of a ZIP file. In the header they could make a program find other files than the signed ones.
    if head.len() > MAX_HEADER || head.windows(4).any(|w| matches!(w, b"PK\x05\x06" | b"PK\x06\x06" | b"PK\x06\x07")) {
        return Err("The package is damaged".into());
    }
    let fields = proto_fields(head).ok_or("The package is damaged")?;
    let about = one(&fields, 10000).ok_or("The package is not signed")?;
    let want = proto_fields(about).and_then(|f| one(&f, 1)).filter(|i| i.len() == 16).ok_or("The package has no id")?;
    let hash = Sha256::new().chain_update(b"CRX3 SignedData\0").chain_update((about.len() as u32).to_le_bytes()).chain_update(about).chain_update(zip).finalize();
    let (mut own, mut store) = (None, publisher.is_none());
    // Fields 2 and 3 are the RSA and the ECDSA signatures, each with its key.
    for (n, proof) in fields.iter().filter(|f| f.0 == 2 || f.0 == 3) {
        let proof = proto_fields(proof).unwrap_or_default();
        let (Some(key), Some(sig)) = (one(&proof, 1), one(&proof, 2)) else { return Err("The package is not signed".into()) };
        if !signed_by(*n == 3, key, sig, &hash) {
            return Err("The package was changed after it was signed".into());
        }
        let owner = Sha256::digest(key);
        if owner[..16] == *want {
            own = Some(key);
        }
        store |= publisher.is_some_and(|p| owner[..] == p[..]);
    }
    let key = own.ok_or("The package is not signed by the maker of this extension")?;
    if !store {
        return Err("The package is not signed by the Chrome Web Store".into());
    }
    Ok(Crx { id: id_from_hash(want), key: key.to_vec(), zip })
}

/// Unpacks into `dest`, which must not exist yet.
pub fn unpack(crx: &Crx, dest: &Path) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("Could not unpack the extension: {e}");
    // Counted before the list of files is read, which would take a lot of memory for millions of empty ones.
    if crx.zip.windows(4).filter(|w| w == b"PK\x01\x02").count() > MAX_FILES {
        return Err("The extension has too many files".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(crx.zip)).map_err(|e| err(&e))?;
    let mut left = MAX_UNPACKED;
    std::fs::create_dir_all(dest).map_err(|e| err(&e))?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| err(&e))?;
        // `enclosed_name` rejects entries that would escape the folder.
        let rel = f.enclosed_name().ok_or("The package contains an unsafe file path")?;
        // Chromium refuses to load a folder that still holds the store's `_metadata`.
        if rel.components().next() == Some(Component::Normal("_metadata".as_ref())) {
            continue;
        }
        let out = dest.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| err(&e))?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| err(&e))?;
        }
        let mut file = std::fs::File::create(&out).map_err(|e| err(&e))?;
        let n = std::io::copy(&mut (&mut f).take(left + 1), &mut file).map_err(|e| err(&e))?;
        left = left.checked_sub(n).ok_or("The extension is too large")?;
    }
    let mp = dest.join("manifest.json");
    let mut m = read_json(&mp)?.0;
    let o = m.as_object_mut().ok_or("The extension's manifest is not valid")?;
    // The key makes Chromium give the unpacked copy the same id it has in the store.
    o.insert("key".into(), json!(B64.encode(&crx.key)));
    o.remove("update_url");
    keep_from_files(o);
    std::fs::write(&mp, serde_json::to_vec_pretty(&m).unwrap_or_default()).map_err(|e| err(&e))
}

/// Chromium lets unpacked extensions read the files on this computer, which one from the store may not do in Chrome.
/// So these lose the right to file addresses, and may not load any in their own pages, frames and workers.
/// `<all_urls>` covers files as well but has to stay: extensions ask whether they have it.
fn keep_from_files(m: &mut Map<String, Value>) {
    let web = |list: &mut Value| list.as_array_mut().is_some_and(|l| {
        l.retain(|p| !p.as_str().is_some_and(is_file));
        l.is_empty()
    });
    for k in ["permissions", "host_permissions", "optional_permissions", "optional_host_permissions"] {
        m.get_mut(k).map(web);
    }
    if let Some(scripts) = m.get_mut("content_scripts").and_then(Value::as_array_mut) {
        scripts.retain_mut(|s| !s.get_mut("matches").is_some_and(web)); // Chromium refuses an empty list
    }
    if m.get("manifest_version") != Some(&json!(3)) {
        let own = m.get("content_security_policy").and_then(Value::as_str).unwrap_or(POLICY);
        m.insert("content_security_policy".into(), json!(without_files(own)));
        return;
    }
    let mut all = m.get("content_security_policy").and_then(Value::as_object).cloned().unwrap_or_default();
    let pages = all.get("extension_pages").and_then(Value::as_str).unwrap_or(POLICY);
    all.insert("extension_pages".into(), json!(without_files(pages)));
    if let Some(own) = all.get("sandbox").and_then(Value::as_str) {
        all.insert("sandbox".into(), json!(without_files(own)));
    }
    m.insert("content_security_policy".into(), all.into());
}
fn is_file(pattern: &str) -> bool {
    pattern.trim_start().get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}
/// What Chromium takes if an extension says nothing.
const POLICY: &str = "script-src 'self'; object-src 'self'";

/// A content security policy that says where content may come from in all the ways that could show a file.
fn without_files(policy: &str) -> String {
    const WEB: &str = "'self' http: https: data: blob: filesystem: chrome-extension:";
    let mut parts: Vec<String> = policy.split(';').map(|p| p.split_ascii_whitespace().filter(|w| !is_file(w)).collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect();
    let mut add = |names: &[&str], what: &str| {
        if !parts.iter().any(|p| p.split(' ').next().is_some_and(|n| names.iter().any(|x| n.eq_ignore_ascii_case(x)))) {
            parts.push(format!("{} {what}", names[0]));
        }
    };
    add(&["connect-src", "default-src"], &format!("{WEB} ws: wss:"));
    add(&["frame-src", "child-src", "default-src"], WEB);
    add(&["object-src", "default-src"], "'self'");
    parts.join("; ")
}

fn update_server() -> String {
    test_store().unwrap_or_else(|| "https://clients2.google.com/service/update2/crx".into())
}

pub fn download(id: &str, engine_version: &str) -> Result<Vec<u8>, String> {
    if !valid_id(id) {
        return Err("That is not an extension id".into());
    }
    let url = format!(
        "{}?response=redirect&prodversion={engine_version}&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc",
        update_server()
    );
    let b = crate::util::fetch(&url, MAX_PACKAGE)?;
    if b.is_empty() {
        return Err("The Chrome Web Store has no package for this extension and engine version".into());
    }
    Ok(b)
}

/// What the store holds against an extension.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Malware,
    Policy,
    Unwanted,
    Gone,
}
impl Mark {
    pub fn text(self) -> &'static str {
        match self {
            Mark::Malware => "The Chrome Web Store removed it as malware. Oxide turned it off and keeps it off. It is best to remove it.",
            Mark::Policy => "The Chrome Web Store removed it because it breaks the store's rules. Oxide turned it off. You can turn it on again if you trust it.",
            Mark::Unwanted => "The Chrome Web Store says it may be unwanted software. Oxide turned it off. You can turn it on again if you trust it.",
            Mark::Gone => "It is no longer in the Chrome Web Store, so it gets no more updates.",
        }
    }
}

/// What the store says about one extension: a version other than the one asked about, and a mark.
#[derive(Clone, PartialEq, Debug)]
pub struct News {
    pub id: String,
    pub version: Option<String>,
    pub mark: Option<Mark>,
}

/// Asks the store about extensions, each given with the version that is here.
pub fn latest(have: &[(String, String)], engine_version: &str) -> Result<Vec<News>, String> {
    let ask: String = have.iter().map(|(id, v)| format!("&x=id%3D{id}%26v%3D{v}%26uc")).collect();
    let url = format!("{}?response=updatecheck&prodversion={engine_version}&acceptformat=crx3{ask}", update_server());
    let b = crate::util::fetch(&url, 1 << 20)?;
    Ok(read_updates(&String::from_utf8_lossy(&b)))
}

/// Reads `<app appid="…"><updatecheck status="ok" version="…"/></app>`. Chromium acts on the same marks
/// (omaha_attributes_handler.cc). They come with the answer that there is no update.
fn read_updates(xml: &str) -> Vec<News> {
    fn attr<'a>(s: &'a str, name: &str) -> Option<&'a str> {
        s.split_once(&format!(" {name}=\""))?.1.split('"').next()
    }
    let app = |s: &str| {
        let head = s.split('>').next()?;
        let check = s.split_once("<updatecheck").and_then(|c| c.1.split('>').next()).unwrap_or("");
        let on = |name: &str| attr(check, name) == Some("true");
        let marks = [("_malware", Mark::Malware), ("_policy_violation", Mark::Policy), ("_potentially_uws", Mark::Unwanted)];
        let gone = || attr(head, "status").filter(|s| s.starts_with("error-")).map(|_| Mark::Gone);
        let mark = marks.into_iter().find(|m| on(m.0)).map(|m| m.1).or_else(gone);
        let version = attr(check, "version").filter(|_| attr(check, "status") == Some("ok")).map(Into::into);
        Some(News { id: attr(head, "appid").filter(|i| valid_id(i))?.into(), version, mark })
    };
    xml.split("<app").skip(1).filter_map(app).collect()
}

/// Turns "1.10.2" into numbers, so that it counts as newer than "1.9". Nothing if Chromium would not take it.
pub fn version(v: &str) -> Option<[u32; 4]> {
    let mut out = [0; 4];
    for (i, part) in v.split('.').enumerate() {
        let digits = (1..=10).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        *out.get_mut(i)? = part.parse().ok().filter(|_| digits)?;
    }
    Some(out)
}

/// Reads a JSON file and gives the SHA-256 of what was read along with it.
fn read_json(p: &Path) -> Result<(Value, Vec<u8>), String> {
    let name = p.file_name().unwrap_or_default().display();
    let file = std::fs::File::open(p).map_err(|_| format!("{name} is missing"))?;
    let mut b = vec![];
    file.take(MAX_JSON + 1).read_to_end(&mut b).map_err(|e| format!("{name} cannot be read: {e}"))?;
    if b.len() as u64 > MAX_JSON {
        return Err(format!("{name} is too large"));
    }
    let text = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
    Ok((serde_json::from_slice(text).map_err(|e| format!("{name} is not valid: {e}"))?, Sha256::digest(&b).to_vec()))
}

/// Whether an extension's manifest is still the one that was shown to the user.
pub fn unchanged(m: &Manifest) -> bool {
    read_json(&m.dir.join("manifest.json")).is_ok_and(|(_, hash)| hash == m.hash)
}

/// The key in a manifest, which decides the extension's id. Chromium also takes it as a PEM text.
fn key_of(m: &Value) -> Result<Option<Vec<u8>>, String> {
    let Some(key) = m.get("key") else { return Ok(None) };
    let text: String = key.as_str().unwrap_or("").chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let inner = match text.strip_prefix("-----BEGIN") {
        Some(t) => t.split_once("KEY-----").and_then(|t| t.1.rsplit_once("-----END")).map_or("", |t| t.0),
        None => &text,
    };
    B64.decode(inner).ok().filter(|k| !k.is_empty()).map(Some).ok_or_else(|| "The key in the extension's manifest is not valid".into())
}

#[derive(Clone, Debug, Default)]
pub struct Manifest {
    pub dir: PathBuf,
    /// The id its key gives it. An extension without a key gets one from its folder's name.
    pub id: Option<String>,
    pub name: String,
    pub version: String,
    pub description: String,
    pub mv: i64,
    pub popup: Option<String>,
    pub options: Option<String>,
    pub icon: Option<PathBuf>,
    /// What it may do, in words, and as the manifest puts it, to notice when an update wants more.
    pub permissions: Vec<String>,
    pub asks: Vec<String>,
    /// What it may ask for later, in words.
    pub later: Vec<String>,
    /// Colours of a theme. A theme is no program: it is read and then thrown away.
    pub theme: Option<Value>,
    /// SHA-256 of the manifest as it was read, see `unchanged`.
    pub hash: Vec<u8>,
}

/// One line of the install prompt.
#[derive(Serialize, PartialEq, Debug)]
pub struct Line {
    pub text: String,
    /// All sites, if the text names only some.
    pub sites: Vec<String>,
    /// Not agreed to yet, in an update.
    pub new: bool,
}

impl Manifest {
    pub fn read(dir: &Path) -> Result<Self, String> {
        let (m, hash) = read_json(&inside(dir, "manifest.json").ok_or("There is no extension in this folder: manifest.json is missing")?)?;
        if !m.is_object() {
            return Err("The extension's manifest is not valid".into());
        }
        let locale = m["default_locale"].as_str().filter(|l| (1..=20).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
        let messages = locale.and_then(|l| read_json(&inside(dir, &format!("_locales/{l}/messages.json"))?).ok()).map_or(Value::Null, |r| r.0);
        // The lengths are Chrome's own limits.
        let text = |v: &Value, max| shorten(&localize(v.as_str().unwrap_or(""), &messages), max);
        let action = ["action", "browser_action", "page_action"].iter().map(|k| &m[*k]).find(|v| v.is_object()).unwrap_or(&Value::Null);
        let largest = |v: &Value| -> Option<String> {
            match v {
                Value::String(s) => Some(s.clone()),
                Value::Object(o) => o.iter().max_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0)).and_then(|(_, v)| v.as_str().map(Into::into)),
                _ => None,
            }
        };
        let icon = largest(&m["icons"]).or_else(|| largest(&action["default_icon"])).and_then(|p| inside(dir, &p));
        let some = |s: &str| Some(s.trim_start_matches('/').to_string()).filter(|s| !s.is_empty());
        let (asks, open) = (asks(&m), reads_files(&m));
        let later: Vec<String> = ["optional_permissions", "optional_host_permissions"].iter().flat_map(|k| names(&m[*k])).filter(|p| !covered(&asks, p)).collect();
        Ok(Manifest {
            dir: dir.to_path_buf(),
            id: key_of(&m)?.map(|k| id_from_hash(&Sha256::digest(k))),
            name: Some(text(&m["name"], 75)).filter(|n| !n.is_empty()).ok_or("The extension has no name")?,
            version: m["version"].as_str().filter(|v| version(v).is_some()).ok_or("The extension has no valid version number")?.into(),
            description: text(&m["description"], 132),
            mv: m["manifest_version"].as_i64().unwrap_or(0),
            popup: action["default_popup"].as_str().and_then(some),
            options: m["options_ui"]["page"].as_str().or(m["options_page"].as_str()).and_then(some),
            icon: icon.filter(|p| p.metadata().is_ok_and(|m| m.len() <= MAX_ICON)),
            permissions: describe(&asks, open).into_iter().map(|l| l.text).collect(),
            later: describe(&later, open).into_iter().map(|l| l.text).collect(),
            asks,
            theme: m.get("theme").filter(|t| t.is_object()).cloned(),
            hash,
        })
    }

    /// What the install prompt says it may do. What goes beyond `old` comes first and is marked.
    pub fn lines(&self, old: Option<&Manifest>) -> Vec<Line> {
        let open = self.permissions.iter().any(|p| p == FILES);
        let Some(old) = old else { return describe(&self.asks, open) };
        let (had, new): (Vec<String>, Vec<String>) = self.asks.iter().cloned().partition(|p| covered(&old.asks, p));
        let mut out = describe(&new, open);
        out.iter_mut().for_each(|l| l.new = true);
        let rest: Vec<Line> = describe(&had, open).into_iter().filter(|l| out.iter().all(|n| n.text != l.text)).collect();
        out.extend(rest);
        out
    }
}

/// Text from an extension for one line of ours: nothing invisible in it, and not too long.
pub fn shorten(s: &str, max: usize) -> String {
    let hidden = |c: &char| matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180e}' | '\u{3164}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}');
    let line: String = crate::util::plain(&s.split_whitespace().collect::<Vec<_>>().join(" ")).chars().filter(|c| !hidden(c)).collect();
    let line = line.trim();
    if line.chars().count() <= max { line.into() } else { format!("{}…", line.chars().take(max - 1).collect::<String>().trim_end()) }
}

/// Joins a path from the manifest, refusing anything outside the extension's own folder, also through a link.
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel.trim_start_matches(['/', '.', '\\']));
    let mut file = dir.to_path_buf();
    // From the top, because looking at something behind a link already goes where the link leads.
    for c in rel.components() {
        file.push(Some(c).filter(|c| matches!(c, Component::Normal(_)))?);
        if file.is_symlink() {
            return None;
        }
    }
    Some(file).filter(|f| f.is_file())
}

fn localize(s: &str, messages: &Value) -> String {
    let Some(key) = s.strip_prefix("__MSG_").and_then(|r| r.strip_suffix("__")) else { return s.into() };
    messages
        .as_object()
        .and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
        .and_then(|(_, v)| v["message"].as_str())
        .unwrap_or(key)
        .into()
}

/// Permissions that only concern the extension itself, or that Chrome does not mention either.
const HARMLESS: &[&str] = &[
    "storage", "unlimitedStorage", "alarms", "contextMenus", "menus", "notifications", "activeTab", "scripting", "offscreen", "sidePanel", "idle", "fontSettings", "power", "favicon",
    "chrome://favicon/", "chrome://favicon/*", "declarativeContent", "gcm", "identity", "search", "tts", "dns", "system.cpu", "system.display", "system.memory",
];

/// Whether an update wants more than `had`, which the user agreed to. Harmless permissions do not count, nor do
/// single sites if it may already read them all.
pub fn wants_more(had: &[String], wants: &[String]) -> bool {
    wants.iter().any(|p| !covered(had, p))
}
/// Whether somebody who agreed to `had` has agreed to `p`. "Every site that ends in .com" is not every site here.
fn covered(had: &[String], p: &str) -> bool {
    let has = |x: &str| had.iter().any(|h| h == x);
    let every = |scheme: &str| has("<all_urls>") || has("*://*/*") || has(&format!("{scheme}://*/*"));
    has(p) || HARMLESS.contains(&p) || match p.split_once("://") {
        Some(("*", _)) => every("http") && every("https"),
        Some((s @ ("http" | "https"), _)) => every(s),
        _ => false,
    }
}

/// Permissions in a list of the manifest. Some are objects with details, these go by their name.
fn names(list: &Value) -> Vec<String> {
    let name = |v: &Value| match v {
        Value::String(s) => vec![s.clone()],
        Value::Object(o) => o.keys().cloned().collect(),
        _ => vec![],
    };
    list.as_array().into_iter().flatten().flat_map(name).collect()
}

/// Everything an extension may do from the moment it is installed.
fn asks(m: &Value) -> Vec<String> {
    let scripts = m["content_scripts"].as_array().into_iter().flatten().flat_map(|c| names(&c["matches"]));
    let mut out: Vec<String> = names(&m["permissions"]).into_iter().chain(names(&m["host_permissions"])).chain(scripts).collect();
    if m["devtools_page"].is_string() {
        out.push("devtools_page".into());
    }
    out.sort();
    out.dedup();
    out
}

/// Whether an extension with access to files can read them all by itself. Without that it has to open them in a tab.
fn reads_files(m: &Value) -> bool {
    let policy = &m["content_security_policy"];
    let own = if m["manifest_version"] == 3 { &policy["extension_pages"] } else { policy }.as_str().unwrap_or("");
    without_files(own) != own
}

/// The sites a pattern such as `https://*.example.com/*` stands for.
enum Reach {
    All,
    Files,
    Site(String),
}
fn reach(pattern: &str) -> Option<Reach> {
    if pattern == "<all_urls>" {
        return Some(Reach::All);
    }
    if is_file(pattern) {
        return Some(Reach::Files);
    }
    let (scheme, rest) = pattern.split_once("://")?;
    if !["*", "http", "https", "ws", "wss", "ftp"].contains(&scheme) {
        return None;
    }
    let host = rest.split('/').next().unwrap_or("");
    let host = host.rsplit_once(':').filter(|(_, port)| !port.contains(']')).map_or(host, |(h, _)| h);
    let name = host.strip_prefix("*.").unwrap_or(host);
    // *.com and *.co.uk belong to nobody in particular.
    let open = || psl::suffix(name.as_bytes()).is_some_and(|s| s.typ() == Some(psl::Type::Icann) && s.as_bytes() == name.as_bytes());
    Some(if ["*", ""].contains(&name) || (name != host && open()) { Reach::All } else { Reach::Site(shorten(name, 60)) })
}

const FILES: &str = "Read files on this computer";

/// What the install prompt tells the user, in plain words. Harmless permissions are left out.
/// `open`: it could read files by itself, see `reads_files`.
fn describe(asks: &[String], open: bool) -> Vec<Line> {
    let line = |text: String| Line { text, sites: vec![], new: false };
    let (mut out, mut sites, mut all, mut files): (Vec<Line>, Vec<String>, bool, bool) = (vec![], vec![], false, false);
    for p in asks {
        let text = match p.as_str() {
            "tabs" | "webNavigation" | "topSites" | "processes" => "See your browsing activity",
            "history" => "Read and change your browsing history",
            "sessions" => "See and open what you closed lately",
            "tabGroups" => "See and change your tab groups",
            "bookmarks" => "Read and change your bookmarks",
            "downloads" | "downloads.open" | "downloads.shelf" | "downloads.ui" => "Manage your downloads",
            "clipboardRead" => "Read what you copy and paste",
            "clipboardWrite" => "Change what you copy and paste",
            "nativeMessaging" => "Talk to other programs on this computer",
            "management" => "Manage your other extensions",
            "proxy" => "Change your proxy settings",
            "vpnProvider" => "Send your traffic through a server of its choice",
            "debugger" => "Inspect and control every page",
            "devtools_page" => "Read and change pages you open the developer tools on",
            "userScripts" => "Run scripts on websites that are not part of the extension",
            "cookies" => "Read and change cookies on sites it can access",
            "geolocation" => "Know your location",
            "identity.email" => "Know your email address",
            "declarativeNetRequest" | "declarativeNetRequestFeedback" | "webRequest" | "webRequestBlocking" | "webRequestAuthProvider" | "declarativeNetRequestWithHostAccess" => "Block or change network requests",
            "privacy" => "Change privacy settings",
            "contentSettings" => "Change what websites may do, such as using the camera",
            "tabCapture" | "desktopCapture" | "pageCapture" => "Record what is on your screen or in your tabs",
            "browsingData" => "Delete your browsing data",
            "readingList" => "Read and change your reading list",
            "background" => "Keep running when no window is open",
            "system.storage" => "See which drives are connected",
            p if HARMLESS.contains(&p) => continue,
            p => match reach(p) {
                Some(Reach::Site(s)) => {
                    sites.push(s);
                    continue;
                }
                Some(r) => {
                    all |= matches!(r, Reach::All);
                    files |= p == "<all_urls>" || matches!(r, Reach::Files);
                    continue;
                }
                None => &format!("Use the permission “{}”", shorten(p, 60)),
            },
        };
        if !out.iter().any(|o| o.text == text) {
            out.push(line(text.into()));
        }
    }
    if files {
        out.insert(0, line(if open { FILES.into() } else { format!("{FILES} that are opened in a tab") }));
    }
    if all {
        out.insert(0, line("Read and change all your data on all websites".into()));
    } else if !sites.is_empty() {
        sites.sort();
        sites.dedup();
        let more = sites.len().saturating_sub(4);
        let text = format!("Read and change your data on {}", sites[..sites.len() - more].join(", "));
        out.insert(0, if more > 0 { Line { text: format!("{text} and {more} more"), sites, new: false } } else { line(text) });
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    fn field(n: u64, d: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        for mut v in [n << 3 | 2, d.len() as u64] {
            while v > 127 {
                out.push(v as u8 | 0x80);
                v >>= 7;
            }
            out.push(v as u8);
        }
        out.extend(d);
        out
    }

    /// A pair of keys made up by Windows, to sign packages with.
    pub struct Signer {
        ecdsa: bool,
        pair: BCRYPT_KEY_HANDLE,
        pub key: Vec<u8>,
    }
    impl Signer {
        pub fn new(ecdsa: bool) -> Self {
            Self::sized(ecdsa, if ecdsa { 256 } else { 2048 })
        }
        fn sized(ecdsa: bool, bits: u32) -> Self {
            let (alg, kind) = if ecdsa { (BCRYPT_ECDSA_P256_ALG_HANDLE, szOID_ECC_PUBLIC_KEY) } else { (BCRYPT_RSA_ALG_HANDLE, szOID_RSA_RSA) };
            let (mut pair, mut n) = (BCRYPT_KEY_HANDLE::default(), 0);
            unsafe {
                BCryptGenerateKeyPair(alg, &mut pair, bits, 0).ok().unwrap();
                BCryptFinalizeKeyPair(pair, 0).ok().unwrap();
                CryptExportPublicKeyInfoFromBCryptKeyHandle(pair, X509_ASN_ENCODING, kind, 0, None, None, &mut n).ok().unwrap();
                let mut info = vec![0u64; n.div_ceil(8) as usize];
                CryptExportPublicKeyInfoFromBCryptKeyHandle(pair, X509_ASN_ENCODING, kind, 0, None, Some(info.as_mut_ptr().cast()), &mut n).ok().unwrap();
                let mut key = vec![0; 1000];
                n = 1000;
                CryptEncodeObjectEx(X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO, info.as_ptr().cast(), CRYPT_ENCODE_OBJECT_FLAGS(0), None, Some(key.as_mut_ptr().cast()), &mut n).unwrap();
                key.truncate(n as usize);
                Signer { ecdsa, pair, key }
            }
        }
        pub fn sign(&self, hash: &[u8]) -> Vec<u8> {
            let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
            let (mut sig, mut n) = (vec![0; 512], 0);
            let (info, how) = if self.ecdsa { (None, BCRYPT_FLAGS(0)) } else { (Some((&raw const pad).cast()), BCRYPT_PAD_PKCS1) };
            unsafe { BCryptSignHash(self.pair, info, hash, Some(&mut sig), &mut n, how) }.ok().unwrap();
            sig.truncate(n as usize);
            if self.ecdsa { der(&sig) } else { sig }
        }
        fn id(&self) -> Vec<u8> {
            Sha256::digest(&self.key)[..16].to_vec()
        }
        fn hash(&self) -> [u8; 32] {
            Sha256::digest(&self.key).into()
        }
    }
    fn der(raw: &[u8]) -> Vec<u8> {
        let number = |n: &[u8]| {
            let n = &n[n.iter().take_while(|b| **b == 0).count()..];
            let sign = if n[0] > 127 { vec![0] } else { vec![] };
            [vec![2, (n.len() + sign.len()) as u8], sign, n.to_vec()].concat()
        };
        let both = [number(&raw[..32]), number(&raw[32..])].concat();
        [vec![0x30, both.len() as u8], both].concat()
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    fn wrap(head: &[u8], zip: &[u8]) -> Vec<u8> {
        [b"Cr24\x03\0\0\0", &(head.len() as u32).to_le_bytes()[..], head, zip].concat()
    }
    fn package(by: &[&Signer], id: &[u8], files: &[(&str, &str)]) -> Vec<u8> {
        let (zip, about) = (zip_of(files), field(1, id));
        let hash = Sha256::digest([b"CRX3 SignedData\0", &(about.len() as u32).to_le_bytes()[..], &about, &zip].concat());
        let mut head: Vec<u8> = by.iter().flat_map(|s| field(if s.ecdsa { 3 } else { 2 }, &[field(1, &s.key), field(2, &s.sign(&hash))].concat())).collect();
        head.extend(field(10000, &about));
        wrap(&head, &zip)
    }
    fn why(r: Result<Crx, String>) -> String {
        r.err().unwrap_or_else(|| "accepted".into())
    }
    /// A folder of its own for one test, gone afterwards.
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("oxide-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            Folder(d)
        }
        fn with(name: &str, manifest: &Value) -> Self {
            let d = Self::new(name);
            std::fs::create_dir_all(&d.0).unwrap();
            std::fs::write(d.0.join("manifest.json"), manifest.to_string()).unwrap();
            d
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unpacks_and_keeps_the_store_id() {
        let (dev, store) = (Signer::new(false), Signer::new(true));
        let man = r#"{"name":"__MSG_appName__","default_locale":"en","version":"1.2","manifest_version":3,
            "update_url":"x","action":{"default_popup":"/p.html"},"host_permissions":["<all_urls>","file:///*"],"permissions":["storage","tabs"]}"#;
        let raw = package(&[&store, &dev], &dev.id(), &[("manifest.json", man), ("_locales/en/messages.json", r#"{"appname":{"message":"Hi"}}"#), ("_metadata/v.json", "{}")]);
        let crx = check(&raw, Some(&store.hash())).unwrap();
        assert!(valid_id(&crx.id));
        let d = Folder::new("crx");
        unpack(&crx, &d.0).unwrap();
        let m = Manifest::read(&d.0).unwrap();
        assert_eq!((m.name.as_str(), m.version.as_str(), m.popup.as_deref()), ("Hi", "1.2", Some("p.html")));
        assert_eq!(m.permissions, ["Read and change all your data on all websites", "Read files on this computer that are opened in a tab", "See your browsing activity"]);
        assert_eq!(m.id.as_ref(), Some(&crx.id));
        assert!(!d.0.join("_metadata").exists() && unchanged(&m));
        let j = read_json(&d.0.join("manifest.json")).unwrap().0;
        assert_eq!(j["key"], B64.encode(&dev.key));
        assert_eq!(j["host_permissions"], json!(["<all_urls>"]));
        assert!(j.get("update_url").is_none());
        std::fs::write(d.0.join("manifest.json"), man.replace("tabs", "debugger")).unwrap();
        assert!(!unchanged(&m));
    }

    #[test]
    fn only_right_signatures_count() {
        let (dev, store, other) = (Signer::new(false), Signer::new(true), Signer::new(true));
        let files = [("manifest.json", "{}")];
        let good = package(&[&dev, &store], &dev.id(), &files);
        let store_key = Some(store.hash());
        let ask = |d: &[u8]| why(check(d, store_key.as_ref()));
        assert_eq!(ask(&good), "accepted");
        assert_eq!(ask(&package(&[&store, &other], &other.id(), &files)), "accepted"); // a developer may use ECDSA too
        for bits in [1024, 4096] {
            let old = Signer::sized(false, bits); // extensions keep the key of their first day
            assert_eq!(ask(&package(&[&old, &store], &old.id(), &files)), "accepted", "{bits}");
        }
        // The tests' own store cannot sign as the real one. Everything else must hold there as well.
        assert_eq!(why(check(&package(&[&dev], &dev.id(), &files), None)), "accepted");
        assert!(ask(&package(&[&dev], &dev.id(), &files)).contains("Chrome Web Store"));
        assert!(why(parse(&good)).contains("Chrome Web Store"), "the real store's key is not the one of this test");
        assert!(ask(&package(&[&store], &dev.id(), &files)).contains("maker"));
        assert!(ask(&package(&[&dev, &store], &[7; 16], &files)).contains("maker"));
        assert!(ask(&package(&[], &dev.id(), &files)).contains("maker"));
        // One changed bit anywhere after the length of the header, in a signature, a key, the id or the files.
        for at in (12..good.len()).step_by(37).chain([good.len() - 1]) {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert_ne!(ask(&bad), "accepted", "byte {at}");
            assert_ne!(why(check(&bad, None)), "accepted", "byte {at}");
        }
        // A wrong signature is refused even if the needed ones are there.
        let zip = zip_of(&files);
        let forged = [field(2, &[field(1, &Signer::new(false).key), field(2, &[1; 256])].concat()), good[12..good.len() - zip.len()].to_vec()].concat();
        assert!(ask(&wrap(&forged, &zip)).contains("changed"));
        // So are signatures that are missing: this is what Oxide used to take.
        let bare = [field(2, &field(1, &dev.key)), field(10000, &field(1, &dev.id()))].concat();
        assert!(why(check(&wrap(&bare, &zip), None)).contains("not signed"));
    }

    #[test]
    fn refuses_what_is_no_package() {
        let dev = Signer::new(false);
        let good = package(&[&dev], &dev.id(), &[("manifest.json", "{}")]);
        assert!(check(b"PK\x03\x04", None).is_err());
        assert!(check(b"Cr24\x03\0\0\0", None).is_err());
        assert!(check(b"Cr24\x03\0\0\0\xff\xff\xff\xff", None).is_err());
        assert!((0..good.len()).step_by(11).all(|n| check(&good[..n], None).is_err()));
        // Format 2 carries its key and an old kind of signature.
        let old = [b"Cr24\x02\0\0\0", &(dev.key.len() as u32).to_le_bytes()[..], &0u32.to_le_bytes(), &dev.key, &zip_of(&[("manifest.json", "{}")])].concat();
        assert!(why(check(&old, None)).contains("format 2"));
        for mark in [b"PK\x05\x06", b"PK\x06\x06", b"PK\x06\x07"] {
            let head = [field(4, mark), good[12..].to_vec()].concat();
            assert!(why(check(&wrap(&head, b""), None)).contains("damaged"));
        }
        assert_eq!(one(&[(1, b"a"), (2, b"b"), (1, b"c")], 1), None);
    }

    #[test]
    fn ecdsa_numbers() {
        let mut raw = [0; 64];
        (raw[31], raw[32]) = (5, 0x80);
        assert_eq!(plain_ecdsa(&der(&raw)), Some(raw));
        let ok = der(&[1; 64]);
        assert!(plain_ecdsa(&ok).is_some() && plain_ecdsa(&ok[..ok.len() - 1]).is_none() && plain_ecdsa(&[ok, vec![0]].concat()).is_none());
        assert!(plain_ecdsa(&[]).is_none() && plain_ecdsa(&[0x30, 0]).is_none() && plain_ecdsa(&[0x30, 2, 2, 200]).is_none());
        let long = [vec![0x30, 38, 2, 33], vec![1; 33], vec![2, 1, 1]].concat();
        assert!(plain_ecdsa(&long).is_none());
    }

    #[test]
    fn hostile_contents() {
        let d = Folder::new("evil");
        let try_it = |zip: &[u8]| {
            let r = unpack(&Crx { id: String::new(), key: vec![1], zip }, &d.0);
            let _ = std::fs::remove_dir_all(&d.0);
            r.err().unwrap_or_default()
        };
        assert!(try_it(&zip_of(&[("../evil.txt", "x")])).contains("unsafe"));
        for m in ["[]", "7", "\"x\"", "null"] {
            assert!(try_it(&zip_of(&[("manifest.json", m)])).contains("not valid"), "{m}");
        }
        assert!(try_it(&b"PK\x01\x02".repeat(MAX_FILES + 1)).contains("too many files"));
        assert!(try_it(b"no zip").contains("Could not unpack"));
    }

    #[test]
    fn versions_and_locales() {
        for (a, b) in [("1.10.2", "1.9"), ("2", "1.99.99.99"), ("1.0.1", "1.0"), ("4294967295", "9")] {
            assert!(version(a) > version(b) && version(b).is_some(), "{a} {b}");
        }
        assert_eq!(version("1.0"), version("1.0.0.0"));
        for bad in ["", "1.", ".1", "1.2.3.4.5", "1.-2", "+1", "1.x", "4294967296", "..\\..\\x", "C:\\x", "\\\\host\\share", "1 ", "00000000001"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        let d = Folder::with("locale", &json!({"name": "__MSG_n__", "version": "1", "default_locale": "en"}));
        std::fs::create_dir_all(d.0.join("_locales/en")).unwrap();
        std::fs::write(d.0.join("_locales/en/messages.json"), r#"{"n":{"message":"Found"}}"#).unwrap();
        std::fs::write(d.0.join("messages.json"), r#"{"n":{"message":"Outside"}}"#).unwrap();
        assert_eq!(Manifest::read(&d.0).unwrap().name, "Found");
        for l in ["\\\\host\\share", "//host/share", "C:\\x", "..", "..\\..", "en/../..", "", "aaaaaaaaaaaaaaaaaaaaa"] {
            std::fs::write(d.0.join("manifest.json"), json!({"name": "__MSG_n__", "version": "1", "default_locale": l}).to_string()).unwrap();
            assert_eq!(Manifest::read(&d.0).unwrap().name, "n", "{l}");
        }
        std::fs::write(d.0.join("manifest.json"), json!({"name": "x", "version": "..\\x"}).to_string()).unwrap();
        assert!(Manifest::read(&d.0).unwrap_err().contains("version"));
    }

    #[test]
    fn manifests() {
        let icon = |size: usize| {
            let d = Folder::with("icon", &json!({"name": format!("A\u{202e}b\u{200b}\n{}", "x".repeat(100)), "description": "d ".repeat(200), "version": "1", "icons": {"16": "i.png"}}));
            std::fs::write(d.0.join("i.png"), vec![0; size]).unwrap();
            Manifest::read(&d.0).unwrap()
        };
        assert!(icon(1 << 20).icon.is_some() && icon((1 << 20) + 1).icon.is_none());
        let m = icon(1);
        assert!(m.name.starts_with("Ab xxx") && m.name.chars().count() == 75 && m.name.ends_with('…'));
        assert!(m.description.chars().count() <= 132);
        for bad in [json!([]), json!(3), json!({"version": "1"}), json!({"name": "\u{202e}", "version": "1"})] {
            assert!(Manifest::read(&Folder::with("bad", &bad).0).is_err(), "{bad}");
        }
        // The id Chromium makes from a key, plain or as a PEM text.
        let key = Signer::new(false);
        let id = |k: Value| Manifest::read(&Folder::with("key", &json!({"name": "x", "version": "1", "key": k})).0).map(|m| m.id);
        let text = B64.encode(&key.key);
        let want = Ok(Some(id_from_hash(&key.id())));
        assert_eq!(id(json!(text)), want);
        assert_eq!(id(json!(format!("-----BEGIN PUBLIC KEY-----\n{}\n{}\n-----END PUBLIC KEY-----\n", &text[..64], &text[64..]))), want);
        assert!(id(json!("###")).is_err() && id(json!(5)).is_err() && id(json!("")).is_err() && id(json!("-----BEGIN x")).is_err());
        assert_eq!(Manifest::read(&Folder::with("nokey", &json!({"name": "x", "version": "1"})).0).unwrap().id, None);
    }

    #[test]
    fn store_extensions_lose_file_addresses() {
        let mut m = json!({"manifest_version": 3, "permissions": ["tabs", "file:///*"], "host_permissions": ["FILE:///C:/*", "https://a.com/*"], "optional_host_permissions": ["file:///*"],
            "content_scripts": [{"matches": ["file:///*"]}, {"matches": ["file:///*", "<all_urls>"]}], "content_security_policy": {"sandbox": "sandbox allow-scripts; connect-src file: https:"}});
        keep_from_files(m.as_object_mut().unwrap());
        assert_eq!((&m["permissions"], &m["host_permissions"], &m["optional_host_permissions"]), (&json!(["tabs"]), &json!(["https://a.com/*"]), &json!([])));
        assert_eq!(m["content_scripts"], json!([{"matches": ["<all_urls>"]}]));
        let p = m["content_security_policy"]["extension_pages"].as_str().unwrap();
        assert!(p.starts_with("script-src 'self'; object-src 'self'; connect-src 'self' http:") && p.contains("; frame-src 'self'") && !p.contains("file:"), "{p}");
        assert!(m["content_security_policy"]["sandbox"].as_str().unwrap().starts_with("sandbox allow-scripts; connect-src https:; frame-src"));
        assert!(!reads_files(&m) && reads_files(&json!({"manifest_version": 3})) && reads_files(&json!({"manifest_version": 3, "content_security_policy": p})));
        // What an extension says itself stays, except for files.
        assert_eq!(without_files("default-src 'self' file:///C:/;"), "default-src 'self'");
        assert_eq!(without_files("connect-src *; child-src 'none'; object-src 'none'"), "connect-src *; child-src 'none'; object-src 'none'");
        let mut old = json!({"manifest_version": 2, "content_security_policy": "script-src 'self'"});
        keep_from_files(old.as_object_mut().unwrap());
        assert!(old["content_security_policy"].as_str().unwrap().contains("connect-src 'self' http:") && !reads_files(&old));
    }

    #[test]
    fn reads_the_update_answer() {
        let (a, b, c, d) = ("cjpalhdlnbpafiamejdnhcphjbkeiagm", "ddkjiahejlhfcafbddmgiahcphecmpfh", "klbibkeccnjlkjkiokjodocebajanakg", "aaaabbbbccccddddeeeeffffgggghhhh");
        // The third is what the store really answers for an extension it removed as malware, the last for one it does not have.
        let xml = format!(r#"<?xml version="1.0"?><gupdate protocol="2.0"><daystart elapsed_days="1"/><app appid="{a}" cohort="" status="ok">
            <updatecheck codebase="https://x/y.crx" size="1" status="ok" version="1.70.2"/></app><app appid="{b}" status="ok"><updatecheck status="noupdate"/></app>
            <app appid="{c}" cohort="" cohortname="" status="ok"><updatecheck _esbAllowlist="false" _malware="true" status="noupdate"/></app><app appid="{d}" status="error-unknownApplication"/></gupdate>"#);
        let news = |id: &str, version: Option<&str>, mark| News { id: id.into(), version: version.map(Into::into), mark };
        assert_eq!(read_updates(&xml), [news(a, Some("1.70.2"), None), news(b, None, None), news(c, None, Some(Mark::Malware)), news(d, None, Some(Mark::Gone))]);
        let marked = |m: &str| read_updates(&format!(r#"<app appid="{a}" status="ok"><updatecheck {m} status="ok" version="2"/></app>"#))[0].mark;
        assert_eq!(marked(r#"_policy_violation="true""#), Some(Mark::Policy));
        assert_eq!(marked(r#"_malware="false" _potentially_uws="true""#), Some(Mark::Unwanted));
        assert_eq!(marked(r#"_malware="false""#), None);
        assert!(read_updates("<html>").is_empty() && read_updates(r#"<app appid="../x" status="ok">"#).is_empty());
    }

    fn texts(p: Value) -> Vec<String> {
        describe(&asks(&json!({"permissions": p})), false).into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn updates_that_want_more_are_noticed() {
        let m = |p: Value| asks(&json!({"permissions": p, "content_scripts": [{"matches": ["https://a.com/*"]}]}));
        let had = m(json!(["storage", "tabs", "https://b.com/*"]));
        assert_eq!(had, ["https://a.com/*", "https://b.com/*", "storage", "tabs"]);
        assert!(!wants_more(&had, &m(json!(["tabs", "alarms", "scripting"]))));
        assert!(wants_more(&had, &m(json!(["webNavigation"])))); // the prompt would use the same words for this one
        assert!(wants_more(&had, &m(json!(["privacy"]))));
        assert!(wants_more(&had, &m(json!([{"socket": ["*"]}]))));
        assert!(wants_more(&had, &m(json!(["https://mail.google.com/*"]))));
        let all = m(json!(["<all_urls>"]));
        assert!(!wants_more(&all, &m(json!(["https://mail.google.com/*"]))));
        assert!(wants_more(&all, &m(json!(["cookies"]))) && wants_more(&all, &m(json!(["file:///*"]))));
        // Agreeing to some sites is not agreeing to all.
        assert!(wants_more(&m(json!(["*://*.com/*"])), &m(json!(["https://b.org/*"]))));
        assert!(wants_more(&m(json!(["http://*/*"])), &m(json!(["https://bank.com/*"]))));
        assert!(wants_more(&m(json!(["*://*/*"])), &all) && !wants_more(&m(json!(["http://*/*", "https://*/*"])), &m(json!(["*://b.org/*"]))));

        let man = |p: Value| Manifest::read(&Folder::with("lines", &json!({"name": "x", "version": "1", "permissions": p})).0).unwrap();
        let lines = man(json!(["tabs", "https://a.com/*", "https://b.com/*", "bookmarks"])).lines(Some(&man(json!(["tabs", "https://a.com/*"]))));
        let short: Vec<(&str, bool)> = lines.iter().map(|l| (l.text.as_str(), l.new)).collect();
        assert_eq!(short, [("Read and change your data on b.com", true), ("Read and change your bookmarks", true), ("Read and change your data on a.com", false), ("See your browsing activity", false)]);
        assert!(man(json!(["tabs"])).lines(None).iter().all(|l| !l.new));
    }

    #[test]
    fn permissions_in_words() {
        const ALL: &str = "Read and change all your data on all websites";
        for all in ["*://*:*/*", "https://*:443/*", "*://*.com/*", "*://*.co.uk/*", "http://*/*", "*://*/*"] {
            assert_eq!(texts(json!([all])), [ALL], "{all}");
        }
        assert_eq!(texts(json!(["<all_urls>"])), [ALL, "Read files on this computer that are opened in a tab"]);
        assert_eq!(texts(json!(["*://*.github.io/*", "https://[::1]:80/*", "https://a.b.com:8443/x", "ws://c.d/*"])), ["Read and change your data on [::1], a.b.com, c.d, github.io"]);
        assert_eq!(texts(json!(["file:///*"])), ["Read files on this computer that are opened in a tab"]);
        assert_eq!(texts(json!(["storage", "chrome://favicon/"])), [""; 0]);
        assert_eq!(texts(json!(["audio\u{202e}", {"usbDevices": []}])), ["Use the permission “audio”", "Use the permission “usbDevices”"]);
        assert_eq!(texts(json!(["privacy"])).len(), 1);
        let many = describe(&(1..=9).map(|n| format!("https://s{n}.com/*")).collect::<Vec<_>>(), false);
        assert_eq!((many[0].text.as_str(), many[0].sites.len()), ("Read and change your data on s1.com, s2.com, s3.com, s4.com and 5 more", 9));
        let m = Manifest::read(&Folder::with("later", &json!({"name": "x", "version": "1", "permissions": ["tabs"], "optional_permissions": ["tabs", "history", "alarms"], "optional_host_permissions": ["<all_urls>"]})).0).unwrap();
        assert_eq!(m.permissions, ["See your browsing activity"]);
        assert_eq!(m.later, [ALL, "Read files on this computer", "Read and change your browsing history"]);
    }

    #[test]
    fn store_addresses() {
        let id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
        assert_eq!(store_id(&format!("https://chromewebstore.google.com/detail/ublock-origin/{id}?hl=en")).as_deref(), Some(id));
        assert_eq!(store_id(&format!("https://chromewebstore.google.com/detail/{}/{id}/reviews", "a".repeat(32))).as_deref(), Some(id));
        assert_eq!(store_id(&format!("https://evil.com/detail/x/{id}")), None);
        assert_eq!(store_id("https://chromewebstore.google.com/category/extensions"), None);
    }
}
