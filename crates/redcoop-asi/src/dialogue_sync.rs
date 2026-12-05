//! Live RDR2 Ride-Along Dialogue, Ambient Speech, Screen-Fade & Cutscene Sync Bridge.
//! - Host polls active story mission conversation roots in lightweight batches, tracking
//!   line progression, pauses, and screen fades so Guests hear every ride-along line
//!   in exact lockstep without running duplicate mission scripts.

use crate::natives::{self, Ped};
use crate::story_catalog::lookup_mission;
use redcoop_protocol::*;

/// Host-side monitor for live story conversations, ride-along beats, and screen fades.
#[derive(Default)]
pub struct HostDialogueMonitor {
    active_mission_hash: JoaatHash,
    active_root: Option<String>,
    last_line: i32,
    last_paused: bool,
    end_hold_since_us: Option<i64>,
    line_started_us: i64,
    was_faded_out: bool,
    active_fade_barrier_id: u64,
}

impl HostDialogueMonitor {
    pub fn new() -> Self {
        Self {
            last_line: -1,
            ..Self::default()
        }
    }

    /// Poll Host's active mission conversations & screen-fade state.
    /// Emits `PacketPayload`s ready to send to the server/peers.
    pub fn tick(
        &mut self,
        active_mission_hash: JoaatHash,
        host_ped: Ped,
        master_us: MasterClockUs,
    ) -> Vec<PacketPayload> {
        let mut out = Vec::new();

        // 1. Screen fade synchronization (cutscene/mission transitions)
        let faded = natives::is_screen_faded_out();
        if faded && !self.was_faded_out {
            self.was_faded_out = true;
            self.active_fade_barrier_id = self.active_fade_barrier_id.wrapping_add(1).max(1);
            out.push(PacketPayload::BarrierAnnounce(BarrierEvent {
                barrier_id: self.active_fade_barrier_id,
                kind: BarrierKind::ScreenFade,
                context_hash: active_mission_hash as u64,
                label: "Story Transition".into(),
                release_at_us: None,
                waiting_peers: Vec::new(),
            }));
        } else if !faded && self.was_faded_out {
            self.was_faded_out = false;
        }

        // 2. Track active mission conversation root
        if active_mission_hash != self.active_mission_hash {
            if let Some(old_root) = self.active_root.take() {
                out.push(self.make_stop_event(&old_root));
            }
            self.active_mission_hash = active_mission_hash;
            self.last_line = -1;
            self.last_paused = false;
            self.end_hold_since_us = None;
        }

        if let Some(root) = self.active_root.clone() {
            let created = natives::is_scripted_conversation_created(&root);
            let playing = natives::is_scripted_conversation_playing(&root);
            let line = natives::get_current_scripted_conversation_line(&root);
            let ended = !created && !playing;
            let paused = created && !playing && line >= 0;

            if ended {
                let since = *self.end_hold_since_us.get_or_insert(master_us);
                // Hold 900ms before ending so brief inter-line silences don't stop Guests early
                if master_us - since >= 900_000 {
                    self.active_root = None;
                    self.last_line = -1;
                    self.last_paused = false;
                    self.end_hold_since_us = None;
                    out.push(self.make_stop_event(&root));
                    out.push(PacketPayload::RideAlongUpdate(RideAlongState {
                        active: false,
                        convoy_id: active_mission_hash as u64,
                        leader_net_id: 0,
                        leader_pos: Vec3::ZERO,
                        leader_speed: 0.0,
                        route_progress: 1.0,
                        active_conversation_id: None,
                        current_dialogue_line: 0,
                        line_elapsed_ms: 0,
                        master_time_us: master_us,
                        recommended_time_scale: 1.0,
                    }));
                }
            } else {
                self.end_hold_since_us = None;
                let conv_id = joaat(&root) as u64;
                if line >= 0 && line != self.last_line {
                    self.last_line = line;
                    self.line_started_us = master_us;
                    out.push(PacketPayload::ConversationEvent(ConversationSyncEvent {
                        conversation_id: conv_id,
                        root_hash: joaat(&root),
                        root_name: root.clone(),
                        speaker_role_hash: 0,
                        line_index: line as u32,
                        action: ConversationAction::AdvanceLine {
                            line_index: line as u32,
                            scheduled_us: master_us,
                        },
                        subtitle: None,
                    }));
                }
                if paused != self.last_paused {
                    self.last_paused = paused;
                    let action = if paused {
                        ConversationAction::PauseForSync {
                            reason: "Host mission paused dialogue".into(),
                            line_index: self.last_line.max(0) as u32,
                        }
                    } else {
                        ConversationAction::ResumeFromSync {
                            line_index: self.last_line.max(0) as u32,
                            resume_at_us: master_us,
                        }
                    };
                    out.push(PacketPayload::ConversationEvent(ConversationSyncEvent {
                        conversation_id: conv_id,
                        root_hash: joaat(&root),
                        root_name: root.clone(),
                        speaker_role_hash: 0,
                        line_index: self.last_line.max(0) as u32,
                        action,
                        subtitle: None,
                    }));
                }

                // Stream RideAlongState so Guest's PLL locks line elapsed time seamlessly
                let elapsed_ms = ((master_us - self.line_started_us).max(0) / 1000) as u32;
                let host_pos = natives::get_entity_coords(host_ped);
                let host_speed = natives::get_entity_speed(host_ped);
                out.push(PacketPayload::RideAlongUpdate(RideAlongState {
                    active: true,
                    convoy_id: active_mission_hash as u64,
                    leader_net_id: 0,
                    leader_pos: host_pos,
                    leader_speed: host_speed,
                    route_progress: 0.0,
                    active_conversation_id: Some(conv_id),
                    current_dialogue_line: self.last_line.max(0) as u32,
                    line_elapsed_ms: elapsed_ms,
                    master_time_us: master_us,
                    recommended_time_scale: 1.0,
                }));
            }
            return out;
        }

        // Not currently tracking a root: probe active mission's conversation roots
        if active_mission_hash != 0 && natives::is_any_conversation_playing() {
            if let Some(mission) = lookup_mission(active_mission_hash) {
                for &root in mission.convo_roots {
                    if natives::is_scripted_conversation_created(root)
                        || natives::is_scripted_conversation_playing(root)
                    {
                        let line = natives::get_current_scripted_conversation_line(root).max(0);
                        self.active_root = Some(root.to_string());
                        self.last_line = line;
                        self.last_paused = false;
                        self.line_started_us = master_us;
                        let conv_id = joaat(root) as u64;
                        out.push(PacketPayload::ConversationEvent(ConversationSyncEvent {
                            conversation_id: conv_id,
                            root_hash: joaat(root),
                            root_name: root.to_string(),
                            speaker_role_hash: 0,
                            line_index: line as u32,
                            action: ConversationAction::Start {
                                scheduled_start_us: master_us,
                            },
                            subtitle: None,
                        }));
                        break;
                    }
                }
            }
        }

        out
    }

