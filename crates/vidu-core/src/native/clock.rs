//! Master playback clock and A/V frame scheduling for Vidu's native Rust core.
//!
//! When an audio stream is active, the master clock is driven by the samples
//! actually consumed by the WASAPI device minus hardware buffer latency.
//! For silent video streams, it falls back seamlessly to a monotonic `Instant` clock.

use std::time::Instant;

/// Decision made by the video scheduler comparing a frame's PTS against the master clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrameDecision {
    /// Frame is early; sleep/hold for the given seconds before presenting.
    Hold(f64),
    /// Frame is inside the presentation window; display it immediately.
    Present,
    /// Frame is late beyond the drop threshold; discard it to recover sync.
    Drop,
}

#[derive(Debug, Clone)]
pub struct MasterClock {
    /// Base media timestamp (seconds) from the latest seek or start.
    base_pts: f64,
    /// Monotonic anchor for silent/fallback clock.
    wall_anchor: Instant,
    /// Last reported heard-audio timestamp (seconds), when audio is driving the clock.
    audio_pts: Option<f64>,
    audio_anchor: Instant,
    paused: bool,
    paused_pts: f64,
    speed: f64,
}

impl Default for MasterClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MasterClock {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            base_pts: 0.0,
            wall_anchor: now,
            audio_pts: None,
            audio_anchor: now,
            paused: false,
            paused_pts: 0.0,
            speed: 1.0,
        }
    }

    pub fn reset(&mut self, start_pts: f64) {
        let now = Instant::now();
        self.base_pts = start_pts.max(0.0);
        self.wall_anchor = now;
        self.audio_pts = None;
        self.audio_anchor = now;
        self.paused_pts = self.base_pts;
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        let now = Instant::now();
        if paused {
            self.paused_pts = self.now_secs();
            self.paused = true;
        } else {
            self.base_pts = self.paused_pts;
            self.wall_anchor = now;
            if self.audio_pts.is_some() {
                self.audio_pts = Some(self.paused_pts);
                self.audio_anchor = now;
            }
            self.paused = false;
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        let clamped = speed.clamp(0.25, 4.0);
        if (self.speed - clamped).abs() < 0.001 {
            return;
        }
        let cur = self.now_secs();
        let now = Instant::now();
        self.base_pts = cur;
        self.wall_anchor = now;
        self.paused_pts = cur;
        if self.audio_pts.is_some() {
            self.audio_pts = Some(cur);
            self.audio_anchor = now;
        }
        self.speed = clamped;
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Updates the master clock with the real heard-sample position minus device latency.
    pub fn update_audio(&mut self, heard_pts_secs: f64) {
        let now = Instant::now();
        self.audio_pts = Some(heard_pts_secs.max(0.0));
        self.audio_anchor = now;
        if self.paused {
            self.paused_pts = heard_pts_secs.max(0.0);
        }
    }

    pub fn now_secs(&self) -> f64 {
        if self.paused {
            return self.paused_pts;
        }
        if let Some(apts) = self.audio_pts {
            let elapsed = self.audio_anchor.elapsed().as_secs_f64();
            // Clamp interpolation so a stalled audio device never drifts wildly.
            apts + elapsed.min(0.2) * self.speed
        } else {
            self.base_pts + self.wall_anchor.elapsed().as_secs_f64() * self.speed
        }
    }
}

/// Evaluates whether a video frame at `frame_pts` should be held, presented, or dropped
/// relative to `clock_secs` and frame duration (`frame_dur_secs`).
pub fn schedule_frame(frame_pts: f64, clock_secs: f64, frame_dur_secs: f64) -> FrameDecision {
    let diff = frame_pts - clock_secs;
    let present_lead = (frame_dur_secs * 0.5).clamp(0.008, 0.025);
    let drop_threshold = -(frame_dur_secs * 2.5).clamp(0.06, 0.12);

    if diff > present_lead {
        FrameDecision::Hold((diff - present_lead * 0.5).min(0.1))
    } else if diff < drop_threshold {
        FrameDecision::Drop
    } else {
        FrameDecision::Present
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn frame_scheduler_holds_presents_and_drops() {
        assert!(matches!(schedule_frame(2.0, 1.0, 0.033), FrameDecision::Hold(_)));
        assert_eq!(schedule_frame(1.01, 1.0, 0.033), FrameDecision::Present);
        assert_eq!(schedule_frame(0.5, 1.0, 0.033), FrameDecision::Drop);
    }

    #[test]
    fn paused_clock_stays_frozen() {
        let mut clk = MasterClock::new();
        clk.reset(5.0);
        clk.set_paused(true);
        let t0 = clk.now_secs();
        thread::sleep(Duration::from_millis(40));
        let t1 = clk.now_secs();
        assert!((t1 - t0).abs() < 1e-6);
    }

    #[test]
    fn audio_clock_drives_master_time() {
        let mut clk = MasterClock::new();
        clk.update_audio(12.5);
        let t = clk.now_secs();
        assert!(t >= 12.5 && t < 12.7);
    }
}
