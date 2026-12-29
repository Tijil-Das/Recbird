use crate::anti_minimize::{AntiMinimizeGuard, ProtectionNotice};
use crate::audio::{f32_to_pcm_i16_le, AudioCaptureManager, AudioMeters};
use crate::capture::WgcCapture;
use crate::clock::MonotonicClock;
use crate::encoder::mf_h264::MfH264Encoder;
use crate::encoder::mkv_writer::MkvMuxer;
use crate::encoder::{EncodedPacket, EncoderConfig, VideoEncoder};
use crate::config::{AudioConfig, FixedDimensionRegion, FollowMode, QualityPreset, ResizePolicy, VideoCodec};
use crate::encoder::ffmpeg_hw::FfmpegPipeEncoder;
use crate::gpu::{
    compute_1to1_pad_rects, compute_fit_rects, compute_fixed_region_rects, debug_dump_texture_png,
    D3D11Context, GpuVideoProcessor,
};
use crate::window_enum::inspect_window;
use anyhow::{anyhow, Context, Result};
use crossbeam_channel::{bounded, TrySendError};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

#[derive(Debug, Clone)]
pub enum CaptureTarget {
    Window {
        hwnd: isize,
        include_secondary: bool,
    },
    Monitor {
        hmonitor: isize,
    },
}

