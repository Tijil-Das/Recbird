use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// Monotonic high-resolution clock backed by Windows QPC (`QueryPerformanceCounter`).
#[derive(Debug, Clone)]
pub struct MonotonicClock {
    frequency: i64,
    start_qpc: i64,
    paused_at_qpc: Option<i64>,
    accumulated_pause_ticks: i64,
}

impl MonotonicClock {
    /// Creates and starts a new monotonic clock anchored at the current QPC instant.
    pub fn start_now() -> Self {
        Self::new_at(query_qpc_counter())
    }

    /// Creates and starts a new monotonic clock anchored at a specific QPC instant.
    pub fn new_at(start_qpc: i64) -> Self {
        let frequency = query_qpc_frequency();
        Self {
            frequency,
            start_qpc,
            paused_at_qpc: None,
            accumulated_pause_ticks: 0,
        }
    }

    /// Creates a deterministic clock for unit tests using a synthetic frequency and start tick.
    pub fn new_synthetic(frequency: i64, start_qpc: i64) -> Self {
        assert!(frequency > 0, "QPC frequency must be positive");
        Self {
            frequency,
            start_qpc,
            paused_at_qpc: None,
            accumulated_pause_ticks: 0,
        }
    }

    /// Marks the start of a paused interval at the current QPC instant.
    pub fn pause(&mut self) {
        self.pause_at(query_qpc_counter());
    }

    /// Marks the start of a paused interval at a specific QPC tick.
    pub fn pause_at(&mut self, qpc: i64) {
        if self.paused_at_qpc.is_none() {
            self.paused_at_qpc = Some(qpc);
        }
    }

    /// Resumes from a paused interval, accumulating paused ticks so output PTS stays continuous.
    pub fn resume(&mut self) {
        self.resume_at(query_qpc_counter());
    }

    /// Resumes from a paused interval at a specific QPC tick.
    pub fn resume_at(&mut self, qpc: i64) {
        if let Some(paused_at) = self.paused_at_qpc.take() {
            let delta = (qpc - paused_at).max(0);
            self.accumulated_pause_ticks += delta;
        }
    }

    /// Resets the clock origin (used when starting a new split file on resume).
    pub fn reset_at(&mut self, qpc: i64) {
        self.start_qpc = qpc;
        self.paused_at_qpc = None;
        self.accumulated_pause_ticks = 0;
    }

    /// Returns elapsed active (non-paused) nanoseconds since start.
    pub fn elapsed_active_ns(&self) -> i64 {
        self.active_ns_at(query_qpc_counter())
    }

    /// Returns elapsed active (non-paused) nanoseconds at a specific QPC tick.
    pub fn active_ns_at(&self, qpc: i64) -> i64 {
        let effective_qpc = self.paused_at_qpc.unwrap_or(qpc);
        let active_ticks = (effective_qpc - self.start_qpc - self.accumulated_pause_ticks).max(0);
        ticks_to_ns(active_ticks, self.frequency)
    }

    /// Returns raw monotonic nanoseconds since `start_qpc` without subtracting pauses.
    pub fn raw_ns_at(&self, qpc: i64) -> i64 {
        let ticks = (qpc - self.start_qpc).max(0);
        ticks_to_ns(ticks, self.frequency)
    }
}

pub fn query_qpc_frequency() -> i64 {
    let mut freq = 0i64;
    unsafe {
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    freq.max(1)
}

pub fn query_qpc_counter() -> i64 {
    let mut count = 0i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
    }
    count
}

/// Converts QPC ticks to nanoseconds using 128-bit intermediate arithmetic to avoid overflow.
#[inline]
pub fn ticks_to_ns(ticks: i64, frequency: i64) -> i64 {
    ((ticks as i128 * 1_000_000_000i128) / (frequency as i128)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_tracks_active_time_across_pauses() {
        let freq = 10_000_000; // 10 MHz
        let mut clock = MonotonicClock::new_synthetic(freq, 1_000_000);

        // 2.0 seconds active
        assert_eq!(clock.active_ns_at(21_000_000), 2_000_000_000);

        // Pause for 5.0 seconds
        clock.pause_at(21_000_000);
        assert_eq!(clock.active_ns_at(41_000_000), 2_000_000_000);
        clock.resume_at(71_000_000);

        // 1.0 more second active -> total 3.0s
        assert_eq!(clock.active_ns_at(81_000_000), 3_000_000_000);
    }

    #[test]
    fn clock_handles_50_rapid_pauses_without_drift() {
        let freq = 10_000_000;
        let mut clock = MonotonicClock::new_synthetic(freq, 0);
        let mut t = 0i64;
        for _ in 0..50 {
            t += 1_000_000; // +100ms active
            clock.pause_at(t);
            t += 2_000_000; // +200ms paused
            clock.resume_at(t);
        }
        // 50 * 100ms = 5.0s active
        assert_eq!(clock.active_ns_at(t), 5_000_000_000);
    }
}
