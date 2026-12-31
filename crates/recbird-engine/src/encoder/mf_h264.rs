use super::{EncodedPacket, EncoderConfig, VideoEncoder};
use crate::gpu::D3D11Context;
use anyhow::{anyhow, Context, Result};
use std::sync::Arc;
use windows::core::{Interface, GUID};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Media::MediaFoundation::{
    eAVEncH264VProfile_High, IMFActivate, IMFDXGIDeviceManager, IMFMediaBuffer,
    IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFTransform, MFCreateDXGIDeviceManager,
    MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFShutdown,
    MFStartup, MFTEnumEx, MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG, MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT, MFT_FRIENDLY_NAME_Attribute,
    MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_INFO, METransformHaveOutput, METransformNeedInput,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_AVG_BITRATE,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MPEG2_PROFILE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION, MFMediaType_Video,
    MFSTARTUP_NOSOCKET,
};
use windows::Win32::System::Com::CoTaskMemFree;

const MF_MT_AVG_BITRATE_KEY: GUID = MF_MT_AVG_BITRATE;
const MFT_OUTPUT_STREAM_PROVIDES_SAMPLES: u32 = 0x0000_0100;
const MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES: u32 = 0x0000_0200;

struct MfStartupGuard;

impl Drop for MfStartupGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

pub struct MfH264Encoder {
    transform: IMFTransform,
    event_gen: Option<IMFMediaEventGenerator>,
    _d3d_manager: Option<IMFDXGIDeviceManager>,
    d3d: Arc<D3D11Context>,
    staging_tex: Option<ID3D11Texture2D>,
    width: u32,
    height: u32,
    is_hardware: bool,
    uses_d3d_input: bool,
    name: String,
    provides_samples: bool,
    output_buf_size: u32,
    pending_need_input: u32,
    // Must stay last so COM/MFT objects are released before MFShutdown().
    _mf_guard: MfStartupGuard,
}

unsafe impl Send for MfH264Encoder {}

