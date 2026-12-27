const ICON: &str = "../desktop/src-tauri/icons/icon.ico";
/// `asInvoker` because Feiye installs for the current user, version 6 for the progress dialog.
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        tauri_winres::WindowsResource::new()
            .set_icon_with_id(ICON, "1")
            .set_manifest(MANIFEST)
            .set("ProductName", "Feiye")
            .set("FileDescription", "Feiye Setup")
            .set("LegalCopyright", "Feiye contributors")
            .compile()
            .expect("the icon and manifest are added");
    }
}
