//! The icon, the manifest and the version of the browser this setup belongs to.
fn main() {
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-changed=../assets/oxide.ico");
    println!("cargo:rerun-if-changed=../assets/oxide-256.png");
    // A setup runs from Downloads, where a page may have put a file with the name of a Windows library.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    let main = std::fs::read_to_string("../Cargo.toml").expect("the installer lies in the browser's own folder");
    let version = main.lines().find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"')).expect("a version");
    println!("cargo:rustc-env=OXIDE_VERSION={version}");
    let n: Vec<u64> = version.split('.').map(|p| p.parse().expect("a version of three numbers")).collect();
    let packed = n[0] << 48 | n[1] << 32 | n[2] << 16;
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../assets/oxide.ico").set("ProductName", "Oxide").set("FileDescription", "Oxide Setup").set("ProductVersion", version).set("FileVersion", version);
    res.set_version_info(winresource::VersionInfo::FILEVERSION, packed).set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>"#,
    );
    res.compile().expect("the Windows SDK resource compiler is needed");
}