impl MfH264Encoder {
    pub fn new(d3d: Arc<D3D11Context>, cfg: &EncoderConfig) -> Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).context("MFStartup")?;
        }

        let width = (cfg.width & !1).max(2);
        let height = (cfg.height & !1).max(2);

        let mut selected: Option<(IMFTransform, String, bool)> = None;

        if cfg.prefer_hardware {
            if let Ok(hw) = try_create_mft(
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            ) {
                selected = Some((hw.0, format!("MF Hardware ({})", hw.1), true));
            }
        }

        if selected.is_none() {
            let sw = try_create_mft(MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER)
                .context("No Media Foundation H.264 encoder MFT found")?;
            selected = Some((sw.0, format!("MF Software ({})", sw.1), false));
        }

        let (transform, name, is_hardware) = selected.unwrap();

        // Unlock async MFT on the transform's own attributes if it is asynchronous
        let mut is_async = false;
        unsafe {
            if let Ok(attrs) = transform.GetAttributes() {
                if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                    attrs
                        .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                        .context("Set MF_TRANSFORM_ASYNC_UNLOCK on transform")?;
                    is_async = true;
                }
            }
        }
        let event_gen = if is_async {
            Some(transform.cast::<IMFMediaEventGenerator>().context("cast IMFMediaEventGenerator")?)
        } else {
            None
        };

        // Try binding D3D11 device manager for zero-copy GPU input
        let mut d3d_manager_opt: Option<IMFDXGIDeviceManager> = None;
        let mut uses_d3d_input = false;
        if is_hardware {
            unsafe {
                let mut reset_token = 0u32;
                let mut mgr: Option<IMFDXGIDeviceManager> = None;
                if MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr).is_ok() {
                    if let Some(mgr) = mgr {
                        let unk: windows::core::IUnknown = d3d.device.cast()?;
                        if mgr.ResetDevice(&unk, reset_token).is_ok() {
                            let mgr_unk: windows::core::IUnknown = mgr.cast()?;
                            if transform
                                .ProcessMessage(
                                    MFT_MESSAGE_SET_D3D_MANAGER,
                                    mgr_unk.as_raw() as usize,
                                )
                                .is_ok()
                            {
                                d3d_manager_opt = Some(mgr);
                                uses_d3d_input = true;
                            }
                        }
                    }
                }
            }
        }

        // Configure output type (H.264) FIRST (required by MF video encoders)
        unsafe {
            let out_type: IMFMediaType = MFCreateMediaType()?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE_KEY, cfg.bitrate_bps)?;
            out_type.SetUINT64(&MF_MT_FRAME_SIZE, ((width as u64) << 32) | (height as u64))?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, ((cfg.fps.max(1) as u64) << 32) | 1)?;
            out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            transform
                .SetOutputType(0, &out_type, 0)
                .context("SetOutputType H264")?;

            // Configure input type (NV12)
            let in_type: IMFMediaType = MFCreateMediaType()?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, ((width as u64) << 32) | (height as u64))?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, ((cfg.fps.max(1) as u64) << 32) | 1)?;
            in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            transform
                .SetInputType(0, &in_type, 0)
                .context("SetInputType NV12")?;

            tracing::info!(
                "Encoder '{}' configured: {}x{} @ {}fps, NV12 BT.709, bitrate={}kbps",
                name,
                width,
                height,
                cfg.fps,
                cfg.bitrate_bps / 1000
            );

            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .context("MFT_MESSAGE_NOTIFY_BEGIN_STREAMING")?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .context("MFT_MESSAGE_NOTIFY_START_OF_STREAM")?;
        }

        let stream_info: MFT_OUTPUT_STREAM_INFO =
            unsafe { transform.GetOutputStreamInfo(0).context("GetOutputStreamInfo")? };
        let provides_samples = (stream_info.dwFlags
            & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))
            != 0;

        Ok(Self {
            transform,
            event_gen,
            _d3d_manager: d3d_manager_opt,
            d3d,
            staging_tex: None,
            width,
            height,
            is_hardware,
            uses_d3d_input,
            name,
            provides_samples,
            output_buf_size: stream_info.cbSize.max(1024 * 1024),
            pending_need_input: 0,
            _mf_guard: MfStartupGuard,
        })
    }

    fn pull_one_output(&mut self) -> Result<Option<EncodedPacket>> {
        let sample_opt = if self.provides_samples {
            None
        } else {
            unsafe {
                let s = MFCreateSample()?;
                let buf = MFCreateMemoryBuffer(self.output_buf_size)?;
                s.AddBuffer(&buf)?;
                Some(s)
            }
        };

        let mut out_buf = MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: std::mem::ManuallyDrop::new(sample_opt),
            dwStatus: 0,
            pEvents: std::mem::ManuallyDrop::new(None),
        };
        let mut status = 0u32;

        let hr = unsafe {
            self.transform
                .ProcessOutput(0, std::slice::from_mut(&mut out_buf), &mut status)
        };

        match hr {
            Ok(()) => {
                let pkt = if let Some(sample) =
                    unsafe { std::mem::ManuallyDrop::take(&mut out_buf.pSample) }
                {
                    extract_packet_from_sample(&sample).ok()
                } else {
                    None
                };
                unsafe {
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pEvents);
                }
                Ok(pkt)
            }
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                unsafe {
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pSample);
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pEvents);
                }
                Ok(None)
            }
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                unsafe {
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pSample);
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pEvents);
                    if let Ok(new_type) = self.transform.GetOutputAvailableType(0, 0) {
                        let _ = self.transform.SetOutputType(0, &new_type, 0);
                    }
                }
                Ok(None)
            }
            Err(e) => {
                unsafe {
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pSample);
                    let _ = std::mem::ManuallyDrop::take(&mut out_buf.pEvents);
                }
                Err(anyhow!("ProcessOutput failed: {e:?}"))
            }
        }
    }

    fn drain_output(&mut self) -> Result<Vec<EncodedPacket>> {
        let mut packets = Vec::new();
        if let Some(ev_gen) = self.event_gen.clone() {
            use windows::Win32::Media::MediaFoundation::{
                MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, MF_EVENT_FLAG_NO_WAIT,
                MF_E_NO_EVENTS_AVAILABLE,
            };
            loop {
                let ev = unsafe {
                    ev_gen.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(
                        MF_EVENT_FLAG_NO_WAIT.0 as u32,
                    ))
                };
                match ev {
                    Ok(event) => {
                        let ty = unsafe { event.GetType().unwrap_or(0) };
                        if ty == METransformNeedInput.0 as u32 {
                            self.pending_need_input += 1;
                        } else if ty == METransformHaveOutput.0 as u32 {
                            if let Some(pkt) = self.pull_one_output()? {
                                packets.push(pkt);
                            }
                        }
                    }
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                    Err(_) => break,
                }
            }
            return Ok(packets);
        }

        while let Some(pkt) = self.pull_one_output()? {
            packets.push(pkt);
        }
        Ok(packets)
    }

    fn make_sample_from_texture(&mut self, texture: &ID3D11Texture2D) -> Result<IMFSample> {
        unsafe {
            let sample = MFCreateSample()?;
            if self.uses_d3d_input {
                let buf = MFCreateDXGISurfaceBuffer(
                    &ID3D11Texture2D::IID,
                    texture,
                    0,
                    false,
                )
                .context("MFCreateDXGISurfaceBuffer")?;
                sample.AddBuffer(&buf)?;
                return Ok(sample);
            }

            // Software MFT fallback: copy NV12 texture to staging and read into IMFMediaBuffer
            if self.staging_tex.is_none() {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: self.width,
                    Height: self.height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut stg = None;
                self.d3d
                    .device
                    .CreateTexture2D(&desc, None, Some(&mut stg))
                    .context("CreateTexture2D staging")?;
                self.staging_tex = stg;
            }

            let stg = self.staging_tex.as_ref().unwrap();
            self.d3d.context.CopyResource(stg, texture);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.d3d
                .context
                .Map(stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .context("Map staging NV12")?;

            let nv12_size = (self.width * self.height * 3 / 2) as u32;
            let buf: IMFMediaBuffer = MFCreateMemoryBuffer(nv12_size)?;
            let mut dst_ptr: *mut u8 = std::ptr::null_mut();
            let mut max_len = 0u32;
            buf.Lock(&mut dst_ptr, Some(&mut max_len), None)?;

            let src_base = mapped.pData as *const u8;
            let pitch = mapped.RowPitch as usize;
            let w = self.width as usize;
            let h = self.height as usize;

            // Copy Y plane
            for row in 0..h {
                std::ptr::copy_nonoverlapping(src_base.add(row * pitch), dst_ptr.add(row * w), w);
            }
            // Copy UV plane
            let uv_src = src_base.add(h * pitch);
            let uv_dst = dst_ptr.add(h * w);
            for row in 0..(h / 2) {
                std::ptr::copy_nonoverlapping(uv_src.add(row * pitch), uv_dst.add(row * w), w);
            }

            buf.Unlock()?;
            buf.SetCurrentLength(nv12_size)?;
            self.d3d.context.Unmap(stg, 0);

            sample.AddBuffer(&buf)?;
            Ok(sample)
        }
    }
}

