use redcoop_protocol::{BarrierEvent, BarrierKind, MasterClockUs, PeerId};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct ActiveBarrier {
    barrier_id: u64,
    kind: BarrierKind,
    context_hash: u64,
    label: String,
    required_peers: HashSet<PeerId>,
    ready_peers: HashSet<PeerId>,
    created_at_us: MasterClockUs,
    timeout_us: i64,
}

/// Authoritative barrier coordinator ensuring ALL players enter cutscenes, start missions,
/// pass ride-along dialogue gates, and finish loading screens in lockstep unison.
#[derive(Debug, Default)]
pub struct BarrierCoordinator {
    next_id: u64,
    active: HashMap<u64, ActiveBarrier>,
}

impl BarrierCoordinator {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active: HashMap::new(),
        }
    }

    pub fn open_barrier(
        &mut self,
        kind: BarrierKind,
        context_hash: u64,
        label: impl Into<String>,
        peers: impl IntoIterator<Item = PeerId>,
        now_master_us: MasterClockUs,
        proton_grace_ms: u32,
    ) -> BarrierEvent {
        let barrier_id = self.next_id;
        self.next_id += 1;

        let required_peers: HashSet<PeerId> = peers.into_iter().collect();
        let base_timeout_ms: i64 = match kind {
            BarrierKind::RideAlongDialogueLine => 3_500,
            BarrierKind::ScreenFade => 8_000,
            BarrierKind::CutsceneEnter | BarrierKind::CutsceneExit => 15_000,
            BarrierKind::MissionStart | BarrierKind::CheckpointReload | BarrierKind::FastTravelOrSleep => 20_000,
        };
        let timeout_us = (base_timeout_ms + proton_grace_ms as i64) * 1000;
        let label = label.into();

        let waiting: Vec<PeerId> = required_peers.iter().copied().collect();
        self.active.insert(
            barrier_id,
            ActiveBarrier {
                barrier_id,
                kind,
                context_hash,
                label: label.clone(),
                required_peers,
                ready_peers: HashSet::new(),
                created_at_us: now_master_us,
                timeout_us,
            },
        );

        BarrierEvent {
            barrier_id,
            kind,
            context_hash,
            label,
            release_at_us: None,
            waiting_peers: waiting,
        }
    }

    /// Mark a peer ready for `barrier_id`. If all required peers are ready, removes the barrier
    /// and returns `Some((barrier_id, release_at_us))` scheduled `lead_us` in the future.
    pub fn mark_ready(
        &mut self,
        barrier_id: u64,
        peer_id: PeerId,
        now_master_us: MasterClockUs,
        lead_us: i64,
    ) -> Option<(u64, MasterClockUs)> {
        let ready_all = {
            let b = self.active.get_mut(&barrier_id)?;
            b.ready_peers.insert(peer_id);
            b.required_peers.is_subset(&b.ready_peers)
        };
        if ready_all {
            self.active.remove(&barrier_id);
            return Some((barrier_id, now_master_us + lead_us));
        }
        None
    }

    /// Remove a disconnected peer from all open barriers; returns any barriers now unblocked.
    pub fn on_peer_disconnected(
        &mut self,
        peer_id: PeerId,
        now_master_us: MasterClockUs,
        lead_us: i64,
    ) -> Vec<(u64, MasterClockUs)> {
        let mut released = Vec::new();
        let ids: Vec<u64> = self.active.keys().copied().collect();
        for id in ids {
            if let Some(b) = self.active.get_mut(&id) {
                b.required_peers.remove(&peer_id);
                b.ready_peers.remove(&peer_id);
                if b.required_peers.is_subset(&b.ready_peers) {
                    released.push((id, now_master_us + lead_us));
                }
            }
        }
        for (id, _) in &released {
            self.active.remove(id);
        }
        released
    }

    /// Force-release any barrier whose timeout elapsed (prevents permanent deadlock if a client hangs).
    pub fn poll_timeouts(
        &mut self,
        now_master_us: MasterClockUs,
        lead_us: i64,
    ) -> Vec<(u64, MasterClockUs)> {
        let expired: Vec<u64> = self
            .active
            .values()
            .filter(|b| now_master_us - b.created_at_us >= b.timeout_us)
            .map(|b| b.barrier_id)
            .collect();
        let mut released = Vec::new();
        for id in expired {
            self.active.remove(&id);
            released.push((id, now_master_us + lead_us));
        }
        released
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_events(&self) -> Vec<BarrierEvent> {
        self.active
            .values()
            .map(|b| {
                let waiting: Vec<PeerId> = b
                    .required_peers
                    .difference(&b.ready_peers)
                    .copied()
                    .collect();
                BarrierEvent {
                    barrier_id: b.barrier_id,
                    kind: b.kind,
                    context_hash: b.context_hash,
                    label: b.label.clone(),
                    release_at_us: None,
                    waiting_peers: waiting,
                }
            })
            .collect()
    }
}
