use crate::encoder::ffmpeg_hw::find_ffmpeg_exe;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportPreset {
    CreatorUpload,
    SmallShareText,
    SmallShareMixed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub output_path: String,
    pub size_bytes: u64,
    pub duration_secs: f64,
}

/// Stage 2 post-recording export: shrinks a recorded master without modifying or deleting it.
pub fn export_recording(master_path: &Path, preset: ExportPreset) -> Result<ExportResult> {
    let ffmpeg = find_ffmpeg_exe().ok_or_else(|| anyhow!("ffmpeg.exe not found for export"))?;
    if !master_path.exists() {
        return Err(anyhow!("Master file does not exist"));
    }

    let stem = master_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("recording");
    let parent = master_path
        .parent()
        .unwrap_or_else(|| Path::new("."));

    let (suffix, ext, v_args): (&str, &str, Vec<&str>) = match preset {
        ExportPreset::CreatorUpload => (
            "creator",
            "mp4",
            vec![
                "-c:v", "h264_qsv", "-global_quality", "20", "-pix_fmt", "nv12",
                "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv",
                "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart",
            ],
        ),
        ExportPreset::SmallShareText => (
            "small_text",
            "mkv",
            vec![
                "-c:v", "libsvtav1", "-preset", "6", "-crf", "26",
                "-svtav1-params", "scm=1", "-pix_fmt", "yuv420p",
                "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv",
                "-c:a", "libopus", "-b:a", "96k",
            ],
        ),
        ExportPreset::SmallShareMixed => (
            "small_mixed",
            "mkv",
            vec![
                "-c:v", "libsvtav1", "-preset", "6", "-crf", "26",
                "-svtav1-params", "scm=2", "-pix_fmt", "yuv420p",
                "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv",
                "-c:a", "libopus", "-b:a", "96k",
            ],
        ),
    };

    let out_path: PathBuf = parent.join(format!("{stem}_{suffix}.{ext}"));

    let mut args = vec!["-hide_banner", "-y", "-i", master_path.to_str().unwrap_or("")];
    args.extend(v_args);
    args.push(out_path.to_str().unwrap_or(""));

    let out = Command::new(&ffmpeg)
        .args(&args)
        .output()
        .context("spawn ffmpeg export")?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!(
            "Export failed ({}): {}",
            out.status,
            stderr.lines().last().unwrap_or("")
        ));
    }

    let size_bytes = std::fs::metadata(&out_path)?.len();
    if size_bytes < 1024 {
        return Err(anyhow!("Exported file is unexpectedly small"));
    }

    Ok(ExportResult {
        output_path: out_path.to_string_lossy().to_string(),
        size_bytes,
        duration_secs: 0.0,
    })
}
