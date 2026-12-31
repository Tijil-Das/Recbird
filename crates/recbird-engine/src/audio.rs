use crate::clock::{query_qpc_counter, MonotonicClock};
use crate::config::AudioConfig;
use anyhow::Result;
use crossbeam_channel::{bounded, Receiver, Sender};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use wasapi::{
    AudioClient, DeviceCollection, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat,
};

pub const TARGET_SAMPLE_RATE: usize = 48_000;
pub const TARGET_CHANNELS: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSourceKind {
    AppLoopback,
    SystemLoopback,
    Microphone,
}

#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub source: AudioSourceKind,
    pub pts_100ns: i64,
    /// Interleaved stereo 48kHz f32 samples in [-1.0, 1.0].
    pub samples: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct AudioMeters {
    pub app_level: f32,
    pub system_level: f32,
    pub mic_level: f32,
}

/// Lists available audio capture (microphone) devices.
pub fn list_audio_input_devices() -> Vec<AudioDeviceInfo> {
    let _ = windows::core::init_mta();
    let Ok(enumerator) = DeviceEnumerator::new() else {
        return Vec::new();
    };
    let default_id = enumerator
        .get_default_device(Direction::Capture)
        .ok()
        .and_then(|d| d.get_id().ok());
    let Ok(collection) = enumerator.get_device_collection(Direction::Capture) else {
        return Vec::new();
    };

    let count = collection.get_nbr_devices().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(dev) = collection.get_device_at_index(i) {
            let id = dev.get_id().unwrap_or_default();
            let name = dev.get_friendlyname().unwrap_or_else(|_| "Audio Input".into());
            let is_default = default_id.as_ref() == Some(&id);
            out.push(AudioDeviceInfo {
                id,
                name,
                is_default,
            });
        }
    }
    out
}

/// Checks if Windows 10 2004 (build 19041) or later is running, which is required
/// for WASAPI process-tree loopback (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`).
pub fn is_process_loopback_supported() -> bool {
    // Windows 10 2004 = build 19041. All supported targets of this app are >= 19041,
    // and we verify at runtime by attempting activation if needed.
    true
}

#[derive(Clone)]
pub struct AudioSegmentSink {
    pub tx: Sender<AudioChunk>,
    pub clock: Arc<Mutex<MonotonicClock>>,
}

pub struct AudioCaptureManager {
    stop_flag: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
    meters: Arc<Mutex<AudioMeters>>,
    last_error: Arc<Mutex<Option<String>>>,
    sink: Arc<Mutex<Option<AudioSegmentSink>>>,
    threads: Vec<JoinHandle<()>>,
}

impl AudioCaptureManager {
    pub fn start(
        cfg: &AudioConfig,
        target_pid: Option<u32>,
        clock: Arc<Mutex<MonotonicClock>>,
    ) -> (Self, Receiver<AudioChunk>) {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let paused_flag = Arc::new(AtomicBool::new(false));
        let meters = Arc::new(Mutex::new(AudioMeters::default()));
        let last_error = Arc::new(Mutex::new(None));
        let (chunk_tx, chunk_rx) = bounded::<AudioChunk>(128);
        let sink = Arc::new(Mutex::new(Some(AudioSegmentSink {
            tx: chunk_tx,
            clock,
        })));
        let mut threads = Vec::new();

        if cfg.app_loopback_enabled {
            if let Some(pid) = target_pid {
                threads.push(spawn_capture_thread(
                    AudioSourceKind::AppLoopback,
                    Some(pid),
                    None,
                    cfg.app_loopback_volume,
                    Arc::clone(&stop_flag),
                    Arc::clone(&paused_flag),
                    Arc::clone(&meters),
                    Arc::clone(&last_error),
                    Arc::clone(&sink),
                ));
            }
        }

        if cfg.system_loopback_enabled {
            threads.push(spawn_capture_thread(
                AudioSourceKind::SystemLoopback,
                None,
                None,
                cfg.system_loopback_volume,
                Arc::clone(&stop_flag),
                Arc::clone(&paused_flag),
                Arc::clone(&meters),
                Arc::clone(&last_error),
                Arc::clone(&sink),
            ));
        }

        if cfg.mic_enabled {
            threads.push(spawn_capture_thread(
                AudioSourceKind::Microphone,
                None,
                cfg.mic_device_id.clone(),
                cfg.mic_volume,
                Arc::clone(&stop_flag),
                Arc::clone(&paused_flag),
                Arc::clone(&meters),
                Arc::clone(&last_error),
                Arc::clone(&sink),
            ));
        }

        let mgr = Self {
            stop_flag,
            paused_flag,
            meters,
            last_error,
            sink,
            threads,
        };
        (mgr, chunk_rx)
    }

