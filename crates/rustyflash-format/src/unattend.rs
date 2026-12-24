use serde::{Deserialize, Serialize};

/// Clean-room configuration for generating a Windows 11 `autounattend.xml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnattendConfig {
    /// Bypass TPM 2.0, Secure Boot, and 4 GB RAM checks via `LabConfig` registry keys.
    pub bypass_requirements: bool,
    /// Bypass Microsoft Account requirement (`OOBE\BypassNRO = 1`).
    pub bypass_microsoft_account: bool,
    /// Optional local administrator account name.
    pub local_username: Option<String>,
    /// Apply OOBE privacy defaults (`ProtectYourPC = 3`, hide EULA/online/wireless prompts).
    pub disable_telemetry_privacy: bool,
}

impl Default for UnattendConfig {
    fn default() -> Self {
        Self {
            bypass_requirements: true,
            bypass_microsoft_account: true,
            local_username: Some("rusty".to_string()),
            disable_telemetry_privacy: true,
        }
    }
}

/// Strictly escape XML character data so user-supplied usernames cannot break
/// or inject elements into `autounattend.xml`.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Generate a deterministic, schema-valid Windows 11 `autounattend.xml`.
pub fn generate_autounattend_xml(cfg: &UnattendConfig) -> String {
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    xml.push_str("<unattend xmlns=\"urn:schemas-microsoft-com:unattend\">\n");

    if cfg.bypass_requirements {
        xml.push_str("  <settings pass=\"windowsPE\">\n");
        xml.push_str("    <component name=\"Microsoft-Windows-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\n");
        xml.push_str("      <RunSynchronous>\n");
        let keys = [
            (1, "BypassTPMCheck"),
            (2, "BypassSecureBootCheck"),
            (3, "BypassRAMCheck"),
        ];
        for (order, key) in keys {
            xml.push_str("        <RunSynchronousCommand wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n");
            xml.push_str(&format!("          <Order>{order}</Order>\n"));
            xml.push_str(&format!(
                "          <Path>reg add HKLM\\SYSTEM\\Setup\\LabConfig /v {key} /t REG_DWORD /d 1 /f</Path>\n"
            ));
            xml.push_str("        </RunSynchronousCommand>\n");
        }
        xml.push_str("      </RunSynchronous>\n");
        xml.push_str("    </component>\n");
        xml.push_str("  </settings>\n");
    }

    if cfg.bypass_microsoft_account {
        xml.push_str("  <settings pass=\"specialize\">\n");
        xml.push_str("    <component name=\"Microsoft-Windows-Deployment\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\n");
        xml.push_str("      <RunSynchronous>\n");
        xml.push_str("        <RunSynchronousCommand wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n");
        xml.push_str("          <Order>1</Order>\n");
        xml.push_str("          <Path>reg add HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path>\n");
        xml.push_str("        </RunSynchronousCommand>\n");
        xml.push_str("      </RunSynchronous>\n");
        xml.push_str("    </component>\n");
        xml.push_str("  </settings>\n");
    }

    let trimmed_user = cfg
        .local_username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty());

    if cfg.disable_telemetry_privacy || trimmed_user.is_some() {
        xml.push_str("  <settings pass=\"oobeSystem\">\n");
        xml.push_str("    <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\n");

        if cfg.disable_telemetry_privacy {
            xml.push_str("      <OOBE>\n");
            xml.push_str("        <HideEULAPage>true</HideEULAPage>\n");
            xml.push_str("        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\n");
            xml.push_str("        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>\n");
            xml.push_str("        <ProtectYourPC>3</ProtectYourPC>\n");
            xml.push_str("      </OOBE>\n");
        }

        if let Some(username) = trimmed_user {
            let escaped = escape_xml(username);
            xml.push_str("      <UserAccounts>\n");
            xml.push_str("        <LocalAccounts>\n");
            xml.push_str("          <LocalAccount wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n");
            xml.push_str(&format!("            <Name>{escaped}</Name>\n"));
            xml.push_str(&format!(
                "            <DisplayName>{escaped}</DisplayName>\n"
            ));
            xml.push_str("            <Group>Administrators</Group>\n");
            xml.push_str("            <Password>\n");
            xml.push_str("              <Value></Value>\n");
            xml.push_str("              <PlainText>true</PlainText>\n");
            xml.push_str("            </Password>\n");
            xml.push_str("          </LocalAccount>\n");
            xml.push_str("        </LocalAccounts>\n");
            xml.push_str("      </UserAccounts>\n");
        }

        xml.push_str("    </component>\n");
        xml.push_str("  </settings>\n");
    }

    xml.push_str("</unattend>\n");
    xml
}
