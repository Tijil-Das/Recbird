use crate::config::{QualityPreset, VideoCodec};
use anyhow::{anyhow, Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Intel,
    Amd,
    Other,
}

pub fn detect_gpu_vendor() -> GpuVendor {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            if let Ok(adapter) = factory.EnumAdapters1(0) {
                if let Ok(desc) = adapter.GetDesc1() {
                    return match desc.VendorId {
                        0x10DE => GpuVendor::Nvidia,
                        0x8086 => GpuVendor::Intel,
                        0x1002 => GpuVendor::Amd,
                        _ => GpuVendor::Other,
                    };
                }
            }
        }
    }
    GpuVendor::Other
}

/// Locates `ffmpeg.exe` (preferring an LGPL build bundled in `<exe_dir>/ffmpeg/`).
pub fn find_ffmpeg_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("ffmpeg").join("ffmpeg.exe"));
            candidates.push(dir.join("ffmpeg.exe"));
        }
    }
    candidates.push(PathBuf::from("C:\\ffmpeg\\bin\\ffmpeg.exe"));
    candidates.into_iter().find(|p| p.exists())
}

pub struct FfmpegPipeEncoder {
    child: Child,
    stdin: Option<ChildStdin>,
    pub encoder_name: String,
    pub applied_options: String,
    pub pixel_format: String,
    pub color_tags: String,
    pub width: u32,
    pub height: u32,
}

impl FfmpegPipeEncoder {
    pub fn start(
        output_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        codec: VideoCodec,
        quality: QualityPreset,
        sharp_text_444: bool,
    ) -> Result<Self> {
        let ffmpeg = find_ffmpeg_exe().ok_or_else(|| anyhow!("ffmpeg.exe not found"))?;
        let vendor = detect_gpu_vendor();

        // Pad only odd dimensions by 1 pixel; never resample 1366x768
        let enc_w = (width + 1) & !1;
        let enc_h = (height + 1) & !1;
        let gop = (fps * 4).max(30);

        // Pixel-exact RGB lossless mode: FFV1 (bgr0) in MKV, zero YUV/4:2:0 conversion
        if quality == QualityPreset::Lossless {
            let args = vec![
                "-hide_banner".to_string(),
                "-y".to_string(),
                "-f".to_string(),
                "rawvideo".to_string(),
                "-pixel_format".to_string(),
                "bgra".to_string(),
                "-video_size".to_string(),
                format!("{enc_w}x{enc_h}"),
                "-framerate".to_string(),
                fps.to_string(),
                "-i".to_string(),
                "pipe:0".to_string(),
                "-vf".to_string(),
                "format=bgr0".to_string(),
                "-c:v".to_string(),
                "ffv1".to_string(),
                "-level".to_string(),
                "3".to_string(),
                "-coder".to_string(),
                "1".to_string(),
                "-context".to_string(),
                "1".to_string(),
                "-g".to_string(),
                "1".to_string(),
                "-slices".to_string(),
                "4".to_string(),
                output_path.to_string_lossy().to_string(),
            ];
            let applied_options = args.join(" ");
            tracing::info!("Starting FFmpeg pixel-exact RGB lossless master: {applied_options}");
            let mut child = Command::new(&ffmpeg)
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .context("Failed to spawn ffmpeg ffv1")?;
            let stdin = child.stdin.take().context("missing ffmpeg stdin")?;
            return Ok(Self {
                child,
                stdin: Some(stdin),
                encoder_name: "FFmpeg (ffv1 pixel-exact RGB)".to_string(),
                applied_options,
                pixel_format: "bgr0 (8-bit RGB lossless)".to_string(),
                color_tags: "rgb/pc".to_string(),
                width: enc_w,
                height: enc_h,
            });
        }

        let (vcodec, mut codec_args, pix_fmt) =
            select_hw_encoder_args(vendor, codec, quality, sharp_text_444, gop);

        // Verify encoder actually exists in this ffmpeg build before starting
        let check = Command::new(&ffmpeg)
            .args(["-hide_banner", "-h", &format!("encoder={vcodec}")])
            .output()?;
        if !check.status.success() {
            return Err(anyhow!("FFmpeg encoder '{vcodec}' is not available"));
        }

        let mut args = vec![
            "-hide_banner".to_string(),
            "-y".to_string(),
            "-f".to_string(),
            "rawvideo".to_string(),
            "-pixel_format".to_string(),
            "bgra".to_string(),
            "-video_size".to_string(),
            format!("{enc_w}x{enc_h}"),
            "-framerate".to_string(),
            fps.to_string(),
            "-i".to_string(),
            "pipe:0".to_string(),
        ];

        // Explicit BT.709 RGB -> YUV conversion with proper sws flags + VUI/container tags
        args.extend([
            "-vf".to_string(),
            format!("scale=in_color_matrix=bt709:out_color_matrix=bt709:out_range=tv,format={pix_fmt}"),
            "-c:v".to_string(),
            vcodec.clone(),
        ]);
        args.append(&mut codec_args);
        args.extend([
            "-color_primaries".to_string(),
            "bt709".to_string(),
            "-color_trc".to_string(),
            "bt709".to_string(),
            "-colorspace".to_string(),
            "bt709".to_string(),
            "-color_range".to_string(),
            "tv".to_string(),
            output_path.to_string_lossy().to_string(),
        ]);

        let applied_options = args.join(" ");
        tracing::info!("Starting FFmpeg hardware master: {applied_options}");

        let mut child = Command::new(&ffmpeg)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("Failed to spawn ffmpeg")?;

        let stdin = child.stdin.take().context("missing ffmpeg stdin")?;
        Ok(Self {
            child,
            stdin: Some(stdin),
            encoder_name: format!("FFmpeg ({vcodec})"),
            applied_options,
            pixel_format: pix_fmt,
            color_tags: "bt709/bt709/bt709/tv".to_string(),
            width: enc_w,
            height: enc_h,
        })
    }

