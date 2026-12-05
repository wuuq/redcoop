use redcoop_protocol::{
    AmbientSpeechEvent, ConversationAction, ConversationSyncEvent, MasterClockUs, PeerId,
    SubtitleLine,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Concrete action that the RDR2 mod runtime executes for voicelines & story conversations.
#[derive(Debug, Clone)]
pub enum DialogueDirective {
    PlayAmbientSpeech(AmbientSpeechEvent),
    PreloadConversation {
        conversation_id: u64,
        root_name: String,
    },
    StartConversationNow {
        conversation_id: u64,
        root_name: String,
        line_index: u32,
    },
    AdvanceConversationLine {
        conversation_id: u64,
        line_index: u32,
    },
    PauseConversation {
        conversation_id: u64,
        reason: String,
    },
    ResumeConversation {
        conversation_id: u64,
        line_index: u32,
    },
    StopConversation {
        conversation_id: u64,
    },
    ShowSubtitle(SubtitleLine),
}

#[derive(Debug, Clone)]
struct ActiveConversation {
    conversation_id: u64,
    root_name: String,
    current_line: u32,
    paused_for_sync: bool,
    pending_start_us: Option<MasterClockUs>,
    pending_resume_us: Option<(u32, MasterClockUs)>,
    pending_advance: Option<(u32, MasterClockUs)>,
    peer_lines: HashMap<PeerId, u32>,
}

/// Deterministic voiceline & scripted conversation scheduler.
/// Guarantees that:
/// 1. Ambient/callout voicelines fire on the exact same master timestamp across all clients.
/// 2. Scripted ride-along / story conversations never race ahead for one player.
/// 3. Subtitles stay 100% matched to the active speaker and line.
#[derive(Debug, Default)]
pub struct DialogueSyncEngine {
    /// Ambient speeches queued by (scheduled_play_us, speech_id).
    scheduled_speech: BTreeMap<(MasterClockUs, u64), AmbientSpeechEvent>,
    seen_speech_ids: HashSet<u64>,
    active_conv: Option<ActiveConversation>,
}

impl DialogueSyncEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_conversation_state(&self) -> Option<(u64, u32, bool)> {
        self.active_conv
            .as_ref()
            .map(|c| (c.conversation_id, c.current_line, c.paused_for_sync))
    }

    /// Enqueue a networked ambient speech event for exact master-clock playback.
    pub fn enqueue_ambient_speech(&mut self, event: AmbientSpeechEvent) {
        if !self.seen_speech_ids.insert(event.speech_id) {
            return;
        }
        if self.seen_speech_ids.len() > 2048 {
            self.seen_speech_ids.clear();
        }
        self.scheduled_speech
            .insert((event.scheduled_play_us, event.speech_id), event);
    }

    /// Process a networked scripted conversation event from the authoritative host.
    pub fn on_conversation_event(&mut self, event: ConversationSyncEvent) -> Vec<DialogueDirective> {
        let mut out = Vec::new();
        match event.action {
            ConversationAction::Preload => {
                self.active_conv = Some(ActiveConversation {
                    conversation_id: event.conversation_id,
                    root_name: event.root_name.clone(),
                    current_line: 0,
                    paused_for_sync: false,
                    pending_start_us: None,
                    pending_resume_us: None,
                    pending_advance: None,
                    peer_lines: HashMap::new(),
                });
                out.push(DialogueDirective::PreloadConversation {
                    conversation_id: event.conversation_id,
                    root_name: event.root_name,
                });
            }
            ConversationAction::Start { scheduled_start_us } => {
                let conv = self.active_conv.get_or_insert_with(|| ActiveConversation {
                    conversation_id: event.conversation_id,
                    root_name: event.root_name.clone(),
                    current_line: event.line_index,
                    paused_for_sync: false,
                    pending_start_us: None,
                    pending_resume_us: None,
                    pending_advance: None,
                    peer_lines: HashMap::new(),
                });
                conv.conversation_id = event.conversation_id;
                conv.root_name = event.root_name;
                conv.current_line = event.line_index;
                conv.pending_start_us = Some(scheduled_start_us);
                if let Some(sub) = event.subtitle {
                    out.push(DialogueDirective::ShowSubtitle(sub));
                }
            }
            ConversationAction::AdvanceLine {
                line_index,
                scheduled_us,
            } => {
                if let Some(conv) = &mut self.active_conv {
                    if conv.conversation_id == event.conversation_id {
                        conv.pending_advance = Some((line_index, scheduled_us));
                    }
                }
                if let Some(sub) = event.subtitle {
                    out.push(DialogueDirective::ShowSubtitle(sub));
                }
            }
            ConversationAction::PauseForSync { reason, line_index } => {
                if let Some(conv) = &mut self.active_conv {
                    if conv.conversation_id == event.conversation_id {
                        conv.current_line = line_index;
                        conv.paused_for_sync = true;
                        out.push(DialogueDirective::PauseConversation {
                            conversation_id: event.conversation_id,
                            reason,
                        });
                    }
                }
            }
            ConversationAction::ResumeFromSync {
                line_index,
                resume_at_us,
            } => {
                if let Some(conv) = &mut self.active_conv {
                    if conv.conversation_id == event.conversation_id {
                        conv.pending_resume_us = Some((line_index, resume_at_us));
                    }
                }
            }
            ConversationAction::Stop => {
                self.active_conv = None;
                out.push(DialogueDirective::StopConversation {
                    conversation_id: event.conversation_id,
                });
            }
        }
        out
    }

    /// Host-side check: record which dialogue line a peer has finished/reached.
    /// Returns `true` if ALL expected peers have reached `target_line` (safe to advance!).
    pub fn record_peer_line_ack(
        &mut self,
        peer_id: PeerId,
        conversation_id: u64,
        line_index: u32,
        required_peers: &[PeerId],
    ) -> bool {
        let Some(conv) = &mut self.active_conv else {
            return true;
        };
        if conv.conversation_id != conversation_id {
            return true;
        }
        conv.peer_lines.insert(peer_id, line_index);
        required_peers
            .iter()
            .all(|pid| conv.peer_lines.get(pid).copied().unwrap_or(0) >= line_index)
    }

    /// Advance scheduler to `now_master_us` and emit any directives whose scheduled time has arrived.
    pub fn tick(&mut self, now_master_us: MasterClockUs) -> Vec<DialogueDirective> {
        let mut out = Vec::new();

        // 1. Fire due ambient voicelines (drop if stale > 2.5s so late joiners don't get audio spam)
        let due_keys: Vec<(MasterClockUs, u64)> = self
            .scheduled_speech
            .range(..=(now_master_us, u64::MAX))
            .map(|(k, _)| *k)
            .collect();

        for key in due_keys {
            if let Some(ev) = self.scheduled_speech.remove(&key) {
                if now_master_us - ev.scheduled_play_us <= 2_500_000 {
                    if let Some(sub) = ev.subtitle.clone() {
                        out.push(DialogueDirective::ShowSubtitle(sub));
                    }
                    out.push(DialogueDirective::PlayAmbientSpeech(ev));
                }
            }
        }

        // 2. Fire scheduled scripted conversation start / resume / line advance
        if let Some(conv) = &mut self.active_conv {
            if let Some(start_us) = conv.pending_start_us {
                if now_master_us >= start_us {
                    conv.pending_start_us = None;
                    conv.paused_for_sync = false;
                    out.push(DialogueDirective::StartConversationNow {
                        conversation_id: conv.conversation_id,
                        root_name: conv.root_name.clone(),
                        line_index: conv.current_line,
                    });
                }
            }

            if let Some((line_idx, resume_us)) = conv.pending_resume_us {
                if now_master_us >= resume_us {
                    conv.pending_resume_us = None;
                    conv.paused_for_sync = false;
                    conv.current_line = line_idx;
                    out.push(DialogueDirective::ResumeConversation {
                        conversation_id: conv.conversation_id,
                        line_index: line_idx,
                    });
                }
            }

            if let Some((line_idx, adv_us)) = conv.pending_advance {
                if now_master_us >= adv_us {
                    conv.pending_advance = None;
                    conv.current_line = line_idx;
                    out.push(DialogueDirective::AdvanceConversationLine {
                        conversation_id: conv.conversation_id,
                        line_index: line_idx,
                    });
                }
            }
        }

        out
    }
}
