use crate::anti_minimize::{AntiMinimizeGuard, ProtectionNotice};
use crate::audio::{
    f32_to_pcm_i16_le, swap_segment_sink, AudioCaptureManager, AudioChunk, AudioMeters,
};
use crate::capture::WgcCapture;
use crate::clock::{query_qpc_counter, MonotonicClock};
use crate::config::{
    AudioConfig, FixedDimensionRegion, FollowMode, QualityPreset, ResizePolicy, VideoCodec,
};
use crate::encoder::mf_h264::MfH264Encoder;
use crate::encoder::mkv_writer::MkvMuxer;
use crate::encoder::{EncodedPacket, EncoderConfig, VideoEncoder};
use crate::gpu::{
    compute_1to1_pad_rects, compute_fit_rects, compute_fixed_region_rects, debug_dump_texture_png,
    D3D11Context, GpuVideoProcessor,
};
use crate::window_enum::inspect_window;
use anyhow::{anyhow, Context, Result};
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use parking_lot::{Condvar, Mutex};
use std::fmt;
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
pub struct SegmentRotatedInfo {
    pub completed_part: u32,
    pub completed_output_path: PathBuf,
    pub completed_elapsed_ms: u64,
    pub completed_bytes_written: u64,
    pub completed_encoded_frames: u64,
    pub new_part: u32,
    pub new_output_path: PathBuf,
    pub new_encoder_name: String,
    pub total_elapsed_ms: u64,
}

#[derive(Clone)]
pub struct SegmentRotationConfig {
    pub interval: Duration,
    pub next_output_path: Arc<dyn Fn(u32) -> PathBuf + Send + Sync>,
    pub on_rotated: Option<Arc<dyn Fn(SegmentRotatedInfo) + Send + Sync>>,
}

impl fmt::Debug for SegmentRotationConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentRotationConfig")
            .field("interval", &self.interval)
            .finish()
    }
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
    pub auto_split: Option<SegmentRotationConfig>,
}

