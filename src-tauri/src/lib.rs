mod updater;

use parking_lot::Mutex;
use recbird_engine::{
    audio::{list_audio_input_devices, AudioDeviceInfo},
    cleartype::{
        apply_grayscale_font_smoothing, default_cleartype_backup_path,
        restore_font_smoothing_if_backed_up,
    },
    diagnostics::{self, get_disk_free_bytes},
    encoder::EncoderCapabilities,
    exporter::{export_recording, ExportPreset, ExportResult},
    library::{
        list_recordings_in_dir, rename_recording_file, repair_mkv_in_place, write_markers_sidecar,
        MarkerRecord, RecordingItem,
    },
    naming::{resolve_sequential_output_path, resolve_unique_output_path, NamingContext},
    pipeline::{
        CaptureTarget, PipelineConfig, RecordingPipeline, SegmentRotatedInfo,
        SegmentRotationConfig,
    },
    presets::{compute_preset_summary, probe_encoder_capabilities, PresetSummary},
    state::StateTransition,
    window_enum::{
        capture_window_thumbnail_base64, configure_showup_bar_hwnd, enable_per_monitor_v2_dpi,
        enumerate_monitors, enumerate_windows, get_foreground_window_info,
        relaunch_chromium_gracefully, window_under_cursor, MonitorInfo, WindowInfo,
    },
    window_rules::{resolve_by_rules, RebindResult},
    AppConfig, EngineCommand, EngineSnapshot, FollowMode, QualityPreset, RecordingMode,
    RecordingState, StateMachine,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub config_path: PathBuf,
    pub state_machine: Mutex<StateMachine>,
    pub snapshot: Mutex<EngineSnapshot>,
    pub selected_hwnd: Mutex<Option<isize>>,
    pub selected_monitor: Mutex<Option<isize>>,
    pub pipeline: Mutex<Option<RecordingPipeline>>,
    pub markers: Mutex<Vec<MarkerRecord>>,
    pub shortcut_errors: Mutex<Vec<String>>,
    _log_guard: Option<diagnostics::LogGuard>,
}

fn resolve_output_path_for_part(
    cfg: &AppConfig,
    app_name: &str,
    title: &str,
    part: u32,
) -> PathBuf {
    if cfg.sequential_naming.enabled {
        resolve_sequential_output_path(
            &cfg.output_dir,
            &cfg.sequential_naming.prefix,
            &cfg.sequential_naming.equation,
            &cfg.sequential_naming.suffix,
            "mkv",
        )
    } else {
        let ctx = NamingContext {
            app: app_name.to_string(),
            title: title.to_string(),
            part,
            ..NamingContext::default()
        };
        resolve_unique_output_path(&cfg.output_dir, &cfg.filename_template, "mkv", &ctx)
    }
}

