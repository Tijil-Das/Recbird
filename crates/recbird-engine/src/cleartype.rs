use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, FE_FONTSMOOTHINGCLEARTYPE, FE_FONTSMOOTHINGSTANDARD,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETFONTSMOOTHING, SPI_GETFONTSMOOTHINGTYPE,
    SPI_SETFONTSMOOTHING, SPI_SETFONTSMOOTHINGTYPE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontSmoothingBackup {
    pub enabled: bool,
    pub smoothing_type: u32,
}

pub fn get_current_font_smoothing() -> FontSmoothingBackup {
    let mut enabled: i32 = 0;
    let mut sm_type: u32 = FE_FONTSMOOTHINGCLEARTYPE;
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETFONTSMOOTHING,
            0,
            Some(&mut enabled as *mut i32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let _ = SystemParametersInfoW(
            SPI_GETFONTSMOOTHINGTYPE,
            0,
            Some(&mut sm_type as *mut u32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    FontSmoothingBackup {
        enabled: enabled != 0,
        smoothing_type: sm_type,
    }
}

pub fn apply_grayscale_font_smoothing(backup_path: &Path) -> anyhow::Result<()> {
    let prev = get_current_font_smoothing();
    if let Some(parent) = backup_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Persist backup BEFORE modifying system settings so a crash can always restore it
    if !backup_path.exists() {
        std::fs::write(backup_path, serde_json::to_string_pretty(&prev)?)?;
    }

    let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    unsafe {
        SystemParametersInfoW(SPI_SETFONTSMOOTHING, 1, None, flags)?;
        SystemParametersInfoW(
            SPI_SETFONTSMOOTHINGTYPE,
            0,
            Some(FE_FONTSMOOTHINGSTANDARD as usize as *mut _),
            flags,
        )?;
    }
    tracing::info!(
        "Switched system font smoothing to grayscale (previous enabled={}, type={})",
        prev.enabled,
        prev.smoothing_type
    );
    Ok(())
}

pub fn restore_font_smoothing_if_backed_up(backup_path: &Path) {
    if !backup_path.exists() {
        return;
    }
    let Ok(raw) = std::fs::read_to_string(backup_path) else {
        return;
    };
    let Ok(prev) = serde_json::from_str::<FontSmoothingBackup>(&raw) else {
        return;
    };

    let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETFONTSMOOTHING,
            if prev.enabled { 1 } else { 0 },
            None,
            flags,
        );
        let _ = SystemParametersInfoW(
            SPI_SETFONTSMOOTHINGTYPE,
            0,
            Some(prev.smoothing_type as usize as *mut _),
            flags,
        );
    }
    let _ = std::fs::remove_file(backup_path);
    tracing::info!(
        "Restored system font smoothing (enabled={}, type={})",
        prev.enabled,
        prev.smoothing_type
    );
}

pub fn default_cleartype_backup_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("com.recbird.desktop")
        .join("cleartype_backup.json")
}