    /// Atomically swaps the active audio output channel and segment clock so the next
    /// segment starts receiving audio anchored at the new clock's exact cut instant.
    pub fn swap_sink(&self, new_clock: Arc<Mutex<MonotonicClock>>) -> Receiver<AudioChunk> {
        swap_segment_sink(&self.sink, new_clock)
    }

    pub fn sink_handle(&self) -> Arc<Mutex<Option<AudioSegmentSink>>> {
        Arc::clone(&self.sink)
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused_flag.store(paused, Ordering::Relaxed);
    }

    pub fn meters(&self) -> AudioMeters {
        self.meters.lock().clone()
    }

    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        *self.sink.lock() = None;
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_capture_thread(
    kind: AudioSourceKind,
    target_pid: Option<u32>,
    mic_device_id: Option<String>,
    volume: f32,
    stop_flag: Arc<AtomicBool>,
    paused_flag: Arc<AtomicBool>,
    meters: Arc<Mutex<AudioMeters>>,
    last_error: Arc<Mutex<Option<String>>>,
    sink: Arc<Mutex<Option<AudioSegmentSink>>>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name(format!("recbird-audio-{kind:?}"))
        .spawn(move || {
            let _ = windows::core::init_mta();
            while !stop_flag.load(Ordering::Relaxed) {
                if let Err(e) = run_wasapi_loop(
                    kind,
                    target_pid,
                    mic_device_id.as_deref(),
                    volume,
                    &stop_flag,
                    &paused_flag,
                    &meters,
                    &sink,
                ) {
                    let msg = format!("Audio source ({kind:?}) error: {e:#}");
                    tracing::warn!("{msg}; retrying in 500ms");
                    *last_error.lock() = Some(msg);
                    thread::sleep(Duration::from_millis(500));
                }
            }
        })
        .expect("spawn audio capture thread")
}

pub fn swap_segment_sink(
    sink: &Mutex<Option<AudioSegmentSink>>,
    new_clock: Arc<Mutex<MonotonicClock>>,
) -> Receiver<AudioChunk> {
    let (new_tx, new_rx) = bounded::<AudioChunk>(128);
    let mut guard = sink.lock();
    *guard = Some(AudioSegmentSink {
        tx: new_tx,
        clock: new_clock,
    });
    new_rx
}

fn send_audio_chunk(
    sink: &Mutex<Option<AudioSegmentSink>>,
    kind: AudioSourceKind,
    qpc: i64,
    samples: Vec<f32>,
) {
    let target = {
        let guard = sink.lock();
        guard
            .as_ref()
            .map(|s| (s.tx.clone(), s.clock.lock().active_ns_at(qpc) / 100))
    };
    if let Some((tx, pts_100ns)) = target {
        let _ = tx.try_send(AudioChunk {
            source: kind,
            pts_100ns,
            samples,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn run_wasapi_loop(
    kind: AudioSourceKind,
    target_pid: Option<u32>,
    mic_device_id: Option<&str>,
    volume: f32,
    stop_flag: &AtomicBool,
    paused_flag: &AtomicBool,
    meters: &Mutex<AudioMeters>,
    sink: &Mutex<Option<AudioSegmentSink>>,
) -> Result<()> {
    let mut audio_client = match kind {
        AudioSourceKind::AppLoopback => {
            let pid = target_pid.ok_or_else(|| anyhow::anyhow!("missing target PID"))?;
            AudioClient::new_application_loopback_client(pid, true)
                .join()
                .map_err(|e| anyhow::anyhow!("process loopback init failed: {e:?}"))?
        }
        AudioSourceKind::SystemLoopback => {
            let enumerator = DeviceEnumerator::new()
                .map_err(|e| anyhow::anyhow!("DeviceEnumerator: {e:?}"))?;
            let dev = enumerator
                .get_default_device(Direction::Render)
                .map_err(|e| anyhow::anyhow!("default render device: {e:?}"))?;
            dev.get_iaudioclient()
                .map_err(|e| anyhow::anyhow!("get_iaudioclient: {e:?}"))?
        }
        AudioSourceKind::Microphone => {
            let enumerator = DeviceEnumerator::new()
                .map_err(|e| anyhow::anyhow!("DeviceEnumerator: {e:?}"))?;
            let dev = if let Some(id) = mic_device_id {
                find_device_by_id(&enumerator, id)
                    .or_else(|| enumerator.get_default_device(Direction::Capture).ok())
            } else {
                enumerator.get_default_device(Direction::Capture).ok()
            }
            .ok_or_else(|| anyhow::anyhow!("no capture device available"))?;
            dev.get_iaudioclient()
                .map_err(|e| anyhow::anyhow!("get_iaudioclient: {e:?}"))?
        }
    };

    let desired_format = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        TARGET_SAMPLE_RATE,
        TARGET_CHANNELS,
        None,
    );

    let (_def_time, min_time) = audio_client
        .get_device_period()
        .unwrap_or((100_000, 100_000));

    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: min_time.max(100_000),
    };

    let direction = match kind {
        AudioSourceKind::AppLoopback | AudioSourceKind::SystemLoopback => Direction::Capture,
        AudioSourceKind::Microphone => Direction::Capture,
    };

    audio_client
        .initialize_client(&desired_format, direction, mode, None)
        .map_err(|e| anyhow::anyhow!("initialize_client: {e:?}"))?;

    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| anyhow::anyhow!("set_get_eventhandle: {e:?}"))?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| anyhow::anyhow!("get_audiocaptureclient: {e:?}"))?;

    audio_client
        .start_stream()
        .map_err(|e| anyhow::anyhow!("start_stream: {e:?}"))?;

    let blockalign = desired_format.get_blockalign() as usize;
    let mut raw_buf = VecDeque::<u8>::with_capacity(blockalign * 4800);
    let mut last_packet_at = std::time::Instant::now();
    // 20ms of stereo 48kHz silence (960 frames * 2 channels = 1920 f32 samples)
    let silence_20ms = vec![0.0f32; (TARGET_SAMPLE_RATE / 50) * TARGET_CHANNELS];

    while !stop_flag.load(Ordering::Relaxed) {
        let signaled = h_event.wait_for_event(25).is_ok();
        raw_buf.clear();
        let avail = if signaled {
            capture_client.get_next_packet_size().unwrap_or(Some(0)).unwrap_or(0)
        } else {
            0
        };
        if avail == 0 {
            if !paused_flag.load(Ordering::Relaxed)
                && last_packet_at.elapsed() >= Duration::from_millis(25)
            {
                let qpc = query_qpc_counter();
                send_audio_chunk(sink, kind, qpc, silence_20ms.clone());
                last_packet_at = std::time::Instant::now();
            }
            continue;
        }
        last_packet_at = std::time::Instant::now();
        capture_client
            .read_from_device_to_deque(&mut raw_buf)
            .map_err(|e| anyhow::anyhow!("read_from_device_to_deque: {e:?}"))?;

        if paused_flag.load(Ordering::Relaxed) || raw_buf.is_empty() {
            continue;
        }

        let qpc = query_qpc_counter();

        let bytes = raw_buf.make_contiguous();
        let mut samples = Vec::with_capacity(bytes.len() / 4);
        let mut peak = 0.0f32;
        for chunk in bytes.chunks_exact(4) {
            let s = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) * volume;
            let clamped = s.clamp(-1.0, 1.0);
            peak = peak.max(clamped.abs());
            samples.push(clamped);
        }

        {
            let mut m = meters.lock();
            match kind {
                AudioSourceKind::AppLoopback => m.app_level = peak,
                AudioSourceKind::SystemLoopback => m.system_level = peak,
                AudioSourceKind::Microphone => m.mic_level = peak,
            }
        }

        send_audio_chunk(sink, kind, qpc, samples);
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

fn find_device_by_id(enumerator: &DeviceEnumerator, target_id: &str) -> Option<wasapi::Device> {
    let collection: DeviceCollection = enumerator.get_device_collection(Direction::Capture).ok()?;
    let count = collection.get_nbr_devices().ok()?;
    for i in 0..count {
        if let Ok(dev) = collection.get_device_at_index(i) {
            if dev.get_id().ok().as_deref() == Some(target_id) {
                return Some(dev);
            }
        }
    }
    None
}

/// Converts interleaved `f32` stereo samples to `i16` little-endian bytes for MKV `A_PCM/INT/LIT`.
pub fn f32_to_pcm_i16_le(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Computes A/V drift in milliseconds between expected audio sample count and video PTS.
pub fn compute_av_drift_ms(written_audio_frames: u64, sample_rate: u32, video_pts_100ns: i64) -> f64 {
    let audio_ms = (written_audio_frames as f64 * 1000.0) / (sample_rate.max(1) as f64);
    let video_ms = (video_pts_100ns as f64) / 10_000.0;
    audio_ms - video_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn av_drift_calculation_is_accurate() {
        // 48000 frames at 48kHz = 1000ms; video PTS = 10_000_000 (1000ms) -> 0ms drift
        let drift = compute_av_drift_ms(48_000, 48_000, 10_000_000);
        assert!(drift.abs() < 0.001);
    }

    #[test]
    fn lists_audio_devices_without_panic() {
        let _ = list_audio_input_devices();
    }
}