impl AppState {
    fn dispatch_command(&self, cmd: EngineCommand, app: &AppHandle) -> EngineSnapshot {
        let transition = {
            let mut sm = self.state_machine.lock();
            let prev = sm.state();
            let tr = sm.dispatch(cmd.clone(), Instant::now());
            tracing::info!("Command {:?} in state {:?} -> {:?}", cmd, prev, tr);
            tr
        };

        match transition {
            StateTransition::BeginStart => {
                {
                    let mut snap = self.snapshot.lock();
                    snap.state = RecordingState::Starting;
                    snap.error_message = None;
                }
                let cfg = self.config.lock().clone();
                let target = if cfg.follow_window {
                    let hwnd = self.selected_hwnd.lock().or_else(|| {
                        enumerate_windows(cfg.show_all_windows, std::process::id())
                            .first()
                            .map(|w| w.hwnd)
                    });
                    match hwnd {
                        Some(h) => CaptureTarget::Window {
                            hwnd: h,
                            include_secondary: cfg.include_secondary_windows,
                        },
                        None => {
                            let mut sm = self.state_machine.lock();
                            sm.on_error("No target window selected");
                            let mut snap = self.snapshot.lock();
                            snap.state = RecordingState::Error;
                            snap.error_message = Some("No target window selected".to_string());
                            let c = snap.clone();
                            let _ = app.emit("recording-status", &c);
                            return c;
                        }
                    }
                } else {
                    let mon = self
                        .selected_monitor
                        .lock()
                        .or_else(|| enumerate_monitors().first().map(|m| m.hmonitor));
                    match mon {
                        Some(h) => CaptureTarget::Monitor { hmonitor: h },
                        None => {
                            let mut sm = self.state_machine.lock();
                            sm.on_error("No monitor found");
                            let mut snap = self.snapshot.lock();
                            snap.state = RecordingState::Error;
                            snap.error_message = Some("No monitor found".to_string());
                            let c = snap.clone();
                            let _ = app.emit("recording-status", &c);
                            return c;
                        }
                    }
                };

                let (win_w, win_h, app_name, title, target_pid) = match &target {
                    CaptureTarget::Window { hwnd, .. } => {
                        let wins = enumerate_windows(true, std::process::id());
                        if let Some(w) = wins.into_iter().find(|w| w.hwnd == *hwnd) {
                            (
                                w.extended_bounds.width().max(640),
                                w.extended_bounds.height().max(360),
                                w.process_name,
                                w.title,
                                Some(w.pid),
                            )
                        } else {
                            (1280, 720, "Window".to_string(), "Capture".to_string(), None)
                        }
                    }
                    CaptureTarget::Monitor { hmonitor } => {
                        let mons = enumerate_monitors();
                        if let Some(m) = mons.into_iter().find(|m| m.hmonitor == *hmonitor) {
                            (m.width, m.height, "Monitor".to_string(), m.name, None)
                        } else {
                            (1920, 1080, "Monitor".to_string(), "Display".to_string(), None)
                        }
                    }
                };

                let out_path = resolve_output_path_for_part(&cfg, &app_name, &title, 1);

                let (width, height) = if cfg.follow_window
                    && cfg.follow_mode == FollowMode::FixedRecordingDimension
                {
                    (
                        cfg.fixed_dimension.width.max(64),
                        cfg.fixed_dimension.height.max(64),
                    )
                } else {
                    (win_w, win_h)
                };

                let preset = compute_preset_summary(
                    cfg.quality,
                    width,
                    height,
                    cfg.advanced_video.fps_override,
                    cfg.advanced_video.bitrate_kbps,
                );

                let auto_split = cfg.auto_stop_start.interval_secs().map(|secs| {
                    let cfg_rot = cfg.clone();
                    let app_name_rot = app_name.clone();
                    let title_rot = title.clone();
                    let app_rot = app.clone();
                    let st_rot = app.state::<Arc<AppState>>().inner().clone();
                    SegmentRotationConfig {
                        interval: Duration::from_secs(secs),
                        next_output_path: Arc::new(move |part| {
                            resolve_output_path_for_part(&cfg_rot, &app_name_rot, &title_rot, part)
                        }),
                        on_rotated: Some(Arc::new(move |info: SegmentRotatedInfo| {
                            let old_markers = std::mem::take(&mut *st_rot.markers.lock());
                            let _ = write_markers_sidecar(&info.completed_output_path, &old_markers);
                            let cloned = {
                                let mut snap = st_rot.snapshot.lock();
                                snap.part_number = info.new_part;
                                snap.current_output_path =
                                    Some(info.new_output_path.to_string_lossy().to_string());
                                snap.file_size_bytes = 0;
                                snap.elapsed_ms = 0;
                                snap.total_elapsed_ms = info.total_elapsed_ms;
                                snap.dropped_frames = 0;
                                snap.markers_count = 0;
                                snap.active_encoder = info.new_encoder_name;
                                snap.clone()
                            };
                            let _ = app_rot.emit("recording-status", &cloned);
                        })),
                    }
                });

                let pipe_cfg = PipelineConfig {
                    target,
                    target_pid,
                    output_path: out_path.clone(),
                    width: preset.target_width,
                    height: preset.target_height,
                    fps: preset.fps,
                    bitrate_bps: preset.bitrate_kbps * 1000,
                    capture_cursor: cfg.advanced_video.capture_cursor,
                    prefer_hardware: true,
                    follow_mode: cfg.follow_mode,
                    resize_policy: cfg.resize_policy,
                    fixed_dimension: cfg.fixed_dimension.clone(),
                    audio: cfg.audio.clone(),
                    anti_minimize: cfg.anti_minimize && cfg.follow_window,
                    codec: cfg.codec,
                    quality: cfg.quality,
                    sharp_text_444: cfg.advanced_video.sharp_text_444,
                    auto_split,
                };

                if cfg.advanced_video.clean_text_for_recording {
                    let _ = apply_grayscale_font_smoothing(&default_cleartype_backup_path());
                }

                match RecordingPipeline::start(pipe_cfg) {
                    Ok(p) => {
                        let enc_name = p.stats().active_encoder;
                        *self.pipeline.lock() = Some(p);
                        self.state_machine.lock().on_pipeline_started();
                        let mut snap = self.snapshot.lock();
                        snap.state = RecordingState::Recording;
                        snap.active_encoder = enc_name;
                        snap.current_output_path = Some(out_path.to_string_lossy().to_string());
                        snap.target_title = Some(title);
                        snap.markers_count = 0;
                        snap.part_number = 1;
                        snap.elapsed_ms = 0;
                        snap.total_elapsed_ms = 0;
                        snap.file_size_bytes = 0;
                        snap.dropped_frames = 0;
                        self.markers.lock().clear();
                        drop(snap);
                        if cfg.recording_mode == RecordingMode::ShowUp {
                            open_showup_bar_internal(app);
                        }
                        if let Some(tray) = app.tray_by_id("recbird-tray") {
                            let _ = tray.set_tooltip(Some("Recbird — Recording"));
                        }
                    }
                    Err(e) => {
                        let msg = format!("{e:#}");
                        self.state_machine.lock().on_error(&msg);
                        let mut snap = self.snapshot.lock();
                        snap.state = RecordingState::Error;
                        snap.error_message = Some(msg);
                    }
                }
            }
            StateTransition::EnterPaused => {
                if let Some(ref p) = *self.pipeline.lock() {
                    p.pause();
                }
                self.snapshot.lock().state = RecordingState::Paused;
                if let Some(tray) = app.tray_by_id("recbird-tray") {
                    let _ = tray.set_tooltip(Some("Recbird — Paused"));
                }
            }
            StateTransition::ResumeRecording => {
                if let Some(ref p) = *self.pipeline.lock() {
                    p.resume();
                }
                self.snapshot.lock().state = RecordingState::Recording;
                if let Some(tray) = app.tray_by_id("recbird-tray") {
                    let _ = tray.set_tooltip(Some("Recbird — Recording"));
                }
            }
            StateTransition::BeginStop => {
                self.snapshot.lock().state = RecordingState::Stopping;
                let pipe_opt = self.pipeline.lock().take();
                let fallback_out_path = self.snapshot.lock().current_output_path.clone();
                let app_clone = app.clone();
                let st_arc = app.state::<Arc<AppState>>().inner().clone();

                // Never block UI or hotkey thread during stop/flush/finalize
                std::thread::Builder::new()
                    .name("recbird-stop".into())
                    .spawn(move || {
                        let final_path = if let Some(pipe) = pipe_opt {
                            pipe.stop()
                                .ok()
                                .map(|s| s.current_output_path)
                                .or_else(|| fallback_out_path.map(PathBuf::from))
                        } else {
                            fallback_out_path.map(PathBuf::from)
                        };
                        let markers = std::mem::take(&mut *st_arc.markers.lock());
                        if let Some(ref out_path) = final_path {
                            let _ = write_markers_sidecar(out_path, &markers);
                        }
                        restore_font_smoothing_if_backed_up(&default_cleartype_backup_path());
                        {
                            let mut sm = st_arc.state_machine.lock();
                            sm.on_pipeline_stopping_done();
                            st_arc.snapshot.lock().state = RecordingState::Finalizing;
                            sm.on_finalized();
                            st_arc.snapshot.lock().state = RecordingState::Idle;
                        }
                        close_showup_bar_internal(&app_clone);
                        if let Some(tray) = app_clone.tray_by_id("recbird-tray") {
                            let _ = tray.set_tooltip(Some("Recbird — Idle"));
                        }
                        let snap = st_arc.snapshot.lock().clone();
                        let _ = app_clone.emit("recording-status", &snap);
                        tracing::info!("Stop & finalize complete -> Idle");
                    })
                    .ok();
            }
            StateTransition::RecordMarker { label } => {
                let mut snap = self.snapshot.lock();
                snap.markers_count += 1;
                self.markers.lock().push(MarkerRecord {
                    timestamp_ms: snap.elapsed_ms,
                    label: label.unwrap_or_else(|| format!("Marker {}", snap.markers_count)),
                });
            }
            StateTransition::EnterIdle => {
                let mut snap = self.snapshot.lock();
                snap.state = RecordingState::Idle;
                snap.error_message = None;
            }
            StateTransition::EnterError { message } => {
                let mut snap = self.snapshot.lock();
                snap.state = RecordingState::Error;
                snap.error_message = Some(message);
            }
            _ => {}
        }

        let cloned = self.snapshot.lock().clone();
        let _ = app.emit("recording-status", &cloned);
        cloned
    }
}

