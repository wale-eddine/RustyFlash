if std::env::var_os("CARGO_CFG_TEST").is_none() {
    fn main() {
        println!("cargo:rerun-if-changed=../../assets/icon.ico");
        #[cfg(target_os = "windows")]
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../../assets/icon.ico");
            res.set_manifest(
                r#"
    <assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
      <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
        <security>
          <requestedPrivileges>
            <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
          </requestedPrivileges>
        </security>
      </trustInfo>
    </assembly>
    "#,
            );
            res.compile()
                .expect("failed to compile Windows icon and UAC manifest");
        }
    }
}
