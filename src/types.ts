export type RecordingState =
  | "idle"
  | "starting"
  | "recording"
  | "paused"
  | "stopping"
  | "finalizing"
  | "error";

export type FollowMode = "follow_window_dimensions" | "fixed_recording_dimension";
export type ResizePolicy = "fixed_canvas_scale_to_fit" | "fixed_canvas_no_upscale" | "split_on_stable_size";
export type AnchorMode = "top_left" | "center" | "custom_offset";
export type RecordingMode = "silent" | "show_up";
export type PauseBehavior = "stitch" | "separate_files";
export type ContainerFormat = "mkv" | "mp4" | "webm";
export type VideoCodec = "h264" | "hevc" | "av1";
export type QualityPreset = "low" | "medium" | "best";
export type TitleMatchMode = "exact" | "contains" | "regex";
export type DurationUnit = "seconds" | "minutes" | "hours";

export interface WindowRectInfo {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface WindowInfo {
  hwnd: number;
  pid: number;
  title: string;
  class_name: string;
  process_name: string;
  exe_path: string;
  window_rect: WindowRectInfo;
  extended_bounds: WindowRectInfo;
  dpi: number;
  is_visible: boolean;
  is_minimized: boolean;
  is_maximized: boolean;
  is_cloaked: boolean;
  is_tool_window: boolean;
  is_chromium: boolean;
  occlusion_disabled: boolean;
  is_protected: boolean;
}

export interface MonitorInfo {
  hmonitor: number;
  name: string;
  left: number;
  top: number;
  width: number;
  height: number;
  is_primary: boolean;
}

export interface WindowMatchRule {
  id: string;
  name: string;
  exe_path: string | null;
  window_class: string | null;
  title_pattern: string | null;
  title_mode: TitleMatchMode;
  priority: number;
  enabled: boolean;
}

export interface FixedDimensionRegion {
  width: number;
  height: number;
  anchor: AnchorMode;
  offset_x: number;
  offset_y: number;
}

export interface EngineSnapshot {
  state: RecordingState;
  elapsed_ms: number;
  file_size_bytes: number;
  current_fps: number;
  dropped_frames: number;
  disk_free_bytes: number;
  app_audio_level: number;
  system_audio_level: number;
  mic_audio_level: number;
  active_encoder: string;
  is_fallback_encoder: boolean;
  fallback_reason: string | null;
  current_output_path: string | null;
  target_title: string | null;
  error_message: string | null;
  markers_count: number;
  part_number: number;
  total_elapsed_ms: number;
}

export interface ShortcutConfig {
  start_stop: string;
  pause_resume: string;
  add_marker: string;
  toggle_bar: string;
  pick_window: string;
  pick_last_focused: string;
}

export interface AudioConfig {
  app_loopback_enabled: boolean;
  app_loopback_volume: number;
  system_loopback_enabled: boolean;
  system_loopback_volume: number;
  mic_enabled: boolean;
  mic_device_id: string | null;
  mic_volume: number;
  separate_tracks: boolean;
}

export interface AdvancedVideoConfig {
  fps_override: number | null;
  bitrate_kbps: number | null;
  keyframe_interval_secs: number;
  capture_cursor: boolean;
  click_highlight: boolean;
  sharp_text_444: boolean;
  clean_text_for_recording: boolean;
  preferred_encoder: string | null;
}

export interface SequentialNamingConfig {
  enabled: boolean;
  prefix: string;
  equation: string;
  suffix: string;
}

export interface AutoStopStartConfig {
  enabled: boolean;
  duration_value: number;
  duration_unit: DurationUnit;
}

export interface AppConfig {
  schema_version: number;
  follow_window: boolean;
  include_secondary_windows: boolean;
  show_all_windows: boolean;
  follow_mode: FollowMode;
  resize_policy: ResizePolicy;
  fixed_dimension: FixedDimensionRegion;
  anti_minimize: boolean;
  recording_mode: RecordingMode;
  pause_behavior: PauseBehavior;
  output_dir: string;
  filename_template: string;
  sequential_naming: SequentialNamingConfig;
  auto_stop_start: AutoStopStartConfig;
  format: ContainerFormat;
  codec: VideoCodec;
  quality: QualityPreset;
  advanced_video: AdvancedVideoConfig;
  audio: AudioConfig;
  shortcuts: ShortcutConfig;
  auto_rebind: boolean;
  auto_stop_on_close: boolean;
  minimize_to_tray: boolean;
  close_to_tray: boolean;
  launch_at_startup: boolean;
  sound_feedback: boolean;
  toast_feedback: boolean;
  first_run_completed: boolean;
  rules: WindowMatchRule[];
}