#[tauri::command]
fn get_build_info() -> &'static str {
    env!("RECBIRD_BUILD_ID")
}

#[tauri::command]
fn export_recording_cmd(master_path: String, preset: ExportPreset) -> Result<ExportResult, String> {
    export_recording(std::path::Path::new(&master_path), preset).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn get_config(state: State<'_, Arc<AppState>>) -> AppConfig {
    state.config.lock().clone()
}

#[tauri::command]
fn get_shortcut_errors(state: State<'_, Arc<AppState>>) -> Vec<String> {
    state.shortcut_errors.lock().clone()
}

#[tauri::command]
fn toggle_showup_bar(app: AppHandle) {
    if let Some(win) = app.get_webview_window("showup-bar") {
        let _ = win.close();
    } else {
        open_showup_bar_internal(&app);
    }
}

#[tauri::command]
fn get_encoder_capabilities() -> EncoderCapabilities {
    probe_encoder_capabilities()
}

#[tauri::command]
fn get_preset_summary(
    state: State<'_, Arc<AppState>>,
    preset: QualityPreset,
    src_w: u32,
    src_h: u32,
) -> PresetSummary {
    let cfg = state.config.lock();
    compute_preset_summary(
        preset,
        src_w,
        src_h,
        cfg.advanced_video.fps_override,
        cfg.advanced_video.bitrate_kbps,
    )
}

#[tauri::command]
fn list_recordings(state: State<'_, Arc<AppState>>) -> Vec<RecordingItem> {
    let dir = state.config.lock().output_dir.clone();
    list_recordings_in_dir(&dir)
}

#[tauri::command]
fn open_recording(path: String) -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/C", "start", "", &path])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn reveal_recording(path: String) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .args(["/select,", &path])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn rename_recording(old_path: String, new_stem: String) -> Result<String, String> {
    let p = rename_recording_file(std::path::Path::new(&old_path), &new_stem)
        .map_err(|e| e.to_string())?;
    Ok(p.to_string_lossy().to_string())
}

