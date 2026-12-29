use recbird_engine::library::{is_mkv_unfinalized, repair_mkv_in_place};
use recbird_engine::pipeline::{validate_mkv_file, CaptureTarget, PipelineConfig, RecordingPipeline};
use recbird_engine::window_enum::{enumerate_monitors, enumerate_windows};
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
        audio: Default::default(),
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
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
        audio: Default::default(),
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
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
        audio: Default::default(),
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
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
fn pixel_exact_ffv1_bgr0_frame_hash_matches_100_percent() {
    use recbird_engine::config::{QualityPreset, VideoCodec};
    use recbird_engine::encoder::ffmpeg_hw::{find_ffmpeg_exe, FfmpegPipeEncoder};

    let Some(ffmpeg) = find_ffmpeg_exe() else {
        println!("ffmpeg.exe not found; skipping pixel-exact FFV1 test");
        return;
    };

    let out_path = std::env::temp_dir().join("recbird_ffv1_exact.mkv");
    let _ = std::fs::remove_file(&out_path);

    let w = 1366usize;
    let h = 768usize;
    let mut bgra = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            bgra[idx] = ((x * 7 + y * 3) & 0xFF) as u8;     // B
            bgra[idx + 1] = ((x * 3 + y * 11) & 0xFF) as u8; // G
            bgra[idx + 2] = ((x * 13 + y * 5) & 0xFF) as u8; // R
            bgra[idx + 3] = 255;
        }
    }

    let mut enc = FfmpegPipeEncoder::start(
        &out_path,
        w as u32,
        h as u32,
        30,
        VideoCodec::H264,
        QualityPreset::Lossless,
        false,
    )
    .expect("FFV1 start");
    enc.write_bgra_frame(&bgra).expect("write frame");
    enc.finish().expect("finish");

    // Decode back to raw bgr0/bgra and verify every single R, G, B byte matches 100%
    let dec = std::process::Command::new(&ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-i",
            out_path.to_str().unwrap(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgra",
            "pipe:1",
        ])
        .output()
        .expect("decode ffv1");
    assert!(dec.status.success());
    assert_eq!(dec.stdout.len(), bgra.len());

    let mut mismatches = 0usize;
    for (a, b) in bgra.chunks_exact(4).zip(dec.stdout.chunks_exact(4)) {
        if a[0] != b[0] || a[1] != b[1] || a[2] != b[2] {
            mismatches += 1;
        }
    }
    println!("Pixel-exact FFV1 bgr0 mismatches out of {} pixels: {}", w * h, mismatches);
    assert_eq!(mismatches, 0, "Expected 0 RGB pixel mismatches in FFV1 lossless mode");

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
        audio: Default::default(),
        anti_minimize: false,
        codec: recbird_engine::config::VideoCodec::H264,
        quality: recbird_engine::QualityPreset::Best,
        sharp_text_444: false,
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
