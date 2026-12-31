pub mod anti_minimize;
pub mod audio;
pub mod capture;
pub mod cleartype;
pub mod clock;
pub mod config;
pub mod diagnostics;
pub mod encoder;
pub mod exporter;
pub mod gpu;
pub mod library;
pub mod naming;
pub mod pipeline;
pub mod presets;
pub mod state;
pub mod window_enum;
pub mod window_rules;

pub use config::{
    AppConfig, AutoStopStartConfig, DurationUnit, FollowMode, PauseBehavior, QualityPreset,
    RecordingMode, ResizePolicy,
};
pub use state::{EngineCommand, EngineEvent, EngineSnapshot, RecordingState, StateMachine};
