//! Adaptive FPS dynamic power scaling state machine.
//!
//! Scales wallpaper rendering between:
//! - `Active` (configured Target FPS) when cursor movement or audio reactivity is detected,
//! - `Idle` (e.g. 15 FPS) after `idle_delay` seconds of inactivity,
//! - `Paused` (0 FPS — Condvar/event sleep) when covered, locked, or paused.

use std::time::{Duration, Instant};

/// Current adaptive render tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpsTier {
    Active,
    Idle,
    Paused,
}

/// Tracks desktop pointer & audio activity to scale target FPS dynamically.
#[derive(Debug, Clone)]
pub struct AdaptiveFpsController {
    enabled: bool,
    active_fps: u32,
    idle_fps: u32,
    idle_delay: Duration,
    last_activity: Instant,
    tier: FpsTier,
}

impl AdaptiveFpsController {
    /// Creates a new controller starting in the `Active` tier.
    #[must_use]
    pub fn new(
        enabled: bool,
        active_fps: u32,
        idle_fps: u32,
        idle_delay_secs: u32,
        now: Instant,
    ) -> Self {
        let active = active_fps.clamp(1, 240);
        let idle = idle_fps.clamp(1, active);
        Self {
            enabled,
            active_fps: active,
            idle_fps: idle,
            idle_delay: Duration::from_secs(u64::from(idle_delay_secs.max(1))),
            last_activity: now,
            tier: FpsTier::Active,
        }
    }

    /// Builds a controller from `FRAME_ADAPTIVE_FPS`, `FRAME_IDLE_FPS`, and `FRAME_IDLE_DELAY_SECS`.
    #[must_use]
    pub fn from_env(active_fps: u32, now: Instant) -> Self {
        let enabled = std::env::var("FRAME_ADAPTIVE_FPS")
            .ok()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let idle_fps = std::env::var("FRAME_IDLE_FPS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(15);
        let idle_delay = std::env::var("FRAME_IDLE_DELAY_SECS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(10);
        Self::new(enabled, active_fps, idle_fps, idle_delay, now)
    }

    /// Marks desktop pointer activity.
    pub fn on_cursor_activity(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// Marks audio reactivity when `peak` exceeds `threshold`.
    pub fn on_audio_level(&mut self, peak: f32, threshold: f32, now: Instant) {
        if peak > threshold {
            self.last_activity = now;
        }
    }

    /// Evaluates the effective target FPS (`0` when paused) and updates the current tier.
    pub fn effective_fps(&mut self, now: Instant, paused: bool) -> u32 {
        let next_tier = if paused {
            FpsTier::Paused
        } else if self.enabled && now.saturating_duration_since(self.last_activity) >= self.idle_delay {
            FpsTier::Idle
        } else {
            FpsTier::Active
        };

        if next_tier != self.tier {
            self.tier = next_tier;
        }

        match self.tier {
            FpsTier::Paused => 0,
            FpsTier::Idle => self.idle_fps,
            FpsTier::Active => self.active_fps,
        }
    }

    /// Returns the current [`FpsTier`].
    #[cfg(test)]
    #[must_use]
    pub const fn tier(&self) -> FpsTier {
        self.tier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_between_active_idle_and_paused_tiers() {
        let t0 = Instant::now();
        let mut ctrl = AdaptiveFpsController::new(true, 60, 15, 10, t0);
        assert_eq!(ctrl.effective_fps(t0, false), 60);
        assert_eq!(ctrl.tier(), FpsTier::Active);

        // After 10s of inactivity -> Idle (15 FPS)
        let t_idle = t0 + Duration::from_secs(11);
        assert_eq!(ctrl.effective_fps(t_idle, false), 15);
        assert_eq!(ctrl.tier(), FpsTier::Idle);

        // Cursor movement -> back to Active (60 FPS)
        ctrl.on_cursor_activity(t_idle);
        assert_eq!(ctrl.effective_fps(t_idle + Duration::from_secs(2), false), 60);
        assert_eq!(ctrl.tier(), FpsTier::Active);

        // Paused -> 0 FPS immediately
        assert_eq!(ctrl.effective_fps(t_idle + Duration::from_secs(3), true), 0);
        assert_eq!(ctrl.tier(), FpsTier::Paused);

        // Audio above threshold wakes from Idle
        let t_idle2 = t_idle + Duration::from_secs(20);
        assert_eq!(ctrl.effective_fps(t_idle2, false), 15);
        ctrl.on_audio_level(0.25, 0.05, t_idle2);
        assert_eq!(ctrl.effective_fps(t_idle2, false), 60);
    }
}
