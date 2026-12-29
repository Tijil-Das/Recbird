use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LATEST_MANIFEST_URL: &str =
    "https://github.com/Tijil-Das/Recbird/releases/latest/download/latest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub url: String,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub notes: Option<String>,
    pub download_url: Option<String>,
}

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

#[tauri::command]
pub fn check_for_updates() -> Result<UpdateCheckResult, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         $ProgressPreference = 'SilentlyContinue'; \
         (Invoke-WebRequest -Uri '{}' -UseBasicParsing -TimeoutSec 15).Content",
        LATEST_MANIFEST_URL
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run update check: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Could not fetch update manifest: {}", err.trim()));
    }

    let body = String::from_utf8_lossy(&output.stdout);
    let manifest: UpdateManifest = serde_json::from_str(body.trim())
        .map_err(|e| format!("Invalid update manifest JSON: {e}"))?;

    let update_available = parse_semver(&manifest.version) > parse_semver(&current);

    Ok(UpdateCheckResult {
        current_version: current,
        latest_version: manifest.version,
        update_available,
        notes: manifest.notes,
        download_url: if update_available {
            Some(manifest.url)
        } else {
            None
        },
    })
}

#[tauri::command]
pub fn download_and_install_update(download_url: String) -> Result<(), String> {
    if !download_url.starts_with("https://github.com/Tijil-Das/Recbird/") {
        return Err("Untrusted update download URL".to_string());
    }

    let dest = std::env::temp_dir().join("Recbird-setup.exe");
    let dest_str = dest.to_string_lossy().replace('\'', "''");
    let url_str = download_url.replace('\'', "''");

    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         $ProgressPreference = 'SilentlyContinue'; \
         Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing -TimeoutSec 180",
        url_str, dest_str
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to download installer: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Download failed: {}", err.trim()));
    }

    Command::new(&dest)
        .spawn()
        .map_err(|e| format!("Failed to launch installer: {e}"))?;

    Ok(())
}
