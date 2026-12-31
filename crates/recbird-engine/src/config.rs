use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowMode {
    FollowWindowDimensions,
    FixedRecordingDimension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResizePolicy {
    FixedCanvasScaleToFit,
    FixedCanvasNoUpscale,
    SplitOnStableSize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorMode {
    TopLeft,
    Center,
    CustomOffset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingMode {
    Silent,
    ShowUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseBehavior {
    Stitch,
    SeparateFiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerFormat {
    Mkv,
    Mp4,
    Webm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    Low,
    Medium,
    Best,
}

impl<'de> Deserialize<'de> for QualityPreset {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        match s.to_ascii_lowercase().as_str() {
            "low" => Ok(QualityPreset::Low),
            "medium" => Ok(QualityPreset::Medium),
            // Migrate any old "lossless" or "max" saved settings to Best
            _ => Ok(QualityPreset::Best),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleMatchMode {
    Exact,
    Contains,
    Regex,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowMatchRule {
    pub id: String,
    pub name: String,
    pub exe_path: Option<String>,
    pub window_class: Option<String>,
    pub title_pattern: Option<String>,
    pub title_mode: TitleMatchMode,
    pub priority: i32,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixedDimensionRegion {
    pub width: u32,
    pub height: u32,
    pub anchor: AnchorMode,
    pub offset_x: i32,
    pub offset_y: i32,
}

impl Default for FixedDimensionRegion {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            anchor: AnchorMode::Center,
            offset_x: 0,
            offset_y: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioConfig {
    pub app_loopback_enabled: bool,
    pub app_loopback_volume: f32,
    pub system_loopback_enabled: bool,
    pub system_loopback_volume: f32,
    pub mic_enabled: bool,
    pub mic_device_id: Option<String>,
    pub mic_volume: f32,
    pub separate_tracks: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            app_loopback_enabled: true,
            app_loopback_volume: 1.0,
            system_loopback_enabled: false,
            system_loopback_volume: 1.0,
            mic_enabled: false,
            mic_device_id: None,
            mic_volume: 1.0,
            separate_tracks: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutConfig {
    pub start_stop: String,
    pub pause_resume: String,
    pub add_marker: String,
    pub toggle_bar: String,
    pub pick_window: String,
    pub pick_last_focused: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            start_stop: "Ctrl+Alt+R".to_string(),
            pause_resume: "Ctrl+Alt+P".to_string(),
            add_marker: "Ctrl+Alt+M".to_string(),
            toggle_bar: "Ctrl+Alt+H".to_string(),
            pick_window: "Ctrl+Alt+W".to_string(),
            pick_last_focused: "Ctrl+Alt+L".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvancedVideoConfig {
    pub fps_override: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub keyframe_interval_secs: u32,
    pub capture_cursor: bool,
    pub click_highlight: bool,
    pub sharp_text_444: bool,
    pub clean_text_for_recording: bool,
    pub preferred_encoder: Option<String>,
}

impl Default for AdvancedVideoConfig {
    fn default() -> Self {
        Self {
            fps_override: None,
            bitrate_kbps: None,
            keyframe_interval_secs: 4,
            capture_cursor: true,
            click_highlight: false,
            sharp_text_444: false,
            clean_text_for_recording: false,
            preferred_encoder: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SequentialNamingConfig {
    pub enabled: bool,
    pub prefix: String,
    pub equation: String,
    pub suffix: String,
}

impl Default for SequentialNamingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            prefix: String::new(),
            equation: "x=x+1".to_string(),
            suffix: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DurationUnit {
    Seconds,
    Minutes,
    Hours,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoStopStartConfig {
    pub enabled: bool,
    pub duration_value: u32,
    pub duration_unit: DurationUnit,
}

impl Default for AutoStopStartConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            duration_value: 60,
            duration_unit: DurationUnit::Minutes,
        }
    }
}

impl AutoStopStartConfig {
    /// Returns the configured split interval in seconds (minimum 5s when enabled).
    pub fn interval_secs(&self) -> Option<u64> {
        if !self.enabled {
            return None;
        }
        let mult: u64 = match self.duration_unit {
            DurationUnit::Seconds => 1,
            DurationUnit::Minutes => 60,
            DurationUnit::Hours => 3600,
        };
        let secs = (self.duration_value as u64).saturating_mul(mult);
        Some(secs.max(5))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub schema_version: u32,
    pub follow_window: bool,
    pub include_secondary_windows: bool,
    pub show_all_windows: bool,
    pub follow_mode: FollowMode,
    pub resize_policy: ResizePolicy,
    pub fixed_dimension: FixedDimensionRegion,
    pub anti_minimize: bool,
    pub recording_mode: RecordingMode,
    pub pause_behavior: PauseBehavior,
    pub output_dir: PathBuf,
    pub filename_template: String,
    #[serde(default)]
    pub sequential_naming: SequentialNamingConfig,
    pub format: ContainerFormat,
    pub codec: VideoCodec,
    pub quality: QualityPreset,
    pub advanced_video: AdvancedVideoConfig,
    pub audio: AudioConfig,
    pub shortcuts: ShortcutConfig,
    pub auto_split_minutes: Option<u32>,
    pub auto_split_mb: Option<u64>,
    #[serde(default)]
    pub auto_stop_start: AutoStopStartConfig,
    pub auto_rebind: bool,
    pub auto_stop_on_close: bool,
    pub countdown_seconds: u32,
    pub scheduled_stop_minutes: Option<u32>,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub launch_at_startup: bool,
    pub sound_feedback: bool,
    pub toast_feedback: bool,
    pub show_up_bar_pos: Option<(i32, i32)>,
    pub show_up_bar_collapsed: bool,
    pub rules: Vec<WindowMatchRule>,
    pub per_app_profiles: HashMap<String, QualityPreset>,
    pub first_run_completed: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_videos = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Videos").join("Recbird"))
            .unwrap_or_else(|| PathBuf::from("C:\\Recbird"));

        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            follow_window: true,
            include_secondary_windows: true,
            show_all_windows: false,
            follow_mode: FollowMode::FollowWindowDimensions,
            resize_policy: ResizePolicy::FixedCanvasScaleToFit,
            fixed_dimension: FixedDimensionRegion::default(),
            anti_minimize: false,
            recording_mode: RecordingMode::ShowUp,
            pause_behavior: PauseBehavior::Stitch,
            output_dir: default_videos,
            filename_template: "{date}_{time}_{app}_{part}".to_string(),
            sequential_naming: SequentialNamingConfig::default(),
            format: ContainerFormat::Mkv,
            codec: VideoCodec::H264,
            quality: QualityPreset::Best,
            advanced_video: AdvancedVideoConfig::default(),
            audio: AudioConfig::default(),
            shortcuts: ShortcutConfig::default(),
            auto_split_minutes: None,
            auto_split_mb: None,
            auto_stop_start: AutoStopStartConfig::default(),
            auto_rebind: true,
            auto_stop_on_close: false,
            countdown_seconds: 0,
            scheduled_stop_minutes: None,
            minimize_to_tray: true,
            close_to_tray: true,
            launch_at_startup: false,
            sound_feedback: false,
            toast_feedback: true,
            show_up_bar_pos: None,
            show_up_bar_collapsed: false,
            rules: Vec::new(),
            per_app_profiles: HashMap::new(),
            first_run_completed: false,
        }
    }
}

impl AppConfig {
    pub fn load_or_default(path: &Path) -> Self {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_stop_start_interval_clamps_and_scales() {
        let disabled = AutoStopStartConfig::default();
        assert_eq!(disabled.interval_secs(), None);

        let sec_min = AutoStopStartConfig {
            enabled: true,
            duration_value: 1,
            duration_unit: DurationUnit::Seconds,
        };
        assert_eq!(sec_min.interval_secs(), Some(5));

        let mins = AutoStopStartConfig {
            enabled: true,
            duration_value: 30,
            duration_unit: DurationUnit::Minutes,
        };
        assert_eq!(mins.interval_secs(), Some(1800));

        let hrs = AutoStopStartConfig {
            enabled: true,
            duration_value: 2,
            duration_unit: DurationUnit::Hours,
        };
        assert_eq!(hrs.interval_secs(), Some(7200));
    }

    #[test]
    fn deserializes_legacy_config_without_auto_stop_start() {
        let mut legacy = serde_json::to_value(AppConfig::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("auto_stop_start");
        let parsed: AppConfig = serde_json::from_value(legacy).unwrap();
        assert!(!parsed.auto_stop_start.enabled);
        assert_eq!(parsed.auto_stop_start.duration_value, 60);
        assert_eq!(parsed.auto_stop_start.duration_unit, DurationUnit::Minutes);
    }
}
