fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        // Let MSVC generate a single manifest instead of adding a second
        // RT_MANIFEST resource alongside the linker's default manifest.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bin=rustyflash-app=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-bin=rustyflash-app=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'"
            );
        } else {
            res.set_manifest(
                r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
    </requestedPrivileges></security>
  </trustInfo>
</assembly>"#,
            );
        }
        res.compile()
            .expect("failed to compile Windows icon and UAC manifest");
    }
}
