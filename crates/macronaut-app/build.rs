// SPDX-License-Identifier: GPL-3.0-or-later
//! Gives `Macronaut.exe` what Windows reads from a program file: the
//! version (Explorer's Details tab, the installer and winget compare it),
//! the icon, and a manifest that makes the window sharp on every monitor,
//! draws modern common controls, never asks for elevation and accepts long
//! paths.

use std::io;

/// The application manifest.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="gtjevptje.Macronaut" version="{VERSION}" processorArchitecture="*"/>
  <description>Macronaut</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

/// `2.5.0` as the four numbers of a Windows version, the last one 0.
fn four_part(version: &str) -> [u16; 4] {
    let mut parts = [0u16; 4];
    let core = version.split(['-', '+']).next().unwrap_or(version);
    for (slot, p) in parts.iter_mut().take(3).zip(core.split('.')) {
        *slot = p.parse().unwrap_or(0);
    }
    parts
}

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/macronaut.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let [a, b, c, d] = four_part(&version);
    let dotted = format!("{a}.{b}.{c}.{d}");
    let packed = (u64::from(a) << 48) | (u64::from(b) << 32) | (u64::from(c) << 16) | u64::from(d);

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/macronaut.ico")
        .set_language(0x0409)
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed)
        // The strings read like the 2.x builds' ("2.5.0"); the numeric
        // fields above carry all four parts for the installer and winget.
        .set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set("ProductName", "Macronaut")
        .set("FileDescription", "Macronaut — input automation")
        .set("CompanyName", "Macronaut")
        .set("LegalCopyright", "© 2026 gtjevptje. GPL-3.0-or-later.")
        .set("InternalName", "Macronaut")
        .set("OriginalFilename", "Macronaut.exe")
        .set_manifest(&MANIFEST.replace("{VERSION}", &dotted));
    res.compile()
}
