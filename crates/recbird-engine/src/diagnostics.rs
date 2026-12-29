use serde::{Deserialize, Serialize};
use std::path::Path;
pub use tracing_appender::non_blocking::WorkerGuard as LogGuard;
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

/// Initializes rotating structured logging to `log_dir/recbird.log`.
/// Never logs screen content or sensitive user media.
pub fn init_logging(log_dir: &Path) -> Option<LogGuard> {
    let _ = std::fs::create_dir_all(log_dir);
    let file_appender = tracing_appender::rolling::daily(log_dir, "recbird.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,recbird_engine=debug,recbird=debug"));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_writer(non_blocking).with_ansi(false))
        .try_init();

    Some(guard)
}

/// Returns free bytes available on the drive containing `path`.
pub fn get_disk_free_bytes(path: &Path) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let check_path = if path.exists() {
        path.to_path_buf()
    } else if let Some(p) = path.parent() {
        p.to_path_buf()
    } else {
        Path::new("C:\\").to_path_buf()
    };

    let wide: Vec<u16> = check_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_avail = 0u64;
    unsafe {
        if GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_avail),
            None,
            None,
        )
        .is_ok()
        {
            return free_avail;
        }
    }
    0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerRecordingReport {
    pub output_path: String,
    pub gpu_name: String,
    pub gpu_driver: String,
    pub encoder_name: String,
    pub is_fallback: bool,
    pub fallback_reason: Option<String>,
    pub applied_options: String,
    pub rejected_options: String,
    pub capture_size: String,
    pub encode_size: String,
    pub pixel_format: String,
    pub color_tags: String,
    pub target_fps: u32,
    pub encoded_frames: u64,
    pub dropped_frames: u64,
    pub bytes_written: u64,
    pub elapsed_ms: u64,
    pub avg_bitrate_kbps: u64,
    pub mb_per_min: f64,
    pub ffprobe_output: String,
}

pub fn query_primary_gpu_info() -> (String, String) {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

    fn read_reg_sz(subkey: windows::core::PCWSTR, value: windows::core::PCWSTR) -> Option<String> {
        let mut buf = [0u16; 256];
        let mut size = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                subkey,
                value,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        };
        if status.is_ok() && size >= 2 {
            let chars = (size as usize / 2).saturating_sub(1);
            Some(String::from_utf16_lossy(&buf[..chars]))
        } else {
            None
        }
    }

    let subkey = w!(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000");
    let name = read_reg_sz(subkey, w!("DriverDesc")).unwrap_or_else(|| "Unknown GPU".into());
    let drv = read_reg_sz(subkey, w!("DriverVersion")).unwrap_or_else(|| "Unknown".into());
    (name, drv)
}

pub fn run_ffprobe_summary(video_path: &Path) -> String {
    let candidates = [
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("ffmpeg").join("ffprobe.exe"))),
        Some(Path::new("C:\\ffmpeg\\bin\\ffprobe.exe").to_path_buf()),
    ];
    let Some(ffprobe) = candidates.into_iter().flatten().find(|p| p.exists()) else {
        return "ffprobe.exe not found".to_string();
    };
    match std::process::Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=index,codec_type,codec_name,profile,width,height,pix_fmt,color_space,color_primaries,color_transfer,color_range,r_frame_rate,avg_frame_rate",
            "-show_entries",
            "format=duration,size,bit_rate",
            video_path.to_str().unwrap_or(""),
        ])
        .output()
    {
        Ok(out) => {
            let s = String::from_utf8_lossy(&out.stdout).to_string();
            let e = String::from_utf8_lossy(&out.stderr).to_string();
            if s.is_empty() { e } else { s }
        }
        Err(e) => format!("ffprobe error: {e}"),
    }
}

pub fn write_per_recording_log(video_path: &Path, report: &PerRecordingReport) {
    let log_path = video_path.with_extension("log.txt");
    let text = format!(
        "=== Recbird Recording Report ===\n\
        Output: {}\n\
        GPU: {} ({})\n\
        Encoder: {} (fallback={}, reason={})\n\
        Applied Options: {}\n\
        Rejected/Ignored Options: {}\n\
        Capture Size: {}\n\
        Encode Size: {}\n\
        Pixel Format: {}\n\
        Color Tags: {}\n\
        Target FPS: {}\n\
        Encoded Frames: {}\n\
        Dropped Frames: {}\n\
        Duration: {:.2}s\n\
        Size: {} bytes ({:.2} MB/min)\n\
        Avg Bitrate: {} kbps\n\
        \n--- ffprobe ---\n{}\n",
        report.output_path,
        report.gpu_name,
        report.gpu_driver,
        report.encoder_name,
        report.is_fallback,
        report.fallback_reason.as_deref().unwrap_or("none"),
        report.applied_options,
        report.rejected_options,
        report.capture_size,
        report.encode_size,
        report.pixel_format,
        report.color_tags,
        report.target_fps,
        report.encoded_frames,
        report.dropped_frames,
        report.elapsed_ms as f64 / 1000.0,
        report.bytes_written,
        report.mb_per_min,
        report.avg_bitrate_kbps,
        report.ffprobe_output,
    );
    let _ = std::fs::write(log_path, text);
}
