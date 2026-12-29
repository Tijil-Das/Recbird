use crate::config::{ContainerFormat, QualityPreset, VideoCodec};
use crate::encoder::EncoderCapabilities;
use serde::{Deserialize, Serialize};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, MFShutdown, MFStartup, MFTEnumEx, MFVideoFormat_AV1, MFVideoFormat_H264,
    MFVideoFormat_HEVC, MFVideoFormat_NV12, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_ASYNCMFT,
    MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
    MFT_FRIENDLY_NAME_Attribute, MFT_REGISTER_TYPE_INFO, MFMediaType_Video, MFSTARTUP_NOSOCKET,
    MF_VERSION,
};
use windows::Win32::System::Com::CoTaskMemFree;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetSummary {
    pub preset: QualityPreset,
    pub target_width: u32,
    pub target_height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub estimated_gb_per_hour: f32,
    pub warning: Option<String>,
}

pub fn compute_preset_summary(
    preset: QualityPreset,
    src_w: u32,
    src_h: u32,
    fps_override: Option<u32>,
    bitrate_override_kbps: Option<u32>,
) -> PresetSummary {
    let w = (src_w.max(640) & !1).max(2);
    let h = (src_h.max(360) & !1).max(2);

    let (max_h, default_fps, default_kbps, warning) = match preset {
        QualityPreset::Low => (720u32, 30u32, 2_500u32, None),
        QualityPreset::Medium => (1080u32, 30u32, 6_000u32, None),
        QualityPreset::Best => (u32::MAX, 60u32, 14_000u32, None),
        QualityPreset::Lossless => (
            u32::MAX,
            60u32,
            80_000u32,
            Some(
                "Lossless master produces very large files for editing. Some players cannot open 4:4:4."
                    .to_string(),
            ),
        ),
    };

    let (target_w, target_h) = if h > max_h {
        let scale = max_h as f64 / h as f64;
        (((w as f64 * scale).round() as u32 & !1).max(2), max_h & !1)
    } else {
        (w, h)
    };

    let fps = fps_override.unwrap_or(default_fps).clamp(1, 240);
    let bitrate_kbps = bitrate_override_kbps.unwrap_or(default_kbps);
    // bits/sec -> GB/hour: (kbps * 1000 / 8) * 3600 / 1e9
    let estimated_gb_per_hour = ((bitrate_kbps as f64) * 3600.0 / 8_000_000.0) as f32;

    PresetSummary {
        preset,
        target_width: target_w,
        target_height: target_h,
        fps,
        bitrate_kbps,
        estimated_gb_per_hour,
        warning,
    }
}

pub fn probe_encoder_capabilities() -> EncoderCapabilities {
    unsafe {
        let _ = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
    }

    let mut available_encoders = Vec::new();
    let hw_flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    let sw_flags = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;

    let hw_h264 = enum_mfts(MFVideoFormat_H264, hw_flags);
    let has_hardware_h264 = !hw_h264.is_empty();
    available_encoders.extend(hw_h264);

    let hw_hevc = enum_mfts(MFVideoFormat_HEVC, hw_flags);
    let has_hardware_hevc = !hw_hevc.is_empty();
    available_encoders.extend(hw_hevc);

    let hw_av1 = enum_mfts(MFVideoFormat_AV1, hw_flags);
    let has_hardware_av1 = !hw_av1.is_empty();
    available_encoders.extend(hw_av1);

    let sw_h264 = enum_mfts(MFVideoFormat_H264, sw_flags);
    available_encoders.extend(sw_h264);

    unsafe {
        let _ = MFShutdown();
    }

    EncoderCapabilities {
        available_encoders,
        has_hardware_h264,
        has_hardware_hevc,
        has_hardware_av1,
    }
}

pub fn is_codec_supported(caps: &EncoderCapabilities, codec: VideoCodec) -> bool {
    match codec {
        VideoCodec::H264 => true, // MF Software H.264 is always available on Win10+
        VideoCodec::Hevc => caps.has_hardware_hevc,
        VideoCodec::Av1 => caps.has_hardware_av1,
    }
}

pub fn is_format_supported(_caps: &EncoderCapabilities, format: ContainerFormat) -> bool {
    match format {
        ContainerFormat::Mkv | ContainerFormat::Mp4 => true,
        ContainerFormat::Webm => false, // Enabled only when LGPL libvpx/AV1 WebM muxer is bundled
    }
}

fn enum_mfts(subtype: windows::core::GUID, flags: windows::Win32::Media::MediaFoundation::MFT_ENUM_FLAG) -> Vec<String> {
    let in_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };

    let mut names = Vec::new();
    unsafe {
        let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        if MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            Some(&in_info),
            Some(&out_info),
            &mut activates,
            &mut count,
        )
        .is_ok()
            && !activates.is_null()
        {
            let slice = std::slice::from_raw_parts(activates, count as usize);
            for act_opt in slice {
                if let Some(act) = act_opt {
                    let mut pwstr = windows::core::PWSTR::null();
                    let mut len = 0u32;
                    if act
                        .GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut pwstr, &mut len)
                        .is_ok()
                        && !pwstr.is_null()
                    {
                        if let Ok(s) = pwstr.to_string() {
                            names.push(s);
                        }
                        CoTaskMemFree(Some(pwstr.0 as *const _));
                    }
                }
            }
            CoTaskMemFree(Some(activates as *const _));
        }
    }
    names
}