#[derive(Debug, Clone)]
pub struct PipelineConfig {
    pub target: CaptureTarget,
    pub target_pid: Option<u32>,
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub capture_cursor: bool,
    pub prefer_hardware: bool,
    pub follow_mode: FollowMode,
    pub resize_policy: ResizePolicy,
    pub fixed_dimension: FixedDimensionRegion,
    pub audio: AudioConfig,
    pub anti_minimize: bool,
    pub codec: VideoCodec,
    pub quality: QualityPreset,
    pub sharp_text_444: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PipelineStats {
    pub elapsed_ms: u64,
    pub bytes_written: u64,
    pub dropped_frames: u64,
    pub encoded_frames: u64,
    pub active_encoder: String,
    pub audio_meters: AudioMeters,
}

struct PacedGpuFrame {
    texture: ID3D11Texture2D,
    pts_100ns: i64,
    duration_100ns: i64,
}

unsafe impl Send for PacedGpuFrame {}

pub struct RecordingPipeline {
    stop_flag: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
    dropped_frames: Arc<AtomicU64>,
    encoded_frames: Arc<AtomicU64>,
    packets_written: Arc<AtomicU64>,
    bytes_written: Arc<AtomicU64>,
    active_encoder: Arc<Mutex<String>>,
    last_error: Arc<Mutex<Option<String>>>,
    output_path: PathBuf,
    clock: Arc<Mutex<MonotonicClock>>,
    audio_mgr: Option<AudioCaptureManager>,
    anti_minimize_guard: Option<AntiMinimizeGuard>,
    pacer_thread: Option<JoinHandle<()>>,
    encode_thread: Option<JoinHandle<()>>,
    mux_thread: Option<JoinHandle<()>>,
}

impl RecordingPipeline {
    pub fn start(cfg: PipelineConfig) -> Result<Self> {
        let fps = cfg.fps.clamp(1, 240);

        // Try FFmpeg hardware constant-quality encoder first (exact physical pixels, ICQ/CQ, BT.709).
        // Fall back to Media Foundation H.264 if FFmpeg is not available.
        let ffmpeg_enc = FfmpegPipeEncoder::start(
            &cfg.output_path,
            cfg.width,
            cfg.height,
            fps,
            cfg.codec,
            cfg.quality,
            cfg.sharp_text_444,
        );
        if let Ok(mut ff_enc) = ffmpeg_enc {
            let enc_name = ff_enc.encoder_name.clone();
            let enc_w = ff_enc.width;
            let enc_h = ff_enc.height;
            tracing::info!(
                "Step 2: Using FFmpeg hardware master '{}' ({}x{} @ {}fps, pixfmt={}, color={})",
                enc_name,
                enc_w,
                enc_h,
                fps,
                ff_enc.pixel_format,
                ff_enc.color_tags
            );

            let stop_flag = Arc::new(AtomicBool::new(false));
            let paused_flag = Arc::new(AtomicBool::new(false));
            let dropped_frames = Arc::new(AtomicU64::new(0));
            let encoded_frames = Arc::new(AtomicU64::new(0));
            let packets_written = Arc::new(AtomicU64::new(0));
            let bytes_written = Arc::new(AtomicU64::new(0));
            let active_encoder = Arc::new(Mutex::new(enc_name));
            let last_error = Arc::new(Mutex::new(None));
            let clock = Arc::new(Mutex::new(MonotonicClock::start_now()));

            let (bgra_tx, bgra_rx) = bounded::<Arc<Vec<u8>>>(16);
            let enc_count = Arc::clone(&encoded_frames);
            let enc_err = Arc::clone(&last_error);
            let enc_bytes = Arc::clone(&bytes_written);
            let out_path_clone = cfg.output_path.clone();

            let encode_thread = thread::Builder::new()
                .name("recbird-ffmpeg-encode".into())
                .spawn(move || {
                    while let Ok(buf) = bgra_rx.recv() {
                        if let Err(e) = ff_enc.write_bgra_frame(&buf) {
                            let msg = format!("FFmpeg write error: {e:?}");
                            tracing::error!("{msg}");
                            *enc_err.lock() = Some(msg);
                            break;
                        }
                        enc_count.fetch_add(1, Ordering::Relaxed);
                        if let Ok(meta) = std::fs::metadata(&out_path_clone) {
                            enc_bytes.store(meta.len(), Ordering::Relaxed);
                        }
                    }
                    if let Err(e) = ff_enc.finish() {
                        let msg = format!("FFmpeg finish error: {e:?}");
                        tracing::error!("{msg}");
                        *enc_err.lock() = Some(msg);
                    }
                    if let Ok(meta) = std::fs::metadata(&out_path_clone) {
                        enc_bytes.store(meta.len(), Ordering::Relaxed);
                    }
                })?;

            let p_stop = Arc::clone(&stop_flag);
            let p_paused = Arc::clone(&paused_flag);
            let p_dropped = Arc::clone(&dropped_frames);
            let p_clock = Arc::clone(&clock);
            let p_err = Arc::clone(&last_error);
            let p_target = cfg.target.clone();
            let p_cursor = cfg.capture_cursor;

            let pacer_thread = thread::Builder::new()
                .name("recbird-pacer".into())
                .spawn(move || {
                    unsafe {
                        let _ = RoInitialize(RO_INIT_MULTITHREADED);
                        let _ = SetThreadExecutionState(
                            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                        );
                    }
                    let d3d = match D3D11Context::new() {
                        Ok(d) => Arc::new(d),
                        Err(e) => {
                            *p_err.lock() = Some(format!("D3D11Context::new failed: {e:?}"));
                            unsafe {
                                let _ = SetThreadExecutionState(ES_CONTINUOUS);
                                RoUninitialize();
                            }
                            return;
                        }
                    };
                    let capture_res = match p_target {
                        CaptureTarget::Window { hwnd, include_secondary } => WgcCapture::start_window(
                            Arc::clone(&d3d),
                            HWND(hwnd as *mut _),
                            p_cursor,
                            include_secondary,
                        ),
                        CaptureTarget::Monitor { hmonitor } => WgcCapture::start_monitor(
                            Arc::clone(&d3d),
                            HMONITOR(hmonitor as *mut _),
                            p_cursor,
                        ),
                    };
                    let mut capture = match capture_res {
                        Ok(c) => {
                            tracing::info!("Step 3: Capture started");
                            c
                        }
                        Err(e) => {
                            *p_err.lock() = Some(format!("WGC start failed: {e:?}"));
                            unsafe {
                                let _ = SetThreadExecutionState(ES_CONTINUOUS);
                                RoUninitialize();
                            }
                            return;
                        }
                    };
                    let frame_interval_100ns = (10_000_000i64) / (fps as i64);
                    let timer = unsafe {
                        CreateWaitableTimerExW(
                            None,
                            None,
                            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                            TIMER_ALL_ACCESS.0,
                        )
                        .ok()
                    };
                    let mut last_bgra_arc: Option<Arc<Vec<u8>>> = None;
                    let mut staging = None;
                    let mut first_logged = false;
                    let mut sent_frames: u64 = 0;

                    while !p_stop.load(Ordering::Relaxed) {
                        if let Some(t) = timer {
                            let due_time: i64 = -frame_interval_100ns;
                            unsafe {
                                let _ = SetWaitableTimer(t, &due_time, 0, None, None, false);
                                let _ = WaitForSingleObject(t, 100);
                            }
                        } else {
                            thread::sleep(Duration::from_micros((1_000_000 / fps) as u64));
                        }
                        if p_stop.load(Ordering::Relaxed) {
                            break;
                        }
                        if p_paused.load(Ordering::Relaxed) {
                            continue;
                        }
                        if let Some(f) = capture.take_or_peek_latest() {
                            if !first_logged {
                                tracing::info!(
                                    "Step 4: First frame received: {}x{}",
                                    f.content_size.Width,
                                    f.content_size.Height
                                );
                                first_logged = true;
                            }
                            if let Ok(bgra) = crate::gpu::read_bgra_frame_bytes(
                                &d3d,
                                &f.texture,
                                enc_w,
                                enc_h,
                                &mut staging,
                            ) {
                                last_bgra_arc = Some(Arc::new(bgra));
                            }
                        }
                        let Some(ref frame_arc) = last_bgra_arc else { continue };
                        let elapsed_ns = p_clock.lock().elapsed_active_ns().max(0) as u64;
                        let target_frames = ((elapsed_ns as u128 * fps as u128) / 1_000_000_000u128) as u64;
                        while sent_frames <= target_frames && !p_stop.load(Ordering::Relaxed) {
                            if bgra_tx.try_send(Arc::clone(frame_arc)).is_err() {
                                p_dropped.fetch_add(1, Ordering::Relaxed);
                                break;
                            }
                            sent_frames += 1;
                        }
                    }
                    drop(staging);
                    capture.stop();
                    drop(capture);
                    drop(d3d);
                    drop(bgra_tx);
                    if let Some(t) = timer {
                        unsafe { let _ = CloseHandle(t); }
                    }
                    unsafe {
                        let _ = SetThreadExecutionState(ES_CONTINUOUS);
                    }
                })?;

            return Ok(Self {
                stop_flag,
                paused_flag,
                dropped_frames,
                encoded_frames,
                packets_written,
                bytes_written,
                active_encoder,
                last_error,
                output_path: cfg.output_path,
                clock,
                audio_mgr: None,
                anti_minimize_guard: None,
                pacer_thread: Some(pacer_thread),
                encode_thread: Some(encode_thread),
                mux_thread: None,
            });
        }

        // H.264 hardware encoders (especially Intel QSV) require 16-pixel macroblock-aligned NV12 surfaces.
        // Pad UP (never shrink/resample) so 1366x768 -> 1376x768 preserves 1:1 physical pixels.
        let d3d = Arc::new(D3D11Context::new().context("D3D11Context::new")?);
        let disp_w = cfg.width.max(16);
        let disp_h = cfg.height.max(16);
        let out_w = (disp_w + 15) & !15;
        let out_h = (disp_h + 15) & !15;
        let fps = cfg.fps.clamp(1, 240);

        tracing::info!("Step 1: Target {:?}, output={}", cfg.target, cfg.output_path.display());

        let d3d = Arc::new(D3D11Context::new().context("D3D11Context::new")?);

        // Probe and construct encoder up front so start fails fast if unavailable
        let enc_cfg = EncoderConfig {
            width: out_w,
            height: out_h,
            fps,
            bitrate_bps: cfg.bitrate_bps,
            keyframe_interval_secs: 2,
            prefer_hardware: cfg.prefer_hardware,
        };
        let encoder_name = "MF H.264 (initializing)".to_string();

        let has_audio = (cfg.audio.app_loopback_enabled && cfg.target_pid.is_some())
            || cfg.audio.system_loopback_enabled
            || cfg.audio.mic_enabled;
        let muxer = MkvMuxer::create(&cfg.output_path, out_w, out_h, disp_w, disp_h, has_audio)
            .with_context(|| format!("Failed to create MKV at {}", cfg.output_path.display()))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let paused_flag = Arc::new(AtomicBool::new(false));
        let dropped_frames = Arc::new(AtomicU64::new(0));
        let encoded_frames = Arc::new(AtomicU64::new(0));
        let packets_written = Arc::new(AtomicU64::new(0));
        let bytes_written = Arc::new(AtomicU64::new(0));
        let active_encoder = Arc::new(Mutex::new(encoder_name));
        let last_error = Arc::new(Mutex::new(None));
        let clock = Arc::new(Mutex::new(MonotonicClock::start_now()));

        let audio_mgr = if has_audio {
            Some(AudioCaptureManager::start(
                &cfg.audio,
                cfg.target_pid,
                Arc::clone(&clock),
            ))
        } else {
            None
        };

        let anti_minimize_guard = if cfg.anti_minimize {
            if let CaptureTarget::Window { hwnd, .. } = cfg.target {
                Some(AntiMinimizeGuard::start(hwnd, |notice| match notice {
                    ProtectionNotice::BackedOff => {
                        tracing::warn!("Anti-minimize backed off after repeated minimizes");
                    }
                    ProtectionNotice::ElevatedTarget => {
                        tracing::warn!(
                            "Target window is elevated; Recbird needs admin rights to protect it"
                        );
                    }
                }))
            } else {
                None
            }
        } else {
            None
        };

        // Bounded queues: never grow unboundedly
        let (frame_tx, frame_rx) = bounded::<PacedGpuFrame>(4);
        let (pkt_tx, pkt_rx) = bounded::<EncodedPacket>(64);

        // 1. Muxer Thread
        let mux_bytes = Arc::clone(&bytes_written);
        let mux_pkts = Arc::clone(&packets_written);
        let mux_err = Arc::clone(&last_error);
        let audio_rx = audio_mgr.as_ref().map(|m| m.chunk_rx.clone());
        let mux_thread = thread::Builder::new()
            .name("recbird-mux".into())
            .spawn(move || {
                let mut muxer = muxer;
                loop {
                    if let Some(ref arx) = audio_rx {
                        crossbeam_channel::select! {
                            recv(pkt_rx) -> res => match res {
                                Ok(pkt) => {
                                    if let Err(e) = muxer.write_h264_packet(&pkt.data, pkt.pts_100ns, pkt.is_keyframe) {
                                        let msg = format!("Mux video write error: {e:?}");
                                        tracing::error!("{msg}");
                                        *mux_err.lock() = Some(msg);
                                        break;
                                    }
                                    mux_pkts.fetch_add(1, Ordering::Relaxed);
                                }
                                Err(_) => break,
                            },
                            recv(arx) -> res => {
                                if let Ok(chunk) = res {
                                    let pcm = f32_to_pcm_i16_le(&chunk.samples);
                                    let _ = muxer.write_audio_pcm(&pcm, chunk.pts_100ns, 2);
                                }
                            }
                        }
                    } else {
                        match pkt_rx.recv() {
                            Ok(pkt) => {
                                if let Err(e) = muxer.write_h264_packet(&pkt.data, pkt.pts_100ns, pkt.is_keyframe) {
                                    let msg = format!("Mux write error: {e:?}");
                                    tracing::error!("{msg}");
                                    *mux_err.lock() = Some(msg);
                                    break;
                                }
                                mux_pkts.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(_) => break,
                        }
                    }
                    mux_bytes.store(muxer.bytes_written(), Ordering::Relaxed);
                }
                if let Err(e) = muxer.finalize() {
                    let msg = format!("Mux finalize error: {e:?}");
                    tracing::error!("{msg}");
                    *mux_err.lock() = Some(msg);
                } else {
                    tracing::info!("Step 5a: MKV trailer written ({} bytes)", muxer.bytes_written());
                }
                mux_bytes.store(muxer.bytes_written(), Ordering::Relaxed);
            })?;

        // 2. Video Encode Thread (constructs & runs MFT on its own MTA thread)
        let enc_count = Arc::clone(&encoded_frames);
        let enc_err = Arc::clone(&last_error);
        let enc_d3d = Arc::clone(&d3d);
        let enc_name_arc = Arc::clone(&active_encoder);
        let encode_thread = thread::Builder::new()
            .name("recbird-encode".into())
            .spawn(move || {
                unsafe {
                    let _ = RoInitialize(RO_INIT_MULTITHREADED);
                }
                let mft = match MfH264Encoder::new(enc_d3d, &enc_cfg) {
                    Ok(e) => {
                        *enc_name_arc.lock() = e.name().to_string();
                        e
                    }
                    Err(e) => {
                        let msg = format!("Encoder init failed: {e:?}");
                        tracing::error!("{msg}");
                        *enc_err.lock() = Some(msg);
                        unsafe {
                            RoUninitialize();
                        }
                        return;
                    }
                };
                let mut encoder: Box<dyn VideoEncoder> = Box::new(mft);
                while let Ok(frame) = frame_rx.recv() {
                    match encoder.encode_texture(
                        &frame.texture,
                        frame.pts_100ns,
                        frame.duration_100ns,
                        false,
                    ) {
                        Ok(pkts) => {
                            enc_count.fetch_add(1, Ordering::Relaxed);
                            for pkt in pkts {
                                if pkt_tx.send(pkt).is_err() {
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            let msg = format!("Encode error: {e:?}");
                            tracing::error!("{msg}");
                            *enc_err.lock() = Some(msg);
                        }
                    }
                }
                if let Ok(pkts) = encoder.flush() {
                    for pkt in pkts {
                        let _ = pkt_tx.send(pkt);
                    }
                }
                drop(pkt_tx);
                unsafe {
                    RoUninitialize();
                }
            })?;

        // 3. Capture + GPU Process + CFR Pacer Thread
        let p_stop = Arc::clone(&stop_flag);
        let p_paused = Arc::clone(&paused_flag);
        let p_dropped = Arc::clone(&dropped_frames);
        let p_clock = Arc::clone(&clock);
        let p_err = Arc::clone(&last_error);
        let p_target = cfg.target.clone();
        let p_cursor = cfg.capture_cursor;
        let p_follow_mode = cfg.follow_mode;
        let p_resize_policy = cfg.resize_policy;
        let p_fixed_dim = cfg.fixed_dimension.clone();

        let pacer_thread = thread::Builder::new()
            .name("recbird-pacer".into())
            .spawn(move || {
                unsafe {
                    let _ = RoInitialize(RO_INIT_MULTITHREADED);
                    let _ = SetThreadExecutionState(
                        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                    );
                }

                let capture_res = match p_target {
                    CaptureTarget::Window {
                        hwnd,
                        include_secondary,
                    } => WgcCapture::start_window(
                        Arc::clone(&d3d),
                        HWND(hwnd as *mut _),
                        p_cursor,
                        include_secondary,
                    ),
                    CaptureTarget::Monitor { hmonitor } => WgcCapture::start_monitor(
                        Arc::clone(&d3d),
                        HMONITOR(hmonitor as *mut _),
                        p_cursor,
                    ),
                };

                let mut capture = match capture_res {
                    Ok(c) => {
                        tracing::info!("Step 3: Capture started");
                        c
                    }
                    Err(e) => {
                        let msg = format!("WGC start failed: {e:?}");
                        tracing::error!("{msg}");
                        *p_err.lock() = Some(msg);
                        unsafe {
                            let _ = SetThreadExecutionState(ES_CONTINUOUS);
                            RoUninitialize();
                        }
                        return;
                    }
                };

                let mut first_frame_logged = false;
                let mut frame_idx = 0u64;
                let dump_dir = std::env::var_os("RECBIRD_DUMP_DIR").map(PathBuf::from);

                let mut vproc: Option<GpuVideoProcessor> = None;
                let frame_interval_100ns = (10_000_000i64) / (fps as i64);

                let timer = unsafe {
                    CreateWaitableTimerExW(
                        None,
                        None,
                        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                        TIMER_ALL_ACCESS.0,
                    )
                    .ok()
                };

                let mut last_good_frame: Option<crate::capture::CapturedFrame> = None;

                while !p_stop.load(Ordering::Relaxed) {
                    if let Some(t) = timer {
                        let due_time: i64 = -(frame_interval_100ns); // relative 100ns
                        unsafe {
                            let _ = SetWaitableTimer(t, &due_time, 0, None, None, false);
                            let _ = WaitForSingleObject(t, 100);
                        }
                    } else {
                        thread::sleep(Duration::from_micros((1_000_000 / fps) as u64));
                    }

                    if p_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if p_paused.load(Ordering::Relaxed) {
                        continue;
                    }

                    if let Some(f) = capture.take_or_peek_latest() {
                        if !first_frame_logged {
                            tracing::info!(
                                "Step 4: First frame received: {}x{}",
                                f.content_size.Width,
                                f.content_size.Height
                            );
                            first_frame_logged = true;
                        }
                        last_good_frame = Some(f);
                    }

                    let Some(ref src_frame) = last_good_frame else {
                        continue;
                    };

                    let src_w = src_frame.content_size.Width.max(2) as u32;
                    let src_h = src_frame.content_size.Height.max(2) as u32;

                    if vproc.is_none() {
                        match GpuVideoProcessor::new(&d3d, src_w, src_h, out_w, out_h) {
                            Ok(vp) => vproc = Some(vp),
                            Err(e) => {
                                tracing::error!("GpuVideoProcessor init failed: {e:?}");
                                break;
                            }
                        }
                    }

                    // Crop invisible DWM frame borders when capturing a window
                    let mut crop_rect = RECT {
                        left: 0,
                        top: 0,
                        right: src_w as i32,
                        bottom: src_h as i32,
                    };
                    if let CaptureTarget::Window { hwnd, .. } = p_target {
                        AntiMinimizeGuard::snapshot_placement(hwnd);
                        if let Some(info) = inspect_window(HWND(hwnd as *mut _)) {
                            let l = (info.extended_bounds.left - info.window_rect.left).max(0);
                            let t = (info.extended_bounds.top - info.window_rect.top).max(0);
                            let r = (l + info.extended_bounds.width() as i32).min(src_w as i32);
                            let b = (t + info.extended_bounds.height() as i32).min(src_h as i32);
                            if r - l >= 2 && b - t >= 2 {
                                crop_rect = RECT {
                                    left: l,
                                    top: t,
                                    right: r,
                                    bottom: b,
                                };
                            }
                        }
                    }

                    let crop_w = (crop_rect.right - crop_rect.left).max(2) as u32;
                    let crop_h = (crop_rect.bottom - crop_rect.top).max(2) as u32;
                    let (src_rect, dst_rect) = match p_follow_mode {
                        FollowMode::FollowWindowDimensions => {
                            if crop_w <= out_w
                                && crop_h <= out_h
                                && crop_w >= disp_w.saturating_sub(15)
                                && crop_h >= disp_h.saturating_sub(15)
                            {
                                // 1:1 physical pixel mapping (never resample!)
                                compute_1to1_pad_rects(crop_rect, out_w, out_h)
                            } else {
                                let allow_upscale =
                                    matches!(p_resize_policy, ResizePolicy::FixedCanvasScaleToFit);
                                let (_, d) = compute_fit_rects(crop_w, crop_h, disp_w, disp_h, allow_upscale);
                                (crop_rect, d)
                            }
                        }
                        FollowMode::FixedRecordingDimension => compute_fixed_region_rects(
                            crop_rect,
                            out_w,
                            out_h,
                            p_fixed_dim.anchor,
                            p_fixed_dim.offset_x,
                            p_fixed_dim.offset_y,
                        ),
                    };

                    if let Some(ref mut vp) = vproc {
                        match vp.process_frame(&d3d, &src_frame.texture, src_rect, dst_rect) {
                            Ok(nv12_tex) => {
                                frame_idx += 1;
                                if frame_idx == 5 {
                                    if let Some(ref dir) = dump_dir {
                                        let _ = debug_dump_texture_png(
                                            &d3d,
                                            &src_frame.texture,
                                            &dir.join("1_capture.png"),
                                        );
                                        let _ = debug_dump_texture_png(
                                            &d3d,
                                            &nv12_tex,
                                            &dir.join("2_pre_encode.png"),
                                        );
                                    }
                                }
                                let pts_100ns = p_clock.lock().elapsed_active_ns() / 100;
                                let msg = PacedGpuFrame {
                                    texture: nv12_tex,
                                    pts_100ns,
                                    duration_100ns: frame_interval_100ns,
                                };
                                match frame_tx.try_send(msg) {
                                    Ok(()) => {}
                                    Err(TrySendError::Full(_)) => {
                                        p_dropped.fetch_add(1, Ordering::Relaxed);
                                    }
                                    Err(TrySendError::Disconnected(_)) => break,
                                }
                            }
                            Err(e) => {
                                tracing::warn!("GPU frame process failed: {e:?}");
                            }
                        }
                    }
                }

                drop(last_good_frame);
                drop(vproc);
                capture.stop();
                drop(capture);
                drop(frame_tx);
                if let Some(t) = timer {
                    unsafe {
                        let _ = CloseHandle(t);
                    }
                }
                unsafe {
                    let _ = SetThreadExecutionState(ES_CONTINUOUS);
                    RoUninitialize();
                }
            })?;

        Ok(Self {
            stop_flag,
            paused_flag,
            dropped_frames,
            encoded_frames,
            packets_written,
            bytes_written,
            active_encoder,
            last_error,
            output_path: cfg.output_path,
            clock,
            audio_mgr,
            anti_minimize_guard,
            pacer_thread: Some(pacer_thread),
            encode_thread: Some(encode_thread),
            mux_thread: Some(mux_thread),
        })
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }

    pub fn pause(&self) {
        self.paused_flag.store(true, Ordering::Relaxed);
        if let Some(ref am) = self.audio_mgr {
            am.set_paused(true);
        }
        self.clock.lock().pause();
    }

    pub fn resume(&self) {
        self.clock.lock().resume();
        if let Some(ref am) = self.audio_mgr {
            am.set_paused(false);
        }
        self.paused_flag.store(false, Ordering::Relaxed);
    }

    pub fn stats(&self) -> PipelineStats {
        PipelineStats {
            elapsed_ms: (self.clock.lock().elapsed_active_ns() / 1_000_000).max(0) as u64,
            bytes_written: self.bytes_written.load(Ordering::Relaxed),
            dropped_frames: self.dropped_frames.load(Ordering::Relaxed),
            encoded_frames: self.encoded_frames.load(Ordering::Relaxed),
            active_encoder: self.active_encoder.lock().clone(),
            audio_meters: self
                .audio_mgr
                .as_ref()
                .map(|m| m.meters())
                .unwrap_or_default(),
        }
    }

    pub fn stop(mut self) -> Result<PipelineStats> {
        tracing::info!("Pipeline stop requested");
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(am) = self.audio_mgr.take() {
            am.stop();
        }
        join_with_timeout(self.pacer_thread.take(), "pacer", Duration::from_secs(5));
        join_with_timeout(self.encode_thread.take(), "encode", Duration::from_secs(5));
        join_with_timeout(self.mux_thread.take(), "mux", Duration::from_secs(5));
        if let Some(guard) = self.anti_minimize_guard.take() {
            guard.stop();
        }
        let stats = self.stats();
        let mb_per_min = if stats.elapsed_ms > 0 {
            (stats.bytes_written as f64 / (1024.0 * 1024.0)) / (stats.elapsed_ms as f64 / 60_000.0)
        } else {
            0.0
        };
        let avg_bitrate_kbps = if stats.elapsed_ms > 0 {
            (stats.bytes_written * 8) / stats.elapsed_ms
        } else {
            0
        };
        let (gpu_name, gpu_driver) = crate::diagnostics::query_primary_gpu_info();
        let ffprobe_output = crate::diagnostics::run_ffprobe_summary(&self.output_path);
        let report = crate::diagnostics::PerRecordingReport {
            output_path: self.output_path.to_string_lossy().to_string(),
            gpu_name,
            gpu_driver,
            encoder_name: stats.active_encoder.clone(),
            is_fallback: stats.active_encoder.starts_with("MF "),
            fallback_reason: if stats.active_encoder.starts_with("MF ") {
                Some("Using Media Foundation H.264 (hardware MFT)".to_string())
            } else {
                None
            },
            applied_options: "NV12 BT.709 (Matrix=1, Range=1, Transfer=1, Primaries=1), 1:1 physical pixels".to_string(),
            rejected_options: "None".to_string(),
            capture_size: "See Step 4 log".to_string(),
            encode_size: "See ffprobe".to_string(),
            pixel_format: "nv12 / yuv420p".to_string(),
            color_tags: "bt709/bt709/bt709/tv".to_string(),
            target_fps: 60,
            encoded_frames: stats.encoded_frames,
            dropped_frames: stats.dropped_frames,
            bytes_written: stats.bytes_written,
            elapsed_ms: stats.elapsed_ms,
            avg_bitrate_kbps,
            mb_per_min,
            ffprobe_output,
        };
        crate::diagnostics::write_per_recording_log(&self.output_path, &report);

        tracing::info!(
            "Step 5b: Pipeline stopped: frame_count={}, packets_written={}, dropped_frames={}, path={}, size={} bytes ({:.2} MB/min)",
            stats.encoded_frames,
            self.packets_written.load(Ordering::Relaxed),
            stats.dropped_frames,
            self.output_path.display(),
            stats.bytes_written,
            mb_per_min
        );
        Ok(stats)
    }
}

fn join_with_timeout(handle: Option<JoinHandle<()>>, name: &str, timeout: Duration) {
    let Some(h) = handle else { return };
    let start = std::time::Instant::now();
    while !h.is_finished() {
        if start.elapsed() >= timeout {
            tracing::warn!("Timed out waiting for {name} thread after {:?}", timeout);
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = h.join();
}

/// Checks if an MKV file starts with a valid EBML header and contains at least one Cluster.
pub fn validate_mkv_file(path: &Path) -> Result<bool> {
    let data = std::fs::read(path).map_err(|e| anyhow!("read mkv: {e}"))?;
    if data.len() < 32 {
        return Ok(false);
    }
    let has_ebml = data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]);
    let has_cluster = data.windows(4).any(|w| w == [0x1F, 0x43, 0xB6, 0x75]);
    Ok(has_ebml && has_cluster)
}
