use recbird_engine::library::{is_mkv_unfinalized, repair_mkv_in_place};
use recbird_engine::pipeline::{
    validate_mkv_file, CaptureTarget, PipelineConfig, RecordingPipeline, SegmentRotationConfig,
};
use recbird_engine::window_enum::{enumerate_monitors, enumerate_windows};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[test]
fn enumerates_windows_and_monitors() {
    let windows = enumerate_windows(false, std::process::id());
    let monitors = enumerate_monitors();
    println!("Found {} visible windows and {} monitors", windows.len(), monitors.len());
    assert!(!monitors.is_empty(), "Expected at least one monitor");
}

#[test]
fn records_window_to_valid_mkv() {
    let windows = enumerate_windows(false, std::process::id());
    let Some(target) = windows
        .into_iter()
        .find(|w| w.extended_bounds.width() >= 300 && w.extended_bounds.height() >= 200)
    else {
        println!("No capturable window in headless session; skipping WGC recording test");
        return;
    };

    let out_path = std::env::temp_dir().join("recbird_m2_smoke.mkv");
    let _ = std::fs::remove_file(&out_path);

    let cfg = PipelineConfig {
        target: CaptureTarget::Window {
            hwnd: target.hwnd,
            include_secondary: false,
        },
        target_pid: Some(target.pid),
        output_path: out_path.clone(),
        width: 1280,
        height: 720,
        fps: 30,
        bitrate_bps: 4_000_000,
        capture_cursor: true,
        prefer_hardware: true,
        follow_mode: recbird_engine::FollowMode::FollowWindowDimensions,
        resize_policy: recbird_engine::ResizePolicy::FixedCanvasScaleToFit,
        fixed_dimension: Default::default(),
        audio: recbird_engine::config::AudioConfig {
            app_loopback_enabled: false,
            system_loopback_enabled: true,
            mic_enabled: false,
            ..Default::default()
        },
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
        auto_split: None,
    };

    let pipeline = RecordingPipeline::start(cfg).expect("pipeline start");
    std::thread::sleep(Duration::from_millis(1500));
    let stats = pipeline.stop().expect("pipeline stop");

    println!(
        "Recorded {} frames, {} bytes, encoder={}",
        stats.encoded_frames, stats.bytes_written, stats.active_encoder
    );

    assert!(stats.encoded_frames >= 5, "Expected >=5 encoded frames, got {}", stats.encoded_frames);
    assert!(stats.bytes_written > 1024, "Expected >1KB MKV output, got {}", stats.bytes_written);
    assert!(validate_mkv_file(&out_path).unwrap(), "Invalid MKV structure");

    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn records_50_rapid_pause_resume_without_crash() {
    let windows = enumerate_windows(false, std::process::id());
    let Some(target) = windows
        .into_iter()
        .find(|w| w.extended_bounds.width() >= 300 && w.extended_bounds.height() >= 200)
    else {
        println!("No capturable window; skipping 50-pause test");
        return;
    };

    let out_path = std::env::temp_dir().join("recbird_50_pause.mkv");
    let _ = std::fs::remove_file(&out_path);

    let cfg = PipelineConfig {
        target: CaptureTarget::Window {
            hwnd: target.hwnd,
            include_secondary: false,
        },
        target_pid: None,
        output_path: out_path.clone(),
        width: 1280,
        height: 720,
        fps: 30,
        bitrate_bps: 4_000_000,
        capture_cursor: true,
        prefer_hardware: true,
        follow_mode: recbird_engine::FollowMode::FollowWindowDimensions,
        resize_policy: recbird_engine::ResizePolicy::FixedCanvasScaleToFit,
        fixed_dimension: Default::default(),
        audio: recbird_engine::config::AudioConfig {
            app_loopback_enabled: false,
            system_loopback_enabled: true,
            mic_enabled: false,
            ..Default::default()
        },
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
        auto_split: None,
    };

    let pipeline = RecordingPipeline::start(cfg).expect("pipeline start");
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..50 {
        pipeline.pause();
        std::thread::sleep(Duration::from_millis(10));
        pipeline.resume();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    let stats = pipeline.stop().expect("pipeline stop");

    assert!(stats.encoded_frames >= 5);
    assert!(validate_mkv_file(&out_path).unwrap());
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn detects_and_repairs_unfinalized_mkv() {
    let path = std::env::temp_dir().join("recbird_crash_repair.mkv");
    let mut data = vec![0x1A, 0x45, 0xDF, 0xA3, 0x80];
    // Segment ID + unknown size VINT (0x01FFFFFFFFFFFFFF)
    data.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    data.extend_from_slice(&[0u8; 64]);
    std::fs::write(&path, &data).unwrap();

    assert!(is_mkv_unfinalized(&path).unwrap());
    assert!(repair_mkv_in_place(&path).unwrap());
    assert!(!is_mkv_unfinalized(&path).unwrap());

    let _ = std::fs::remove_file(&path);
}

#[test]
fn records_1366x768_60fps_to_valid_mkv() {
    let windows = enumerate_windows(false, std::process::id());
    let Some(target) = windows
        .into_iter()
        .find(|w| w.extended_bounds.width() >= 300 && w.extended_bounds.height() >= 200)
    else {
        return;
    };

    let out_path = std::env::temp_dir().join("recbird_1366_60.mkv");
    let _ = std::fs::remove_file(&out_path);

    let cfg = PipelineConfig {
        target: CaptureTarget::Window {
            hwnd: target.hwnd,
            include_secondary: false,
        },
        target_pid: None,
        output_path: out_path.clone(),
        width: 1366,
        height: 768,
        fps: 60,
        bitrate_bps: 24_000_000,
        capture_cursor: true,
        prefer_hardware: true,
        follow_mode: recbird_engine::FollowMode::FollowWindowDimensions,
        resize_policy: recbird_engine::ResizePolicy::FixedCanvasScaleToFit,
        fixed_dimension: Default::default(),
        audio: recbird_engine::config::AudioConfig {
            app_loopback_enabled: false,
            system_loopback_enabled: true,
            mic_enabled: false,
            ..Default::default()
        },
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
        auto_split: None,
    };

    let pipeline = RecordingPipeline::start(cfg).expect("pipeline start");
    std::thread::sleep(Duration::from_secs(2));
    let err = pipeline.last_error();
    let stats = pipeline.stop().expect("pipeline stop");

    println!(
        "1366x768@60 result: frames={}, bytes={}, err={:?}",
        stats.encoded_frames, stats.bytes_written, err
    );
    assert!(err.is_none(), "Pipeline had encode error: {err:?}");
    assert!(stats.encoded_frames >= 10);
    assert!(validate_mkv_file(&out_path).unwrap());
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn records_10s_window_to_playable_mkv_with_step_logs() {
    let windows = enumerate_windows(false, std::process::id());
    let Some(target) = windows
        .into_iter()
        .find(|w| w.extended_bounds.width() >= 300 && w.extended_bounds.height() >= 200)
    else {
        println!("No capturable window >= 300x200; skipping 10s test");
        return;
    };

    let out_path = std::env::temp_dir().join("recbird_10s_test.mkv");
    let _ = std::fs::remove_file(&out_path);

    println!("Step 1: window handle={} title='{}'", target.hwnd, target.title);
    let cfg = PipelineConfig {
        target: CaptureTarget::Window {
            hwnd: target.hwnd,
            include_secondary: false,
        },
        target_pid: Some(target.pid),
        output_path: out_path.clone(),
        width: 1280,
        height: 720,
        fps: 30,
        bitrate_bps: 10_000_000,
        capture_cursor: true,
        prefer_hardware: true,
        follow_mode: recbird_engine::FollowMode::FollowWindowDimensions,
        resize_policy: recbird_engine::ResizePolicy::FixedCanvasScaleToFit,
        fixed_dimension: Default::default(),
        audio: recbird_engine::config::AudioConfig {
            app_loopback_enabled: false,
            system_loopback_enabled: true,
            mic_enabled: false,
            ..Default::default()
        },
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
        auto_split: None,
    };

    let pipeline = RecordingPipeline::start(cfg).expect("pipeline start");
    std::thread::sleep(Duration::from_secs(10));
    let stats = pipeline.stop().expect("pipeline stop");

    println!(
        "10s result: encoder='{}', frames={}, bytes={}, dropped={}",
        stats.active_encoder, stats.encoded_frames, stats.bytes_written, stats.dropped_frames
    );
    assert!(stats.encoded_frames >= 100, "Expected >=100 frames in 10s, got {}", stats.encoded_frames);
    assert!(stats.bytes_written > 10_000, "Expected >10KB MKV, got {}", stats.bytes_written);
    assert!(validate_mkv_file(&out_path).unwrap(), "Invalid MKV structure");

    // Verify with ffprobe if installed
    let ffprobe = std::path::Path::new("C:\\ffmpeg\\bin\\ffprobe.exe");
    if ffprobe.exists() {
        let out = std::process::Command::new(ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,width,height,r_frame_rate,pix_fmt",
                "-show_entries",
                "format=duration,size,bit_rate",
                "-of",
                "default=noprint_wrappers=1",
                out_path.to_str().unwrap(),
            ])
            .output()
            .expect("run ffprobe");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        println!("ffprobe stdout:\n{stdout}");
        assert!(out.status.success(), "ffprobe failed: {stderr}");
        assert!(stdout.contains("codec_name=h264"), "Expected h264 stream");
    }

    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn auto_stop_and_start_rotates_segments_seamlessly() {
    let windows = enumerate_windows(false, std::process::id());
    let Some(target) = windows
        .into_iter()
        .find(|w| w.extended_bounds.width() >= 300 && w.extended_bounds.height() >= 200)
    else {
        println!("No capturable window >= 300x200; skipping auto_stop_and_start test");
        return;
    };

    let dir = std::env::temp_dir().join("recbird_auto_split_test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let p1 = dir.join("part_1.mkv");
    let rotated_parts: Arc<Mutex<Vec<u32>>> = Arc::new(Mutex::new(Vec::new()));
    let rotated_clone = Arc::clone(&rotated_parts);
    let dir_clone = dir.clone();

    let cfg = PipelineConfig {
        target: CaptureTarget::Window {
            hwnd: target.hwnd,
            include_secondary: false,
        },
        target_pid: Some(target.pid),
        output_path: p1.clone(),
        width: 1280,
        height: 720,
        fps: 30,
        bitrate_bps: 4_000_000,
        capture_cursor: true,
        prefer_hardware: true,
        follow_mode: recbird_engine::FollowMode::FollowWindowDimensions,
        resize_policy: recbird_engine::ResizePolicy::FixedCanvasScaleToFit,
        fixed_dimension: Default::default(),
        audio: recbird_engine::config::AudioConfig {
            app_loopback_enabled: false,
            system_loopback_enabled: true,
            mic_enabled: false,
            ..Default::default()
        },
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
        auto_split: Some(SegmentRotationConfig {
            interval: Duration::from_secs(2),
            next_output_path: Arc::new(move |part| dir_clone.join(format!("part_{part}.mkv"))),
            on_rotated: Some(Arc::new(move |info| {
                rotated_clone.lock().unwrap().push(info.new_part);
            })),
        }),
    };

    let pipeline = RecordingPipeline::start(cfg).expect("pipeline start");
    std::thread::sleep(Duration::from_millis(5200));
    let err = pipeline.last_error();
    let stats = pipeline.stop().expect("pipeline stop");

    assert!(err.is_none(), "Pipeline had error: {err:?}");
    let parts = rotated_parts.lock().unwrap().clone();
    assert!(!parts.is_empty(), "Expected at least one auto rotation");
    assert!(stats.part_number >= 2, "Expected part_number >= 2, got {}", stats.part_number);
    assert!(validate_mkv_file(&p1).unwrap(), "Part 1 MKV invalid");
    let p2 = dir.join("part_2.mkv");
    assert!(validate_mkv_file(&p2).unwrap(), "Part 2 MKV invalid");

    let _ = std::fs::remove_dir_all(&dir);
}
