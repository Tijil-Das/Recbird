use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Unified recording lifecycle state. All triggers (UI, tray, show-up bar, hotkeys)
/// route through `StateMachine::dispatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingState {
    Idle,
    Starting,
    Recording,
    Paused,
    Stopping,
    Finalizing,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EngineCommand {
    Start,
    Pause,
    Resume,
    TogglePause,
    Stop,
    ToggleStartStop,
    AddMarker { label: Option<String> },
    AcknowledgeError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StateTransition {
    NoOp,
    BeginStart,
    EnterRecording,
    EnterPaused,
    ResumeRecording,
    BeginStop,
    EnterFinalizing,
    EnterIdle,
    EnterError { message: String },
    RecordMarker { label: Option<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub state: RecordingState,
    pub elapsed_ms: u64,
    pub file_size_bytes: u64,
    pub current_fps: f32,
    pub dropped_frames: u64,
    pub disk_free_bytes: u64,
    pub app_audio_level: f32,
    pub system_audio_level: f32,
    pub mic_audio_level: f32,
    pub active_encoder: String,
    pub is_fallback_encoder: bool,
    pub fallback_reason: Option<String>,
    pub current_output_path: Option<String>,
    pub target_title: Option<String>,
    pub error_message: Option<String>,
    pub markers_count: u32,
    pub part_number: u32,
    #[serde(default)]
    pub total_elapsed_ms: u64,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            state: RecordingState::Idle,
            elapsed_ms: 0,
            file_size_bytes: 0,
            current_fps: 0.0,
            dropped_frames: 0,
            disk_free_bytes: 0,
            app_audio_level: 0.0,
            system_audio_level: 0.0,
            mic_audio_level: 0.0,
            active_encoder: "Uninitialized".to_string(),
            is_fallback_encoder: false,
            fallback_reason: None,
            current_output_path: None,
            target_title: None,
            error_message: None,
            markers_count: 0,
            part_number: 1,
            total_elapsed_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineEvent {
    pub kind: String,
    pub message: String,
}

/// Deterministic, debounced, idempotent state machine for recording control.
#[derive(Debug)]
pub struct StateMachine {
    state: RecordingState,
    error_message: Option<String>,
    debounce_window: Duration,
    last_trigger_at: Option<Instant>,
    last_trigger_cmd: Option<EngineCommand>,
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new(Duration::from_millis(150))
    }
}

impl StateMachine {
    pub fn new(debounce_window: Duration) -> Self {
        Self {
            state: RecordingState::Idle,
            error_message: None,
            debounce_window,
            last_trigger_at: None,
            last_trigger_cmd: None,
        }
    }

    pub fn state(&self) -> RecordingState {
        self.state
    }

    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    /// Evaluates a user/hotkey command at `now` with debouncing and idempotency.
    pub fn dispatch(&mut self, cmd: EngineCommand, now: Instant) -> StateTransition {
        // Debounce identical rapid triggers (e.g., key bounce)
        if !matches!(cmd, EngineCommand::AddMarker { .. }) {
            if let (Some(prev_t), Some(prev_cmd)) = (self.last_trigger_at, &self.last_trigger_cmd) {
                if prev_cmd == &cmd && now.saturating_duration_since(prev_t) < self.debounce_window {
                    return StateTransition::NoOp;
                }
            }
            self.last_trigger_at = Some(now);
            self.last_trigger_cmd = Some(cmd.clone());
        }

        match (self.state, cmd) {
            (RecordingState::Idle, EngineCommand::Start | EngineCommand::ToggleStartStop) => {
                self.state = RecordingState::Starting;
                self.error_message = None;
                StateTransition::BeginStart
            }
            (RecordingState::Recording, EngineCommand::Pause | EngineCommand::TogglePause) => {
                self.state = RecordingState::Paused;
                StateTransition::EnterPaused
            }
            (RecordingState::Paused, EngineCommand::Resume | EngineCommand::TogglePause) => {
                self.state = RecordingState::Recording;
                StateTransition::ResumeRecording
            }
            (
                RecordingState::Recording | RecordingState::Paused | RecordingState::Starting,
                EngineCommand::Stop | EngineCommand::ToggleStartStop,
            ) => {
                self.state = RecordingState::Stopping;
                StateTransition::BeginStop
            }
            (
                RecordingState::Recording | RecordingState::Paused,
                EngineCommand::AddMarker { label },
            ) => StateTransition::RecordMarker { label },
            (RecordingState::Error, EngineCommand::AcknowledgeError) => {
                self.state = RecordingState::Idle;
                self.error_message = None;
                StateTransition::EnterIdle
            }
            _ => StateTransition::NoOp,
        }
    }

    /// Internal pipeline completion events (not debounced).
    pub fn on_pipeline_started(&mut self) -> StateTransition {
        if self.state == RecordingState::Starting {
            self.state = RecordingState::Recording;
            StateTransition::EnterRecording
        } else {
            StateTransition::NoOp
        }
    }

    pub fn on_pipeline_stopping_done(&mut self) -> StateTransition {
        if self.state == RecordingState::Stopping {
            self.state = RecordingState::Finalizing;
            StateTransition::EnterFinalizing
        } else {
            StateTransition::NoOp
        }
    }

    pub fn on_finalized(&mut self) -> StateTransition {
        if self.state == RecordingState::Finalizing {
            self.state = RecordingState::Idle;
            StateTransition::EnterIdle
        } else {
            StateTransition::NoOp
        }
    }

    pub fn on_error(&mut self, message: impl Into<String>) -> StateTransition {
        let msg = message.into();
        self.state = RecordingState::Error;
        self.error_message = Some(msg.clone());
        StateTransition::EnterError { message: msg }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_lifecycle_and_idempotency() {
        let mut sm = StateMachine::new(Duration::from_millis(100));
        let t0 = Instant::now();

        assert_eq!(sm.dispatch(EngineCommand::Start, t0), StateTransition::BeginStart);
        assert_eq!(sm.state(), RecordingState::Starting);

        // Duplicate start is idempotent no-op
        assert_eq!(
            sm.dispatch(EngineCommand::Start, t0 + Duration::from_millis(200)),
            StateTransition::NoOp
        );

        assert_eq!(sm.on_pipeline_started(), StateTransition::EnterRecording);
        assert_eq!(sm.state(), RecordingState::Recording);

        // Pause & Resume
        let t1 = t0 + Duration::from_millis(300);
        assert_eq!(sm.dispatch(EngineCommand::TogglePause, t1), StateTransition::EnterPaused);
        // Debounced rapid toggle within 100ms is ignored
        assert_eq!(
            sm.dispatch(EngineCommand::TogglePause, t1 + Duration::from_millis(20)),
            StateTransition::NoOp
        );
        // After debounce window, resumes
        assert_eq!(
            sm.dispatch(EngineCommand::TogglePause, t1 + Duration::from_millis(150)),
            StateTransition::ResumeRecording
        );

        // Stop -> Finalizing -> Idle
        let t2 = t1 + Duration::from_millis(400);
        assert_eq!(sm.dispatch(EngineCommand::Stop, t2), StateTransition::BeginStop);
        assert_eq!(sm.on_pipeline_stopping_done(), StateTransition::EnterFinalizing);
        assert_eq!(sm.on_finalized(), StateTransition::EnterIdle);
        assert_eq!(sm.state(), RecordingState::Idle);
    }

    #[test]
    fn error_recovery_transition() {
        let mut sm = StateMachine::default();
        let t0 = Instant::now();
        sm.dispatch(EngineCommand::Start, t0);
        sm.on_error("D3D11 device lost");
        assert_eq!(sm.state(), RecordingState::Error);
        assert_eq!(sm.error_message(), Some("D3D11 device lost"));
        assert_eq!(
            sm.dispatch(EngineCommand::AcknowledgeError, t0 + Duration::from_secs(1)),
            StateTransition::EnterIdle
        );
        assert_eq!(sm.state(), RecordingState::Idle);
    }
}
