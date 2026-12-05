use redcoop_protocol::{CutsceneStage, CutsceneSyncTick, MasterClockUs, PeerId, RideAlongState};
use std::collections::HashMap;

/// Action emitted by the Temporal Phase-Locked Loop (PLL) to keep a client's
/// cutscene, animscene, or ride-along dialogue locked to the authoritative timeline.
#[derive(Debug, Clone, PartialEq)]
pub enum PllAction {
    /// Within deadband; play at nominal 1.0x speed.
    Nominal,
    /// Subtle continuous playback rate correction (imperceptible to player, erases FPS/network drift).
    AdjustRate {
        anim_scene_rate: f32,
        world_time_scale: f32,
        drift_ms: i32,
    },
    /// Client is too far ahead of host/peers -> pause playback until master timeline catches up.
    PauseUntilAligned {
        drift_ms: i32,
        wait_ms: u32,
    },
    /// Client fell severely behind (e.g., Proton shader stall or disk hitch) -> snap phase to host.
    HardSeek {
        target_phase: f32,
        target_time_sec: f32,
        drift_ms: i32,
    },
}

/// Proportional-Integral Phase-Locked Loop controller for deterministic cutscene & ride-along sync.
#[derive(Debug, Clone)]
pub struct TemporalPhaseLock {
    deadband_sec: f32,
    hard_drift_sec: f32,
    min_anim_rate: f32,
    max_anim_rate: f32,
    min_world_scale: f32,
    max_world_scale: f32,
    integral_err: f32,
    kp: f32,
    ki: f32,
    last_drift_ms: i32,
}

impl Default for TemporalPhaseLock {
    fn default() -> Self {
        Self::new(35, 220)
    }
}

impl TemporalPhaseLock {
    pub fn new(soft_drift_ms: u32, hard_drift_ms: u32) -> Self {
        Self {
            deadband_sec: (soft_drift_ms.min(80) as f32) / 1000.0 * 0.4,
            hard_drift_sec: (hard_drift_ms.max(120) as f32) / 1000.0,
            min_anim_rate: 0.86,
            max_anim_rate: 1.14,
            min_world_scale: 0.92,
            max_world_scale: 1.08,
            integral_err: 0.0,
            kp: 0.65,
            ki: 0.18,
            last_drift_ms: 0,
        }
    }

    pub fn reset(&mut self) {
        self.integral_err = 0.0;
        self.last_drift_ms = 0;
    }

    pub fn last_drift_ms(&self) -> i32 {
        self.last_drift_ms
    }

    /// Evaluate cutscene / animscene alignment for the current frame.
    pub fn evaluate_cutscene(
        &mut self,
        host_tick: &CutsceneSyncTick,
        local_phase: f32,
        local_time_sec: f32,
        now_master_us: MasterClockUs,
        dt_sec: f32,
    ) -> PllAction {
        match host_tick.stage {
            CutsceneStage::Preparing | CutsceneStage::HeldAtBarrier | CutsceneStage::PausedForCatchup => {
                self.integral_err = 0.0;
                return PllAction::PauseUntilAligned {
                    drift_ms: 0,
                    wait_ms: 50,
                };
            }
            CutsceneStage::Finished => {
                self.reset();
                return PllAction::Nominal;
            }
            CutsceneStage::Playing => {}
        }

        let elapsed_since_tick_sec = ((now_master_us - host_tick.master_time_us) as f32) * 1e-6;
        let clamped_elapsed = elapsed_since_tick_sec.clamp(-0.5, 1.0);
        let expected_time = (host_tick.time_sec + clamped_elapsed * host_tick.playback_rate).max(0.0);
        let duration = host_tick.duration_sec.max(0.001);
        let expected_phase = if host_tick.duration_sec > 0.01 {
            (expected_time / duration).clamp(0.0, 1.0)
        } else {
            host_tick.phase.clamp(0.0, 1.0)
        };

        // Positive drift means client is BEHIND host (needs to speed up or seek forward).
        // Negative drift means client is AHEAD of host (needs to slow down or pause).
        let drift_sec = if host_tick.duration_sec > 0.01 {
            expected_time - local_time_sec
        } else {
            (expected_phase - local_phase) * 10.0
        };
        let drift_ms = (drift_sec * 1000.0).round() as i32;
        self.last_drift_ms = drift_ms;

        if drift_sec.abs() <= self.deadband_sec {
            self.integral_err *= 0.9;
            return PllAction::Nominal;
        }

        if drift_sec < -self.hard_drift_sec {
            self.integral_err = 0.0;
            return PllAction::PauseUntilAligned {
                drift_ms,
                wait_ms: ((-drift_sec) * 1000.0).clamp(30.0, 2000.0) as u32,
            };
        }

        if drift_sec > self.hard_drift_sec {
            self.integral_err = 0.0;
            return PllAction::HardSeek {
                target_phase: expected_phase,
                target_time_sec: expected_time,
                drift_ms,
            };
        }

        // Smooth PI control within soft correction band
        self.integral_err = (self.integral_err + drift_sec * dt_sec.clamp(0.001, 0.2)).clamp(-0.4, 0.4);
        let control = self.kp * drift_sec + self.ki * self.integral_err;
        let anim_scene_rate = (host_tick.playback_rate + control).clamp(self.min_anim_rate, self.max_anim_rate);
        let world_time_scale = (1.0 + control * 0.5).clamp(self.min_world_scale, self.max_world_scale);

        PllAction::AdjustRate {
            anim_scene_rate,
            world_time_scale,
            drift_ms,
        }
    }

