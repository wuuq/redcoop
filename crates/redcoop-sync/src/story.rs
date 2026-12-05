use redcoop_protocol::{JoaatHash, MissionScriptState, StoryStateSnapshot, WorldEnvironment};

/// Concrete story/world actions that the RDR2 ASI plugin executes to stay locked to the Host.
#[derive(Debug, Clone, PartialEq)]
pub enum StoryAction {
    StartScript {
        script_hash: JoaatHash,
        script_name: String,
    },
    TerminateScript {
        script_hash: JoaatHash,
        script_name: String,
    },
    SetMissionFlag(bool),
    DisplayObjective {
        text: String,
        hash: u64,
    },
    SyncClock {
        hour: u8,
        minute: u8,
        second: u8,
        paused: bool,
    },
    SyncWeather {
        weather_hash: JoaatHash,
        next_weather_hash: JoaatHash,
        transition: f32,
    },
    SyncTimeScale(f32),
    CheckpointChanged {
        chapter_id: u8,
        checkpoint_id: u32,
        mission_hash: JoaatHash,
    },
}

/// Reconciles local RDR2 story state with the authoritative Host `StoryStateSnapshot`.
#[derive(Debug, Default, Clone)]
pub struct StoryStateReconciler {
    last_revision: u64,
    last_snapshot: Option<StoryStateSnapshot>,
}

impl StoryStateReconciler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn last_snapshot(&self) -> Option<&StoryStateSnapshot> {
        self.last_snapshot.as_ref()
    }

    pub fn reconcile(
        &mut self,
        incoming: StoryStateSnapshot,
        local_running_scripts: &[MissionScriptState],
        local_env: &WorldEnvironment,
        local_mission_flag: bool,
    ) -> Vec<StoryAction> {
        if incoming.revision < self.last_revision {
            return Vec::new();
        }

        let mut actions = Vec::new();

        // 1. Mission flag parity
        if incoming.in_mission != local_mission_flag {
            actions.push(StoryAction::SetMissionFlag(incoming.in_mission));
        }

        // 2. Mission script threads: start missing host scripts, terminate extra conflicting mission scripts
        for host_script in &incoming.scripts {
            let local_running = local_running_scripts
                .iter()
                .any(|s| s.script_hash == host_script.script_hash && s.running);
            if host_script.running && !local_running {
                actions.push(StoryAction::StartScript {
                    script_hash: host_script.script_hash,
                    script_name: host_script.script_name.clone(),
                });
            } else if !host_script.running && local_running {
                actions.push(StoryAction::TerminateScript {
                    script_hash: host_script.script_hash,
                    script_name: host_script.script_name.clone(),
                });
            }
        }

        // 3. Objective banner & checkpoint tracking
        let prev_obj_hash = self.last_snapshot.as_ref().map(|s| s.objective_hash).unwrap_or(0);
        if incoming.objective_hash != prev_obj_hash && !incoming.objective_text.is_empty() {
            actions.push(StoryAction::DisplayObjective {
                text: incoming.objective_text.clone(),
                hash: incoming.objective_hash,
            });
        }

        let prev_checkpoint = self
            .last_snapshot
            .as_ref()
            .map(|s| (s.chapter_id, s.checkpoint_id, s.active_mission_hash));
        let next_checkpoint = (
            incoming.chapter_id,
            incoming.checkpoint_id,
            incoming.active_mission_hash,
        );
        if prev_checkpoint != Some(next_checkpoint) {
            actions.push(StoryAction::CheckpointChanged {
                chapter_id: incoming.chapter_id,
                checkpoint_id: incoming.checkpoint_id,
                mission_hash: incoming.active_mission_hash,
            });
        }

        // 4. World clock sync (trigger whenever clock drifts >= 2 in-game minutes or pause differs)
        let host_secs = (incoming.environment.clock_hour as i32) * 3600
            + (incoming.environment.clock_minute as i32) * 60
            + (incoming.environment.clock_second as i32);
        let local_secs = (local_env.clock_hour as i32) * 3600
            + (local_env.clock_minute as i32) * 60
            + (local_env.clock_second as i32);
        let mut clock_diff = (host_secs - local_secs).abs();
        if clock_diff > 43200 {
            clock_diff = 86400 - clock_diff;
        }
        if clock_diff >= 90 || incoming.environment.clock_paused != local_env.clock_paused {
            actions.push(StoryAction::SyncClock {
                hour: incoming.environment.clock_hour,
                minute: incoming.environment.clock_minute,
                second: incoming.environment.clock_second,
                paused: incoming.environment.clock_paused,
            });
        }

        // 5. Weather & time scale sync
        if incoming.environment.weather_hash != local_env.weather_hash
            || incoming.environment.next_weather_hash != local_env.next_weather_hash
            || (incoming.environment.weather_transition - local_env.weather_transition).abs() > 0.1
        {
            actions.push(StoryAction::SyncWeather {
                weather_hash: incoming.environment.weather_hash,
                next_weather_hash: incoming.environment.next_weather_hash,
                transition: incoming.environment.weather_transition,
            });
        }

        if (incoming.environment.time_scale - local_env.time_scale).abs() > 0.015 {
            actions.push(StoryAction::SyncTimeScale(incoming.environment.time_scale));
        }

        self.last_revision = incoming.revision;
        self.last_snapshot = Some(incoming);
        actions
    }
}