    fn make_stop_event(&self, root: &str) -> PacketPayload {
        PacketPayload::ConversationEvent(ConversationSyncEvent {
            conversation_id: joaat(root) as u64,
            root_hash: joaat(root),
            root_name: root.to_string(),
            speaker_role_hash: 0,
            line_index: 0,
            action: ConversationAction::Stop,
            subtitle: None,
        })
    }
}

/// Guest-side conversation player that instantiates Host's story conversations using
/// Host's remote stand-in ped and mirror companions, keeping lines locked to Host.
#[derive(Default)]
pub struct GuestDialoguePlayer {
    root: Option<String>,
    loading: bool,
    playing: bool,
    target_line: u32,
    paused_for_sync: bool,
}

impl GuestDialoguePlayer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_root(&self) -> &str {
        self.root.as_deref().unwrap_or("")
    }

    pub fn start_or_sync(
        &mut self,
        root_name: &str,
        target_line: u32,
        host_standin_ped: Ped,
        companions: &[(Ped, JoaatHash)],
    ) {
        if root_name.is_empty() {
            return;
        }
        self.target_line = target_line;
        if self.root.as_deref() == Some(root_name) {
            // Already created/playing -> advance if Guest fell behind Host's line!
            if self.playing {
                let local_line = natives::get_current_scripted_conversation_line(root_name);
                if local_line >= 0 && (local_line as u32) < target_line {
                    let skips = (target_line - local_line as u32).min(4);
                    for _ in 0..skips {
                        natives::skip_to_next_scripted_conversation_line(root_name);
                    }
                }
            }
            return;
        }

        // Stop any previous conversation first
        self.stop();

        if natives::create_new_scripted_conversation(root_name) {
            if natives::does_entity_exist(host_standin_ped) {
                natives::add_ped_to_conversation(root_name, host_standin_ped, "ARTHUR");
                natives::add_ped_to_conversation(root_name, host_standin_ped, "JOHN");
            }
            let mut assigned_slots: Vec<&'static str> = Vec::new();
            let mut unmatched_peds: Vec<Ped> = Vec::new();
            for &(cped, model_hash) in companions {
                if !natives::does_entity_exist(cped) {
                    continue;
                }
                if let Some(slot) = speaker_slot_for_model(model_hash) {
                    natives::add_ped_to_conversation(root_name, cped, slot);
                    assigned_slots.push(slot);
                } else {
                    unmatched_peds.push(cped);
                }
            }
            let fallback_slots = [
                "DUTCH", "HOSEA", "SADIE", "CHARLES", "MICAH", "LENNY", "BILL", "JAVIER",
            ];
            let mut fb_iter = fallback_slots
                .into_iter()
                .filter(|s| !assigned_slots.contains(s));
            for cped in unmatched_peds {
                if let Some(slot) = fb_iter.next() {
                    natives::add_ped_to_conversation(root_name, cped, slot);
                }
            }
            natives::preload_script_conversation(root_name);
            self.root = Some(root_name.to_string());
            self.loading = true;
            self.playing = false;
            self.paused_for_sync = false;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused_for_sync = paused;
        if let Some(root) = &self.root {
            if self.playing {
                natives::pause_scripted_conversation(root, paused);
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(root) = self.root.take() {
            natives::stop_scripted_conversation(&root);
        }
        self.loading = false;
        self.playing = false;
        self.paused_for_sync = false;
    }

    pub fn tick(&mut self) {
        let Some(root) = self.root.clone() else { return };
        if self.loading && natives::is_scripted_conversation_loaded(&root) {
            self.loading = false;
            self.playing = true;
            natives::start_preloaded_conversation(&root);
            // Catch up to Host's current line if Guest joined mid-conversation
            for _ in 0..self.target_line.min(12) {
                let cur = natives::get_current_scripted_conversation_line(&root);
                if cur >= self.target_line as i32 {
                    break;
                }
                natives::skip_to_next_scripted_conversation_line(&root);
            }
            if self.paused_for_sync {
                natives::pause_scripted_conversation(&root, true);
            }
        }
    }
}

/// Maps well-known RDR2 Van der Linde gang story character model hashes to their
/// RDR2 scripted-conversation speaker slot names so voice & lip-sync attach to the
/// exact right mirror companion on Guests.
pub fn speaker_slot_for_model(model_hash: JoaatHash) -> Option<&'static str> {
    if model_hash == 0 {
        return None;
    }
    const KNOWN: &[(&str, &str)] = &[
        ("CS_DUTCH", "DUTCH"),
        ("CS_HOSEA", "HOSEA"),
        ("CS_SADIEADLER", "SADIE"),
        ("CS_CHARLESSMITH", "CHARLES"),
        ("CS_MICAHBELL", "MICAH"),
        ("CS_LENNY", "LENNY"),
        ("CS_BILLWILLIAMSON", "BILL"),
        ("CS_JAVIERESCUELLA", "JAVIER"),
        ("CS_JOHNMARSTON", "JOHN"),
        ("CS_UNCLE", "UNCLE"),
        ("CS_SEAN", "SEAN"),
        ("CS_KIERAN", "KIERAN"),
        ("CS_ABIGAILROBERTS", "ABIGAIL"),
        ("CS_JACKMARSTON", "JACK"),
        ("CS_STRAUSS", "STRAUSS"),
        ("CS_PEARSON", "PEARSON"),
        ("CS_SUSANGRIMSHAW", "SUSAN"),
        ("CS_KAREN", "KAREN"),
        ("CS_MARYBETH", "MARYBETH"),
        ("CS_TILLY", "TILLY"),
        ("CS_TRELAWNY", "TRELAWNY"),
        ("CS_SWANSON", "SWANSON"),
    ];
    for &(model_name, slot) in KNOWN {
        if joaat(model_name) == model_hash {
            return Some(slot);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_van_der_linde_gang_models_to_exact_speaker_slots() {
        assert_eq!(speaker_slot_for_model(joaat("CS_DUTCH")), Some("DUTCH"));
        assert_eq!(speaker_slot_for_model(joaat("CS_HOSEA")), Some("HOSEA"));
        assert_eq!(speaker_slot_for_model(joaat("CS_SADIEADLER")), Some("SADIE"));
        assert_eq!(speaker_slot_for_model(joaat("CS_CHARLESSMITH")), Some("CHARLES"));
        assert_eq!(speaker_slot_for_model(0), None);
        assert_eq!(speaker_slot_for_model(joaat("A_C_HORSE_MORGAN_BAY")), None);
    }
}