    /// Evaluate ride-along dialogue timing alignment.
    /// Prevents one player's horseback/wagon ride-along conversation from running ahead.
    pub fn evaluate_ride_along(
        &mut self,
        host_ride: &RideAlongState,
        local_line: u32,
        local_line_elapsed_ms: u32,
        now_master_us: MasterClockUs,
        dt_sec: f32,
    ) -> PllAction {
        if !host_ride.active {
            self.reset();
            return PllAction::Nominal;
        }

        // Line index mismatch takes priority over millisecond offset
        if local_line > host_ride.current_dialogue_line {
            self.last_drift_ms = -500 * ((local_line - host_ride.current_dialogue_line) as i32);
            return PllAction::PauseUntilAligned {
                drift_ms: self.last_drift_ms,
                wait_ms: 250,
            };
        }
        if local_line < host_ride.current_dialogue_line {
            let lines_behind = (host_ride.current_dialogue_line - local_line) as i32;
            self.last_drift_ms = 500 * lines_behind;
            return PllAction::AdjustRate {
                anim_scene_rate: self.max_anim_rate,
                world_time_scale: self.max_world_scale,
                drift_ms: self.last_drift_ms,
            };
        }

        let elapsed_since_us = (now_master_us - host_ride.master_time_us).clamp(-200_000, 500_000);
        let expected_ms = (host_ride.line_elapsed_ms as f32) + (elapsed_since_us as f32) / 1000.0;
        let drift_sec = (expected_ms - (local_line_elapsed_ms as f32)) / 1000.0;
        let drift_ms = (drift_sec * 1000.0).round() as i32;
        self.last_drift_ms = drift_ms;

        if drift_sec.abs() <= self.deadband_sec {
            self.integral_err *= 0.9;
            return PllAction::Nominal;
        }

        if drift_sec < -self.hard_drift_sec {
            return PllAction::PauseUntilAligned {
                drift_ms,
                wait_ms: ((-drift_sec) * 1000.0).clamp(30.0, 1500.0) as u32,
            };
        }

        self.integral_err = (self.integral_err + drift_sec * dt_sec.clamp(0.001, 0.2)).clamp(-0.3, 0.3);
        let control = self.kp * drift_sec + self.ki * self.integral_err;
        let world_time_scale = (host_ride.recommended_time_scale + control * 0.45)
            .clamp(self.min_world_scale, self.max_world_scale);
        let anim_scene_rate = (1.0 + control).clamp(self.min_anim_rate, self.max_anim_rate);

        PllAction::AdjustRate {
            anim_scene_rate,
            world_time_scale,
            drift_ms,
        }
    }
}

/// Host-side pacing advisor: watches all peers' cutscene phases and triggers automatic
/// brief catch-up pauses on the host if any peer stalls (e.g. Linux/Proton shader compile).
#[derive(Debug, Default)]
pub struct HostPacingAdvisor {
    peer_phases: HashMap<PeerId, (u64, f32, i64)>, // peer -> (scene_id, time_sec, reported_master_us)
    pause_active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostPacingDecision {
    ContinueNormal { recommended_rate: f32 },
    PauseForLaggingPeer { peer_id: PeerId, lag_ms: u32 },
    ResumeAll,
}

impl HostPacingAdvisor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn report_peer_phase(
        &mut self,
        peer_id: PeerId,
        scene_id: u64,
        time_sec: f32,
        now_master_us: MasterClockUs,
    ) {
        self.peer_phases.insert(peer_id, (scene_id, time_sec, now_master_us));
    }

    pub fn remove_peer(&mut self, peer_id: PeerId) {
        self.peer_phases.remove(&peer_id);
    }

    pub fn reset(&mut self) {
        self.peer_phases.clear();
        self.pause_active = false;
    }

    pub fn evaluate_host(
        &mut self,
        scene_id: u64,
        host_time_sec: f32,
        now_master_us: MasterClockUs,
        hard_drift_ms: u32,
    ) -> HostPacingDecision {
        let mut worst_peer: Option<(PeerId, f32)> = None;
        for (&peer_id, &(p_scene, p_time, p_ts)) in &self.peer_phases {
            if p_scene != scene_id || now_master_us - p_ts > 3_000_000 {
                continue;
            }
            let lag = host_time_sec - p_time;
            if worst_peer.map(|(_, w)| lag > w).unwrap_or(true) {
                worst_peer = Some((peer_id, lag));
            }
        }

        let Some((slow_peer, max_lag_sec)) = worst_peer else {
            if self.pause_active {
                self.pause_active = false;
                return HostPacingDecision::ResumeAll;
            }
            return HostPacingDecision::ContinueNormal {
                recommended_rate: 1.0,
            };
        };

        let hard_sec = (hard_drift_ms as f32) / 1000.0;
        let resume_sec = hard_sec * 0.45;

        if self.pause_active {
            if max_lag_sec <= resume_sec {
                self.pause_active = false;
                HostPacingDecision::ResumeAll
            } else {
                HostPacingDecision::PauseForLaggingPeer {
                    peer_id: slow_peer,
                    lag_ms: (max_lag_sec * 1000.0).max(0.0) as u32,
                }
            }
        } else if max_lag_sec > hard_sec * 1.4 {
            // A peer stalled badly (e.g. shader hitch) -> briefly pause host so they catch up!
            self.pause_active = true;
            HostPacingDecision::PauseForLaggingPeer {
                peer_id: slow_peer,
                lag_ms: (max_lag_sec * 1000.0) as u32,
            }
        } else if max_lag_sec > hard_sec * 0.5 {
            // Gently slow host to 0.94x so peer catches up transparently without pausing!
            HostPacingDecision::ContinueNormal {
                recommended_rate: 0.94,
            }
        } else {
            HostPacingDecision::ContinueNormal {
                recommended_rate: 1.0,
            }
        }
    }
}