#[tauri::command]
fn delete_recording_to_trash(path: String) -> Result<(), String> {
    trash::delete(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn repair_recording(path: String) -> Result<bool, String> {
    repair_mkv_in_place(std::path::Path::new(&path)).map_err(|e| e.to_string())
}

#[tauri::command]
fn export_diagnostics(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let app_data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let diag_path = app_data.join("recbird-diagnostics.txt");
    let caps = probe_encoder_capabilities();
    let cfg = state.config.lock().clone();
    let report = format!(
        "Recbird Diagnostics\nOS: Windows x64\nEncoders: {:?}\nFollow Window: {}\nFormat: {:?}\nQuality: {:?}\nLog dir: {}\n",
        caps.available_encoders,
        cfg.follow_window,
        cfg.format,
        cfg.quality,
        app_data.join("logs").display()
    );
    std::fs::write(&diag_path, report).map_err(|e| e.to_string())?;
    Ok(diag_path.to_string_lossy().to_string())
}

#[tauri::command]
fn set_launch_at_startup(app: AppHandle, state: State<'_, Arc<AppState>>, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let mgr = app.autolaunch();
    if enabled {
        mgr.enable().map_err(|e| e.to_string())?;
    } else {
        mgr.disable().map_err(|e| e.to_string())?;
    }
    let mut cfg = state.config.lock();
    cfg.launch_at_startup = enabled;
    cfg.save(&state.config_path).map_err(|e| e.to_string())?;
    Ok(())
}

fn open_showup_bar_internal(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("showup-bar") {
        let _ = win.show();
        return;
    }
    let url = tauri::WebviewUrl::App("index.html?view=showup-bar".into());
    if let Ok(win) = tauri::WebviewWindowBuilder::new(app, "showup-bar", url)
        .title("Recbird Bar")
        .inner_size(460.0, 44.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .background_color(tauri::window::Color(24, 24, 27, 255))
        .build()
    {
        if let Ok(hwnd) = win.hwnd() {
            configure_showup_bar_hwnd(hwnd.0 as isize);
        }
    }
}

fn close_showup_bar_internal(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("showup-bar") {
        let _ = win.close();
    }
}

fn register_all_shortcuts(app: &AppHandle, state: &Arc<AppState>) {
    let shortcuts = state.config.lock().shortcuts.clone();
    let _ = app.global_shortcut().unregister_all();
    let mut errors = Vec::new();

    let bindings = [
        ("Start/Stop", shortcuts.start_stop),
        ("Pause/Resume", shortcuts.pause_resume),
        ("Add Marker", shortcuts.add_marker),
        ("Toggle Bar", shortcuts.toggle_bar),
        ("Pick Window", shortcuts.pick_window),
        ("Pick Last Focused", shortcuts.pick_last_focused),
    ];

    for (label, accel) in bindings {
        if accel.trim().is_empty() {
            continue;
        }
        let label_s = label.to_string();
        let res = app.global_shortcut().on_shortcut(accel.as_str(), move |app, _sc, ev| {
            if ev.state != ShortcutState::Pressed {
                return;
            }
            let st = app.state::<Arc<AppState>>();
            match label_s.as_str() {
                "Start/Stop" => {
                    st.dispatch_command(EngineCommand::ToggleStartStop, app);
                }
                "Pause/Resume" => {
                    st.dispatch_command(EngineCommand::TogglePause, app);
                }
                "Add Marker" => {
                    st.dispatch_command(EngineCommand::AddMarker { label: None }, app);
                }
                "Toggle Bar" => toggle_showup_bar(app.clone()),
                "Pick Window" => {
                    let _ = open_click_to_pick_overlay(app.clone());
                }
                "Pick Last Focused" => {
                    if let Some(info) = get_foreground_window_info() {
                        if info.pid != std::process::id() {
                            *st.selected_hwnd.lock() = Some(info.hwnd);
                        }
                    }
                }
                _ => {}
            }
        });
        if let Err(e) = res {
            tracing::error!("Failed to register shortcut {label} ({accel}): {e}");
            errors.push(format!("{label} ({accel}): {e}"));
        } else {
            tracing::info!("Registered shortcut {label} ({accel})");
        }
    }
    *state.shortcut_errors.lock() = errors;
}

#[tauri::command]
fn save_config(app: AppHandle, state: State<'_, Arc<AppState>>, config: AppConfig) -> Result<(), String> {
    let shortcuts_changed = state.config.lock().shortcuts.start_stop != config.shortcuts.start_stop
        || state.config.lock().shortcuts.pause_resume != config.shortcuts.pause_resume
        || state.config.lock().shortcuts.add_marker != config.shortcuts.add_marker
        || state.config.lock().shortcuts.toggle_bar != config.shortcuts.toggle_bar
        || state.config.lock().shortcuts.pick_window != config.shortcuts.pick_window
        || state.config.lock().shortcuts.pick_last_focused != config.shortcuts.pick_last_focused;
    config.save(&state.config_path).map_err(|e| e.to_string())?;
    *state.config.lock() = config;
    if shortcuts_changed {
        register_all_shortcuts(&app, &state);
    }
    Ok(())
}

#[tauri::command]
fn get_snapshot(state: State<'_, Arc<AppState>>) -> EngineSnapshot {
    state.snapshot.lock().clone()
}

#[tauri::command]
fn dispatch_engine_command(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    command: EngineCommand,
) -> EngineSnapshot {
    state.dispatch_command(command, &app)
}

#[tauri::command]
fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    list_audio_input_devices()
}

#[tauri::command]
fn list_windows(include_all: bool) -> Vec<WindowInfo> {
    enumerate_windows(include_all, std::process::id())
}

#[tauri::command]
fn list_monitors() -> Vec<MonitorInfo> {
    enumerate_monitors()
}

#[tauri::command]
fn select_target_window(state: State<'_, Arc<AppState>>, hwnd: isize) {
    *state.selected_hwnd.lock() = Some(hwnd);
}

#[tauri::command]
fn select_target_monitor(state: State<'_, Arc<AppState>>, hmonitor: isize) {
    *state.selected_monitor.lock() = Some(hmonitor);
}

#[tauri::command]
fn pick_last_focused_window(state: State<'_, Arc<AppState>>) -> Option<WindowInfo> {
    let info = get_foreground_window_info()?;
    if info.pid != std::process::id() {
        *state.selected_hwnd.lock() = Some(info.hwnd);
        Some(info)
    } else {
        None
    }
}

#[tauri::command]
fn get_window_thumbnail(hwnd: isize) -> Option<String> {
    capture_window_thumbnail_base64(hwnd, 240, 135)
}

#[tauri::command]
fn get_window_under_cursor() -> Option<WindowInfo> {
    window_under_cursor(std::process::id())
}

#[tauri::command]
fn resolve_window_rules(state: State<'_, Arc<AppState>>) -> RebindResult {
    let cfg = state.config.lock().clone();
    let wins = enumerate_windows(cfg.show_all_windows, std::process::id());
    resolve_by_rules(&cfg.rules, &wins)
}

#[tauri::command]
fn open_click_to_pick_overlay(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("picker-overlay") {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    let url = tauri::WebviewUrl::App("index.html?view=picker-overlay".into());
    tauri::WebviewWindowBuilder::new(&app, "picker-overlay", url)
        .title("Click to Pick Window")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .fullscreen(true)
        .skip_taskbar(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn close_click_to_pick_overlay(app: AppHandle) {
    if let Some(win) = app.get_webview_window("picker-overlay") {
        let _ = win.close();
    }
}

#[tauri::command]
fn relaunch_chromium_without_occlusion(
    state: State<'_, Arc<AppState>>,
    exe_path: String,
    pid: u32,
) -> Result<WindowInfo, String> {
    if exe_path.trim().is_empty() {
        return Err("Missing executable path".into());
    }
    let new_win = relaunch_chromium_gracefully(&exe_path, pid).map_err(|e| format!("{e:#}"))?;
    *state.selected_hwnd.lock() = Some(new_win.hwnd);
    Ok(new_win)
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_i = MenuItem::with_id(app, "show", "Show Recbird", true, None::<&str>)?;
    let start_stop_i = MenuItem::with_id(app, "start_stop", "Start / Stop", true, None::<&str>)?;
    let pause_resume_i = MenuItem::with_id(app, "pause_resume", "Pause / Resume", true, None::<&str>)?;
    let open_folder_i = MenuItem::with_id(app, "open_folder", "Open Output Folder", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_i,
            &start_stop_i,
            &pause_resume_i,
            &open_folder_i,
            &quit_i,
        ],
    )?;

    let icon = app.default_window_icon().cloned();
    let mut builder = TrayIconBuilder::with_id("recbird-tray")
        .menu(&menu)
        .tooltip("Recbird — Idle")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let state = app.state::<Arc<AppState>>();
            match event.id.as_ref() {
                "show" => show_main_window(app),
                "start_stop" => {
                    state.dispatch_command(EngineCommand::ToggleStartStop, app);
                }
                "pause_resume" => {
                    state.dispatch_command(EngineCommand::TogglePause, app);
                }
                "open_folder" => {
                    let dir = state.config.lock().output_dir.clone();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                }
                "quit" => {
                    let recording = matches!(
                        state.state_machine.lock().state(),
                        RecordingState::Recording | RecordingState::Paused | RecordingState::Starting
                    );
                    if recording {
                        state.dispatch_command(EngineCommand::Stop, app);
                    }
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(ic) = icon {
        builder = builder.icon(ic);
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    enable_per_monitor_v2_dpi();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            // Crash-safe restore of ClearType if previous session crashed mid-recording
            restore_font_smoothing_if_backed_up(&default_cleartype_backup_path());
            let app_data = app.path().app_data_dir()?;
            let config_path = app_data.join("config.json");
            let log_dir = app_data.join("logs");
            let log_guard = diagnostics::init_logging(&log_dir);
            let config = AppConfig::load_or_default(&config_path);

            let shared_state = Arc::new(AppState {
                config: Mutex::new(config),
                config_path,
                state_machine: Mutex::new(StateMachine::default()),
                snapshot: Mutex::new(EngineSnapshot::default()),
                selected_hwnd: Mutex::new(None),
                selected_monitor: Mutex::new(None),
                pipeline: Mutex::new(None),
                markers: Mutex::new(Vec::new()),
                shortcut_errors: Mutex::new(Vec::new()),
                _log_guard: log_guard,
            });
            app.manage(shared_state.clone());
            register_all_shortcuts(app.handle(), &shared_state);

            // 4 Hz UI metrics emitter thread
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("recbird-ui-emitter".into())
                .spawn(move || loop {
                    std::thread::sleep(Duration::from_millis(250));
                    let st = shared_state.state_machine.lock().state();
                    if matches!(st, RecordingState::Recording | RecordingState::Paused) {
                        if let Some(ref pipe) = *shared_state.pipeline.lock() {
                            let pstats = pipe.stats();
                            let mut snap = shared_state.snapshot.lock();
                            snap.elapsed_ms = pstats.elapsed_ms;
                            snap.total_elapsed_ms = pstats.total_elapsed_ms;
                            snap.part_number = pstats.part_number;
                            snap.current_output_path =
                                Some(pstats.current_output_path.to_string_lossy().to_string());
                            snap.file_size_bytes = pstats.bytes_written;
                            snap.dropped_frames = pstats.dropped_frames;
                            snap.is_fallback_encoder = pstats.active_encoder.starts_with("MF ");
                            snap.fallback_reason = if snap.is_fallback_encoder {
                                Some("Using Media Foundation fallback encoder".to_string())
                            } else {
                                None
                            };
                            snap.active_encoder = pstats.active_encoder;
                            snap.app_audio_level = pstats.audio_meters.app_level;
                            snap.system_audio_level = pstats.audio_meters.system_level;
                            snap.mic_audio_level = pstats.audio_meters.mic_level;
                            let out_dir = shared_state.config.lock().output_dir.clone();
                            snap.disk_free_bytes = get_disk_free_bytes(&out_dir);
                            if let Some(err) = pipe.last_error() {
                                snap.error_message = Some(err);
                            }
                            if pstats.elapsed_ms > 0 {
                                snap.current_fps =
                                    (pstats.encoded_frames as f32 * 1000.0) / pstats.elapsed_ms as f32;
                            }
                            let cloned = snap.clone();
                            drop(snap);
                            let _ = handle.emit("recording-status", &cloned);
                        }
                    }
                })?;

            setup_tray(app.handle())?;
            tracing::info!("Recbird initialized");
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = window.state::<Arc<AppState>>();
                    if state.config.lock().close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_build_info,
            export_recording_cmd,
            get_config,
            save_config,
            get_snapshot,
            dispatch_engine_command,
            list_audio_devices,
            list_windows,
            list_monitors,
            select_target_window,
            select_target_monitor,
            pick_last_focused_window,
            get_window_thumbnail,
            get_window_under_cursor,
            resolve_window_rules,
            open_click_to_pick_overlay,
            close_click_to_pick_overlay,
            relaunch_chromium_without_occlusion,
            get_shortcut_errors,
            toggle_showup_bar,
            get_encoder_capabilities,
            get_preset_summary,
            list_recordings,
            open_recording,
            reveal_recording,
            rename_recording,
            delete_recording_to_trash,
            repair_recording,
            export_diagnostics,
            set_launch_at_startup,
            updater::check_for_updates,
            updater::download_and_install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running Recbird");
}