impl VideoEncoder for MfH264Encoder {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_hardware(&self) -> bool {
        self.is_hardware
    }

    fn encode_texture(
        &mut self,
        texture: &ID3D11Texture2D,
        pts_100ns: i64,
        duration_100ns: i64,
        _force_keyframe: bool,
    ) -> Result<Vec<EncodedPacket>> {
        let mut packets = Vec::new();
        if let Some(ev_gen) = self.event_gen.clone() {
            use windows::Win32::Media::MediaFoundation::MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS;
            while self.pending_need_input == 0 {
                let event = unsafe { ev_gen.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))? };
                let ty = unsafe { event.GetType().unwrap_or(0) };
                if ty == METransformNeedInput.0 as u32 {
                    self.pending_need_input += 1;
                } else if ty == METransformHaveOutput.0 as u32 {
                    if let Some(pkt) = self.pull_one_output()? {
                        packets.push(pkt);
                    }
                }
            }
            self.pending_need_input -= 1;
        }

        let sample = self.make_sample_from_texture(texture)?;
        unsafe {
            sample.SetSampleTime(pts_100ns)?;
            sample.SetSampleDuration(duration_100ns)?;
            self.transform
                .ProcessInput(0, &sample, 0)
                .context("ProcessInput")?;
        }
        packets.extend(self.drain_output()?);
        Ok(packets)
    }

    fn flush(&mut self) -> Result<Vec<EncodedPacket>> {
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        self.drain_output()
    }
}