#[derive(Debug, Clone, Default)]
pub struct PipelineStats {
    pub elapsed_ms: u64,
    pub total_elapsed_ms: u64,
    pub part_number: u32,
    pub current_output_path: PathBuf,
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

#[derive(Clone)]
struct SegmentView {
    part_number: u32,
    prior_elapsed_ms: u64,
    output_path: PathBuf,
    clock: Arc<Mutex<MonotonicClock>>,
    dropped_frames: Arc<AtomicU64>,
    encoded_frames: Arc<AtomicU64>,
    packets_written: Arc<AtomicU64>,
    bytes_written: Arc<AtomicU64>,
    active_encoder: Arc<Mutex<String>>,
    last_error: Arc<Mutex<Option<String>>>,
}

struct ActiveSegment {
    view: SegmentView,
    frame_tx: Sender<PacedGpuFrame>,
    encode_thread: JoinHandle<()>,
    mux_thread: JoinHandle<()>,
    encoder_released: Arc<(Mutex<bool>, Condvar)>,
}

struct SegmentSpawnParams {
    d3d: Arc<D3D11Context>,
    enc_cfg: EncoderConfig,
    output_path: PathBuf,
    out_w: u32,
    out_h: u32,
    disp_w: u32,
    disp_h: u32,
    has_audio: bool,
    part_number: u32,
    prior_elapsed_ms: u64,
    clock: Arc<Mutex<MonotonicClock>>,
    audio_rx: Option<Receiver<AudioChunk>>,
    initial_encoder_name: String,
    wait_for_prev_encoder: Option<Arc<(Mutex<bool>, Condvar)>>,
}

fn spawn_segment(params: SegmentSpawnParams) -> Result<ActiveSegment> {
    let muxer = MkvMuxer::create(
        &params.output_path,
        params.out_w,
        params.out_h,
        params.disp_w,
        params.disp_h,
        params.has_audio,
    )
    .with_context(|| format!("Failed to create MKV at {}", params.output_path.display()))?;

    let dropped_frames = Arc::new(AtomicU64::new(0));
    let encoded_frames = Arc::new(AtomicU64::new(0));
    let packets_written = Arc::new(AtomicU64::new(0));
    let bytes_written = Arc::new(AtomicU64::new(0));
    let active_encoder = Arc::new(Mutex::new(params.initial_encoder_name));
    let last_error = Arc::new(Mutex::new(None));
    let encoder_released = Arc::new((Mutex::new(false), Condvar::new()));

    // Generous bounded queue (~0.5s at high FPS, >=32 frames) so encoder handover never blocks pacer
    let queue_cap = ((params.enc_cfg.fps as usize).clamp(30, 240) / 2).max(32);
    let (frame_tx, frame_rx) = bounded::<PacedGpuFrame>(queue_cap);
    let (pkt_tx, pkt_rx) = bounded::<EncodedPacket>(64);

    // 1. Muxer Thread
    let mux_bytes = Arc::clone(&bytes_written);
    let mux_pkts = Arc::clone(&packets_written);
    let mux_err = Arc::clone(&last_error);
    let mut audio_rx = params.audio_rx;
    let mux_thread = thread::Builder::new()
        .name(format!("recbird-mux-p{}", params.part_number))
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
                        recv(arx) -> res => match res {
                            Ok(chunk) => {
                                let pcm = f32_to_pcm_i16_le(&chunk.samples);
                                let _ = muxer.write_audio_pcm(&pcm, chunk.pts_100ns, 2);
                            }
                            Err(_) => {
                                audio_rx = None;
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
            if let Some(ref arx) = audio_rx {
                while let Ok(chunk) = arx.try_recv() {
                    let pcm = f32_to_pcm_i16_le(&chunk.samples);
                    let _ = muxer.write_audio_pcm(&pcm, chunk.pts_100ns, 2);
                }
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

    // 2. Video Encode Thread
    let enc_count = Arc::clone(&encoded_frames);
    let enc_err = Arc::clone(&last_error);
    let enc_d3d = Arc::clone(&params.d3d);
    let enc_name_arc = Arc::clone(&active_encoder);
    let enc_cfg = params.enc_cfg;
    let wait_prev = params.wait_for_prev_encoder;
    let enc_released_sig = Arc::clone(&encoder_released);
    let encode_thread = thread::Builder::new()
        .name(format!("recbird-encode-p{}", params.part_number))
        .spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            if let Some(prev) = wait_prev {
                let (lock, cvar) = &*prev;
                let mut done = lock.lock();
                if !*done {
                    let _ = cvar.wait_for(&mut done, Duration::from_secs(3));
                }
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
                    let (lock, cvar) = &*enc_released_sig;
                    *lock.lock() = true;
                    cvar.notify_all();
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
            // Drop encoder and free MFT/DXGI resources BEFORE signaling next segment
            drop(encoder);
            {
                let (lock, cvar) = &*enc_released_sig;
                *lock.lock() = true;
                cvar.notify_all();
            }
            drop(pkt_tx);
            unsafe {
                RoUninitialize();
            }
        })?;

    Ok(ActiveSegment {
        view: SegmentView {
            part_number: params.part_number,
            prior_elapsed_ms: params.prior_elapsed_ms,
            output_path: params.output_path,
            clock: params.clock,
            dropped_frames,
            encoded_frames,
            packets_written,
            bytes_written,
            active_encoder,
            last_error,
        },
        frame_tx,
        encode_thread,
        mux_thread,
        encoder_released,
    })
}

fn finalize_segment(seg: ActiveSegment, fps: u32, frozen_elapsed_ms: Option<u64>) {
    drop(seg.frame_tx);
    join_with_timeout(Some(seg.encode_thread), "encode", Duration::from_secs(5));
    join_with_timeout(Some(seg.mux_thread), "mux", Duration::from_secs(5));

    let elapsed_ms = frozen_elapsed_ms
        .unwrap_or_else(|| (seg.view.clock.lock().elapsed_active_ns() / 1_000_000).max(0) as u64);
    let bytes_written = seg.view.bytes_written.load(Ordering::Relaxed);
    let encoded_frames = seg.view.encoded_frames.load(Ordering::Relaxed);
    let dropped_frames = seg.view.dropped_frames.load(Ordering::Relaxed);
    let active_encoder = seg.view.active_encoder.lock().clone();

    let mb_per_min = if elapsed_ms > 0 {
        (bytes_written as f64 / (1024.0 * 1024.0)) / (elapsed_ms as f64 / 60_000.0)
    } else {
        0.0
    };
    let avg_bitrate_kbps = if elapsed_ms > 0 {
        (bytes_written * 8) / elapsed_ms
    } else {
        0
    };
    let (gpu_name, gpu_driver) = crate::diagnostics::query_primary_gpu_info();
    let ffprobe_output = crate::diagnostics::run_ffprobe_summary(&seg.view.output_path);
    let report = crate::diagnostics::PerRecordingReport {
        output_path: seg.view.output_path.to_string_lossy().to_string(),
        gpu_name,
        gpu_driver,
        encoder_name: active_encoder.clone(),
        is_fallback: active_encoder.starts_with("MF "),
        fallback_reason: if active_encoder.starts_with("MF ") {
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
        target_fps: fps,
        encoded_frames,
        dropped_frames,
        bytes_written,
        elapsed_ms,
        avg_bitrate_kbps,
        mb_per_min,
        ffprobe_output,
    };
    crate::diagnostics::write_per_recording_log(&seg.view.output_path, &report);

    tracing::info!(
        "Step 5b: Pipeline part {} stopped: frame_count={}, packets_written={}, dropped_frames={}, path={}, size={} bytes ({:.2} MB/min)",
        seg.view.part_number,
        encoded_frames,
        seg.view.packets_written.load(Ordering::Relaxed),
        dropped_frames,
        seg.view.output_path.display(),
        bytes_written,
        mb_per_min
    );
}

pub struct RecordingPipeline {
    stop_flag: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
    active: Arc<Mutex<SegmentView>>,
    session_error: Arc<Mutex<Option<String>>>,
    audio_mgr: Option<AudioCaptureManager>,
    anti_minimize_guard: Option<AntiMinimizeGuard>,
    pacer_thread: Option<JoinHandle<()>>,
}

impl RecordingPipeline {
    pub fn start(cfg: PipelineConfig) -> Result<Self> {
        let fps = cfg.fps.clamp(1, 240);
        // H.264 hardware encoders (especially Intel QSV) require 16-pixel macroblock-aligned NV12 surfaces.
        // Align to 16px without black bars (1:1 physical pixels, no resampling).
        let disp_w = (cfg.width & !15).max(16);
        let disp_h = (cfg.height & !15).max(16);
        let out_w = disp_w;
        let out_h = disp_h;

        tracing::info!("Step 1: Target {:?}, output={}", cfg.target, cfg.output_path.display());

        let d3d = Arc::new(D3D11Context::new().context("D3D11Context::new")?);

        let enc_cfg = EncoderConfig {
            width: out_w,
            height: out_h,
            fps,
            bitrate_bps: cfg.bitrate_bps,
            keyframe_interval_secs: 2,
            prefer_hardware: cfg.prefer_hardware,
        };

        let has_audio = (cfg.audio.app_loopback_enabled && cfg.target_pid.is_some())
            || cfg.audio.system_loopback_enabled
            || cfg.audio.mic_enabled;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let paused_flag = Arc::new(AtomicBool::new(false));
        let session_error = Arc::new(Mutex::new(None));
        let clock = Arc::new(Mutex::new(MonotonicClock::start_now()));

        let (audio_mgr, initial_audio_rx) = if has_audio {
            let (mgr, rx) =
                AudioCaptureManager::start(&cfg.audio, cfg.target_pid, Arc::clone(&clock));
            (Some(mgr), Some(rx))
        } else {
            (None, None)
        };
        let audio_sink_handle = audio_mgr.as_ref().map(|m| m.sink_handle());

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

        let initial_seg = spawn_segment(SegmentSpawnParams {
            d3d: Arc::clone(&d3d),
            enc_cfg: enc_cfg.clone(),
            output_path: cfg.output_path.clone(),
            out_w,
            out_h,
            disp_w,
            disp_h,
            has_audio,
            part_number: 1,
            prior_elapsed_ms: 0,
            clock,
            audio_rx: initial_audio_rx,
            initial_encoder_name: "MF H.264 (initializing)".to_string(),
            wait_for_prev_encoder: None,
        })?;

        let active = Arc::new(Mutex::new(initial_seg.view.clone()));

        // 3. Capture + GPU Process + CFR Pacer Thread (also coordinates zero-gap segment rotation)
        let p_stop = Arc::clone(&stop_flag);
        let p_paused = Arc::clone(&paused_flag);
        let p_active = Arc::clone(&active);
        let p_session_err = Arc::clone(&session_error);
        let p_target = cfg.target.clone();
        let p_cursor = cfg.capture_cursor;
        let p_follow_mode = cfg.follow_mode;
        let p_resize_policy = cfg.resize_policy;
        let p_fixed_dim = cfg.fixed_dimension.clone();
        let p_auto_split = cfg.auto_split.clone();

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
                        *p_session_err.lock() = Some(msg);
                        finalize_segment(initial_seg, fps, None);
                        unsafe {
                            let _ = SetThreadExecutionState(ES_CONTINUOUS);
                            RoUninitialize();
                        }
                        return;
                    }
                };

                let mut cur_seg = initial_seg;
                let mut finalizers: Vec<JoinHandle<()>> = Vec::new();
                let split_ns = p_auto_split
                    .as_ref()
                    .map(|s| s.interval.as_nanos().min(i64::MAX as u128) as i64);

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
                let mut sec_captured: u64 = 0;
                let mut sec_duplicated: u64 = 0;
                let mut last_stat_log = std::time::Instant::now();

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
                        sec_captured += 1;
                    } else if last_good_frame.is_some() {
                        sec_duplicated += 1;
                    }

                    if last_stat_log.elapsed() >= Duration::from_secs(1) {
                        tracing::info!(
                            "Telemetry (1s, part {}): captured={}, duplicated={}, encoded_total={}, dropped_total={}, frame_q={}",
                            cur_seg.view.part_number,
                            sec_captured,
                            sec_duplicated,
                            cur_seg.view.encoded_frames.load(Ordering::Relaxed),
                            cur_seg.view.dropped_frames.load(Ordering::Relaxed),
                            cur_seg.frame_tx.len()
                        );
                        sec_captured = 0;
                        sec_duplicated = 0;
                        last_stat_log = std::time::Instant::now();
                    }

                    let Some(ref src_frame) = last_good_frame else {
                        continue;
                    };

                    // Check if configured auto stop & start duration has elapsed for this segment
                    let mut rotated_at_cut = false;
                    if let (Some(limit_ns), Some(rot_cfg)) = (split_ns, &p_auto_split) {
                        let now_qpc = query_qpc_counter();
                        let seg_active_ns = cur_seg.view.clock.lock().active_ns_at(now_qpc);
                        if seg_active_ns >= limit_ns {
                            let cut_qpc = now_qpc;
                            let completed_part = cur_seg.view.part_number;
                            let completed_elapsed_ms = (seg_active_ns / 1_000_000).max(0) as u64;
                            let new_part = completed_part + 1;
                            let new_prior_elapsed_ms = cur_seg
                                .view
                                .prior_elapsed_ms
                                .saturating_add(completed_elapsed_ms);
                            let new_output_path = (rot_cfg.next_output_path)(new_part);
                            let new_clock = Arc::new(Mutex::new(MonotonicClock::new_at(cut_qpc)));
                            let prev_encoder_hint = cur_seg.view.active_encoder.lock().clone();

                            let new_audio_rx = audio_sink_handle
                                .as_ref()
                                .map(|sink| swap_segment_sink(sink, Arc::clone(&new_clock)));

                            match spawn_segment(SegmentSpawnParams {
                                d3d: Arc::clone(&d3d),
                                enc_cfg: enc_cfg.clone(),
                                output_path: new_output_path.clone(),
                                out_w,
                                out_h,
                                disp_w,
                                disp_h,
                                has_audio,
                                part_number: new_part,
                                prior_elapsed_ms: new_prior_elapsed_ms,
                                clock: new_clock,
                                audio_rx: new_audio_rx,
                                initial_encoder_name: prev_encoder_hint.clone(),
                                wait_for_prev_encoder: Some(Arc::clone(&cur_seg.encoder_released)),
                            }) {
                                Ok(new_seg) => {
                                    {
                                        let mut active_guard = p_active.lock();
                                        if p_paused.load(Ordering::Acquire) {
                                            new_seg.view.clock.lock().pause_at(cut_qpc);
                                        }
                                        *active_guard = new_seg.view.clone();
                                    }
                                    let old_seg = std::mem::replace(&mut cur_seg, new_seg);

                                    // Reap any completed finalizer threads so OS thread handles don't accumulate
                                    let mut still_running = Vec::new();
                                    for h in finalizers.drain(..) {
                                        if h.is_finished() {
                                            let _ = h.join();
                                        } else {
                                            still_running.push(h);
                                        }
                                    }
                                    finalizers = still_running;

                                    let completed_output_path = old_seg.view.output_path.clone();
                                    let completed_bytes_written =
                                        old_seg.view.bytes_written.load(Ordering::Relaxed);
                                    let completed_encoded_frames =
                                        old_seg.view.encoded_frames.load(Ordering::Relaxed);

                                    tracing::info!(
                                        "Auto stop & start: rotating part {} ({}) -> part {} ({}) at exact cut instant",
                                        completed_part,
                                        completed_output_path.display(),
                                        new_part,
                                        new_output_path.display()
                                    );

                                    // Finalize & offload previous segment memory asynchronously
                                    if let Ok(fin_h) = thread::Builder::new()
                                        .name(format!("recbird-finalize-p{completed_part}"))
                                        .spawn(move || {
                                            finalize_segment(
                                                old_seg,
                                                fps,
                                                Some(completed_elapsed_ms),
                                            );
                                        })
                                    {
                                        finalizers.push(fin_h);
                                    }

                                    if let Some(ref cb) = rot_cfg.on_rotated {
                                        cb(SegmentRotatedInfo {
                                            completed_part,
                                            completed_output_path,
                                            completed_elapsed_ms,
                                            completed_bytes_written,
                                            completed_encoded_frames,
                                            new_part,
                                            new_output_path,
                                            new_encoder_name: prev_encoder_hint,
                                            total_elapsed_ms: new_prior_elapsed_ms,
                                        });
                                    }

                                    rotated_at_cut = true;
                                }
                                Err(e) => {
                                    let msg = format!("Auto stop & start failed to open next segment: {e:#}");
                                    tracing::error!("{msg}");
                                    *cur_seg.view.last_error.lock() = Some(msg);
                                    break;
                                }
                            }
                        }
                    }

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
                            let ext_w = info.extended_bounds.width();
                            let ext_h = info.extended_bounds.height();
                            // WGC on Win11 already excludes DWM invisible borders when content_size == extended_bounds
                            let l = if src_w > ext_w {
                                (info.extended_bounds.left - info.window_rect.left).max(0)
                            } else {
                                0
                            };
                            let t = if src_h > ext_h {
                                (info.extended_bounds.top - info.window_rect.top).max(0)
                            } else {
                                0
                            };
                            let r = (l + ext_w as i32).min(src_w as i32);
                            let b = (t + ext_h as i32).min(src_h as i32);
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
                            if crop_w >= disp_w && crop_h >= disp_h {
                                // 1:1 physical pixel crop to 16px-aligned canvas: ZERO black bars, ZERO resampling
                                compute_1to1_pad_rects(crop_rect, out_w, out_h)
                            } else if crop_w <= out_w
                                && crop_h <= out_h
                                && crop_w >= disp_w.saturating_sub(15)
                                && crop_h >= disp_h.saturating_sub(15)
                            {
                                compute_1to1_pad_rects(crop_rect, out_w, out_h)
                            } else {
                                let allow_upscale =
                                    matches!(p_resize_policy, ResizePolicy::FixedCanvasScaleToFit);
                                let (_, d) =
                                    compute_fit_rects(crop_w, crop_h, disp_w, disp_h, allow_upscale);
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
                        if cur_seg.view.encoded_frames.load(Ordering::Relaxed) == 0 {
                            tracing::info!(
                                "Part {} Frame 1 rects: content={}x{}, out={}x{}, src=({},{})->({},{}), dst=({},{})->({},{})",
                                cur_seg.view.part_number,
                                src_w, src_h, out_w, out_h,
                                src_rect.left, src_rect.top, src_rect.right, src_rect.bottom,
                                dst_rect.left, dst_rect.top, dst_rect.right, dst_rect.bottom
                            );
                        }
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
                                let pts_100ns = if rotated_at_cut {
                                    0
                                } else {
                                    cur_seg.view.clock.lock().elapsed_active_ns() / 100
                                };
                                let msg = PacedGpuFrame {
                                    texture: nv12_tex,
                                    pts_100ns,
                                    duration_100ns: frame_interval_100ns,
                                };
                                match cur_seg.frame_tx.try_send(msg) {
                                    Ok(()) => {}
                                    Err(TrySendError::Full(_)) => {
                                        cur_seg.view.dropped_frames.fetch_add(1, Ordering::Relaxed);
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
                drop(audio_sink_handle);
                finalize_segment(cur_seg, fps, None);
                for h in finalizers {
                    join_with_timeout(Some(h), "finalize", Duration::from_secs(10));
                }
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
            active,
            session_error,
            audio_mgr,
            anti_minimize_guard,
            pacer_thread: Some(pacer_thread),
        })
    }

    pub fn last_error(&self) -> Option<String> {
        if let Some(err) = self.session_error.lock().clone() {
            return Some(err);
        }
        if let Some(err) = self.active.lock().last_error.lock().clone() {
            return Some(err);
        }
        if let Some(ref am) = self.audio_mgr {
            if let Some(aerr) = am.last_error() {
                return Some(aerr);
            }
        }
        None
    }

    pub fn pause(&self) {
        let seg = self.active.lock().clone();
        self.paused_flag.store(true, Ordering::Release);
        if let Some(ref am) = self.audio_mgr {
            am.set_paused(true);
        }
        seg.clock.lock().pause();
    }

    pub fn resume(&self) {
        let seg = self.active.lock().clone();
        seg.clock.lock().resume();
        if let Some(ref am) = self.audio_mgr {
            am.set_paused(false);
        }
        self.paused_flag.store(false, Ordering::Release);
    }

    pub fn stats(&self) -> PipelineStats {
        let seg = self.active.lock().clone();
        let elapsed_ms = (seg.clock.lock().elapsed_active_ns() / 1_000_000).max(0) as u64;
        PipelineStats {
            elapsed_ms,
            total_elapsed_ms: seg.prior_elapsed_ms.saturating_add(elapsed_ms),
            part_number: seg.part_number,
            current_output_path: seg.output_path,
            bytes_written: seg.bytes_written.load(Ordering::Relaxed),
            dropped_frames: seg.dropped_frames.load(Ordering::Relaxed),
            encoded_frames: seg.encoded_frames.load(Ordering::Relaxed),
            active_encoder: seg.active_encoder.lock().clone(),
            audio_meters: self
                .audio_mgr
                .as_ref()
                .map(|m| m.meters())
                .unwrap_or_default(),
        }
    }

    pub fn stop(mut self) -> Result<PipelineStats> {
        tracing::info!("Pipeline stop requested");
        self.active.lock().clock.lock().pause();
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(am) = self.audio_mgr.take() {
            am.stop();
        }
        join_with_timeout(self.pacer_thread.take(), "pacer", Duration::from_secs(15));
        if let Some(guard) = self.anti_minimize_guard.take() {
            guard.stop();
        }
        Ok(self.stats())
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
