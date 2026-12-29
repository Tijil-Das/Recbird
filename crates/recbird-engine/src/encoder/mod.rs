pub mod ffmpeg_hw;
pub mod mf_h264;
pub mod mkv_writer;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

#[derive(Debug, Clone)]
pub struct EncodedPacket {
    pub data: Vec<u8>,
    pub pts_100ns: i64,
    pub dts_100ns: i64,
    pub is_keyframe: bool,
}

#[derive(Debug, Clone)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub keyframe_interval_secs: u32,
    pub prefer_hardware: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncoderCapabilities {
    pub available_encoders: Vec<String>,
    pub has_hardware_h264: bool,
    pub has_hardware_hevc: bool,
    pub has_hardware_av1: bool,
}

pub trait VideoEncoder: Send {
    fn name(&self) -> &str;
    fn is_hardware(&self) -> bool;
    fn encode_texture(
        &mut self,
        texture: &ID3D11Texture2D,
        pts_100ns: i64,
        duration_100ns: i64,
        force_keyframe: bool,
    ) -> Result<Vec<EncodedPacket>>;
    fn flush(&mut self) -> Result<Vec<EncodedPacket>>;
}
