use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordingItem {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_epoch_ms: u64,
    pub extension: String,
    pub needs_repair: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkerRecord {
    pub timestamp_ms: u64,
    pub label: String,
}

pub fn write_markers_sidecar(video_path: &Path, markers: &[MarkerRecord]) -> Result<()> {
    if markers.is_empty() {
        return Ok(());
    }
    let sidecar = video_path.with_extension("markers.json");
    let json = serde_json::to_string_pretty(markers)?;
    std::fs::write(sidecar, json)?;
    Ok(())
}

pub fn list_recordings_in_dir(dir: &Path) -> Vec<RecordingItem> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "mkv" | "mp4" | "webm") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified_epoch_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let needs_repair = if ext == "mkv" {
            is_mkv_unfinalized(&path).unwrap_or(false)
        } else {
            false
        };

        items.push(RecordingItem {
            path: path.to_string_lossy().to_string(),
            file_name: path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string(),
            size_bytes: meta.len(),
            modified_epoch_ms,
            extension: ext,
            needs_repair,
        });
    }
    items.sort_by(|a, b| b.modified_epoch_ms.cmp(&a.modified_epoch_ms));
    items
}

/// Checks if an MKV file has an unknown Segment size (`0x01FFFFFFFFFFFFFF`), indicating
/// an unfinalized recording after a crash or process kill.
pub fn is_mkv_unfinalized(path: &Path) -> Result<bool> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; 4096];
    let n = f.read(&mut buf)?;
    let slice = &buf[..n];
    if let Some(pos) = slice.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]) {
        if pos + 12 <= slice.len() {
            let size_bytes = &slice[pos + 4..pos + 12];
            return Ok(size_bytes == [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        }
    }
    Ok(false)
}

/// Repairs an unfinalized MKV file in-place by patching its Segment size to match the actual file length.
pub fn repair_mkv_in_place(path: &Path) -> Result<bool> {
    let mut f = OpenOptions::new().read(true).write(true).open(path)?;
    let file_len = f.metadata()?.len();
    let mut buf = vec![0u8; 4096];
    let n = f.read(&mut buf)?;
    let slice = &buf[..n];
    let Some(pos) = slice.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]) else {
        return Err(anyhow!("Not a valid Matroska Segment"));
    };
    if pos + 12 > slice.len() {
        return Err(anyhow!("Truncated Matroska header"));
    }
    let size_bytes = &slice[pos + 4..pos + 12];
    if size_bytes != [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF] {
        return Ok(false);
    }
    let seg_data_start = (pos + 12) as u64;
    let seg_size = file_len.saturating_sub(seg_data_start);
    let patched = (seg_size | 0x0100_0000_0000_0000).to_be_bytes();
    f.seek(SeekFrom::Start((pos + 4) as u64))?;
    f.write_all(&patched)?;
    f.flush()?;
    Ok(true)
}

pub fn rename_recording_file(old_path: &Path, new_stem: &str) -> Result<PathBuf> {
    let parent = old_path
        .parent()
        .ok_or_else(|| anyhow!("Missing parent directory"))?;
    let ext = old_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mkv");
    let clean = crate::naming::sanitize_filename_component(new_stem);
    let target = parent.join(format!("{clean}.{ext}"));
    if target.exists() {
        return Err(anyhow!("A file with that name already exists"));
    }
    std::fs::rename(old_path, &target)?;
    Ok(target)
}