    pub fn write_bgra_frame(&mut self, bgra: &[u8]) -> Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow!("ffmpeg stdin closed"))?;
        stdin.write_all(bgra).context("write bgra frame to ffmpeg")?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.stdin.take());
        let out = self.child.wait_with_output()?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow!(
                "FFmpeg exited with {}: {}",
                out.status,
                stderr.lines().last().unwrap_or("")
            ));
        }
        Ok(())
    }
}

fn select_hw_encoder_args(
    vendor: GpuVendor,
    codec: VideoCodec,
    quality: QualityPreset,
    sharp_text_444: bool,
    gop: u32,
) -> (String, Vec<String>, String) {
    let q_qsv = match quality {
        QualityPreset::Low => "28",
        QualityPreset::Medium => "24",
        QualityPreset::Best => "20",
        QualityPreset::Lossless => "14",
    };
    let cq_nvenc = match quality {
        QualityPreset::Low => "28",
        QualityPreset::Medium => "23",
        QualityPreset::Best => "19",
        QualityPreset::Lossless => "12",
    };
    let qp_amf = match quality {
        QualityPreset::Low => "28",
        QualityPreset::Medium => "24",
        QualityPreset::Best => "20",
        QualityPreset::Lossless => "14",
    };

    match vendor {
        GpuVendor::Nvidia => {
            let enc = match codec {
                VideoCodec::Av1 => "av1_nvenc",
                VideoCodec::Hevc => "hevc_nvenc",
                VideoCodec::H264 => "h264_nvenc",
            };
            let pix = if sharp_text_444 && enc != "av1_nvenc" {
                "yuv444p"
            } else {
                "nv12"
            };
            (
                enc.to_string(),
                vec![
                    "-preset".into(),
                    "p6".into(),
                    "-tune".into(),
                    "hq".into(),
                    "-rc".into(),
                    "vbr".into(),
                    "-cq".into(),
                    cq_nvenc.into(),
                    "-b:v".into(),
                    "0".into(),
                    "-multipass".into(),
                    "qres".into(),
                    "-spatial-aq".into(),
                    "1".into(),
                    "-g".into(),
                    gop.to_string(),
                ],
                pix.to_string(),
            )
        }
        GpuVendor::Intel => {
            let enc = match codec {
                VideoCodec::Hevc => "hevc_qsv",
                _ => "h264_qsv",
            };
            (
                enc.to_string(),
                vec![
                    "-global_quality".into(),
                    q_qsv.into(),
                    "-g".into(),
                    gop.to_string(),
                ],
                "nv12".to_string(),
            )
        }
        GpuVendor::Amd => {
            let enc = match codec {
                VideoCodec::Av1 => "av1_amf",
                VideoCodec::Hevc => "hevc_amf",
                VideoCodec::H264 => "h264_amf",
            };
            (
                enc.to_string(),
                vec![
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    qp_amf.into(),
                    "-qp_p".into(),
                    qp_amf.into(),
                    "-quality".into(),
                    "quality".into(),
                    "-g".into(),
                    gop.to_string(),
                ],
                "nv12".to_string(),
            )
        }
        GpuVendor::Other => (
            "libopenh264".to_string(),
            vec!["-g".into(), gop.to_string()],
            "yuv420p".to_string(),
        ),
    }
}