fn try_create_mft(flags: MFT_ENUM_FLAG) -> Result<(IMFTransform, String)> {
    use windows::Win32::Media::MediaFoundation::MFT_REGISTER_TYPE_INFO;
    let in_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };

    unsafe {
        let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            Some(&in_info),
            Some(&out_info),
            &mut activates,
            &mut count,
        )?;

        if count == 0 || activates.is_null() {
            return Err(anyhow!("No MFT found for flags {:?}", flags));
        }

        let slice = std::slice::from_raw_parts(activates, count as usize);
        let mut result: Option<(IMFTransform, String)> = None;
        for act_opt in slice {
            if let Some(act) = act_opt {
                // Unlock async MFTs if needed
                let _ = act.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1);
                let _ = act.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
                if let Ok(transform) = act.ActivateObject::<IMFTransform>() {
                    let mut pwstr = windows::core::PWSTR::null();
                    let mut len = 0u32;
                    let friendly = if act
                        .GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut pwstr, &mut len)
                        .is_ok()
                        && !pwstr.is_null()
                    {
                        let s = pwstr.to_string().unwrap_or_else(|_| "H264 MFT".into());
                        CoTaskMemFree(Some(pwstr.0 as *const _));
                        s
                    } else {
                        "H264 MFT".to_string()
                    };
                    result = Some((transform, friendly));
                    break;
                }
            }
        }
        CoTaskMemFree(Some(activates as *const _));
        result.ok_or_else(|| anyhow!("Failed to activate any H.264 MFT"))
    }
}

fn extract_packet_from_sample(sample: &IMFSample) -> Result<EncodedPacket> {
    unsafe {
        let buf = sample.ConvertToContiguousBuffer()?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut cur_len = 0u32;
        buf.Lock(&mut ptr, None, Some(&mut cur_len))?;
        let data = std::slice::from_raw_parts(ptr, cur_len as usize).to_vec();
        buf.Unlock()?;

        let pts_100ns = sample.GetSampleTime().unwrap_or(0);
        let is_keyframe = contains_idr_nalu(&data);

        Ok(EncodedPacket {
            data,
            pts_100ns,
            dts_100ns: pts_100ns,
            is_keyframe,
        })
    }
}

fn contains_idr_nalu(annex_b: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 < annex_b.len() {
        if annex_b[i] == 0 && annex_b[i + 1] == 0 {
            let (sc_len, nalu_idx) = if annex_b[i + 2] == 1 {
                (3, i + 3)
            } else if i + 3 < annex_b.len() && annex_b[i + 2] == 0 && annex_b[i + 3] == 1 {
                (4, i + 4)
            } else {
                i += 1;
                continue;
            };
            if nalu_idx < annex_b.len() {
                let nalu_type = annex_b[nalu_idx] & 0x1F;
                if nalu_type == 5 {
                    return true;
                }
            }
            i += sc_len;
        } else {
            i += 1;
        }
    }
    false
}
