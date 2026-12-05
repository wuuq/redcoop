use redcoop_protocol::*;
use redcoop_sync::{BarrierCoordinator, HostPacingAdvisor, HostPacingDecision, MarkerReconciler};
use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug)]
struct PeerConn {
    id: PeerId,
    addr: SocketAddr,
    name: String,
    role: PeerRole,
    platform: PlatformKind,
    link: ReliableLink,
    last_seen_us: i64,
    last_pos: Vec3,
    last_heading: f32,
    rtt_ms: u32,
    drift_ms: i32,
    in_cutscene: bool,
    loading: bool,
}

pub struct ServerOptions {
    pub bind_addr: String,
    pub password: String,
    pub config: SessionConfig,
    pub enable_lan_beacon: bool,
}

pub struct RedCoopServer {
    socket: UdpSocket,
    beacon_socket: Option<UdpSocket>,
    password: String,
    config: SessionConfig,
    epoch: Instant,
    next_peer_id: PeerId,
    peers: HashMap<PeerId, PeerConn>,
    addr_to_peer: HashMap<SocketAddr, PeerId>,
    story_snapshot: StoryStateSnapshot,
    markers: MarkerReconciler,
    barriers: BarrierCoordinator,
    pacing: HostPacingAdvisor,
    active_scene_id: Option<u64>,
    last_beacon_us: i64,
    last_reconcile_us: i64,
    last_maintenance_us: i64,
}

impl RedCoopServer {
    pub fn bind(opts: ServerOptions) -> io::Result<Self> {
        let socket = UdpSocket::bind(&opts.bind_addr)?;
        socket.set_nonblocking(true)?;

        let beacon_socket = if opts.enable_lan_beacon {
            match UdpSocket::bind("0.0.0.0:0") {
                Ok(s) => {
                    let _ = s.set_broadcast(true);
                    let _ = s.set_nonblocking(true);
                    Some(s)
                }
                Err(_) => None,
            }
        } else {
            None
        };

        let story_snapshot = StoryStateSnapshot {
            revision: 0,
            master_time_us: 0,
            in_mission: false,
            active_mission_hash: 0,
            active_mission_name: String::new(),
            objective_text: String::new(),
            objective_hash: 0,
            chapter_id: 1,
            checkpoint_id: 0,
            scripts: Vec::new(),
            environment: WorldEnvironment::default(),
            wanted_level: 0,
            bounty_cents: 0,
        };

        Ok(Self {
            socket,
            beacon_socket,
            password: opts.password,
            config: opts.config,
            epoch: Instant::now(),
            next_peer_id: 1,
            peers: HashMap::new(),
            addr_to_peer: HashMap::new(),
            story_snapshot,
            markers: MarkerReconciler::new(),
            barriers: BarrierCoordinator::new(),
            pacing: HostPacingAdvisor::new(),
            active_scene_id: None,
            last_beacon_us: 0,
            last_reconcile_us: 0,
            last_maintenance_us: 0,
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub fn master_time_us(&self) -> MasterClockUs {
        self.epoch.elapsed().as_micros() as i64
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    pub fn run_until(&mut self, stop: Arc<AtomicBool>) -> io::Result<()> {
        let mut buf = vec![0u8; 65535];
        while !stop.load(Ordering::Relaxed) {
            self.step(&mut buf)?;
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    pub fn step(&mut self, buf: &mut [u8]) -> io::Result<()> {
        loop {
            match self.socket.recv_from(buf) {
                Ok((len, src)) => {
                    let recv_us = self.master_time_us();
                    if let Ok(frame) = WireFrame::decode(&buf[..len]) {
                        self.handle_frame(src, frame, recv_us);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => continue,
                Err(e) => return Err(e),
            }
        }

        let now_us = self.master_time_us();
        if now_us - self.last_maintenance_us >= 25_000 {
            self.last_maintenance_us = now_us;
            self.run_maintenance(now_us);
        }

        if now_us - self.last_reconcile_us >= 5_000_000 && !self.peers.is_empty() {
            self.last_reconcile_us = now_us;
            // Periodic full marker reconciliation to guarantee zero ghost/missing blips
            let snap = self.markers.full_snapshot();
            self.broadcast_to_clients(PacketPayload::MarkerDelta(snap), now_us);
        }

        if self.beacon_socket.is_some() && now_us - self.last_beacon_us >= 2_000_000 {
            self.last_beacon_us = now_us;
            self.send_lan_beacon();
        }

        Ok(())
    }

    fn handle_frame(&mut self, src: SocketAddr, frame: WireFrame, recv_us: MasterClockUs) {
        if let Some(&peer_id) = self.addr_to_peer.get(&src) {
            let need_ack = if let Some(peer) = self.peers.get_mut(&peer_id) {
                peer.last_seen_us = recv_us;
                peer.link.on_receive(frame)
            } else {
                false
            };

            if need_ack {
                if let Some(peer) = self.peers.get(&peer_id) {
                    let ack = peer.link.build_ack_frame();
                    self.send_raw(src, &ack);
                }
            }

            let mut received = Vec::new();
            if let Some(peer) = self.peers.get_mut(&peer_id) {
                while let Some(payload) = peer.link.pop_received() {
                    received.push(payload);
                }
            }

            for payload in received {
                self.handle_peer_payload(peer_id, payload, recv_us);
            }
        } else if let Some(PacketPayload::Hello {
            protocol_version,
            player_name,
            platform,
            password,
            save_meta: _,
        }) = frame.payload
        {
            self.handle_hello(src, protocol_version, player_name, platform, password, recv_us);
        }
    }

    fn handle_hello(
        &mut self,
        src: SocketAddr,
        protocol_version: u16,
        player_name: String,
        platform: PlatformKind,
        password: String,
        now_us: MasterClockUs,
    ) {
        if protocol_version != PROTOCOL_VERSION {
            self.send_control_direct(
                src,
                PacketPayload::Reject {
                    reason: format!(
                        "Protocol mismatch: server v{PROTOCOL_VERSION}, client v{protocol_version}"
                    ),
                },
            );
            return;
        }
        if !self.password.is_empty() && password != self.password {
            self.send_control_direct(
                src,
                PacketPayload::Reject {
                    reason: "Incorrect session password".into(),
                },
            );
            return;
        }
        if self.peers.len() >= self.config.max_players as usize {
            self.send_control_direct(
                src,
                PacketPayload::Reject {
                    reason: format!("Session is full ({} players)", self.config.max_players),
                },
            );
            return;
        }

        let id = self.next_peer_id;
        self.next_peer_id = self.next_peer_id.wrapping_add(1).max(1);
        let role = if self.peers.values().any(|p| p.role == PeerRole::Host) {
            PeerRole::Client
        } else {
            PeerRole::Host
        };

        let clean_name = if player_name.trim().is_empty() {
            format!("Outlaw-{id}")
        } else {
            player_name.trim().chars().take(32).collect()
        };

        println!(
            "[RedCoop] Peer #{id} ({clean_name}) joined as {role:?} on {platform:?} from {src}"
        );

        let conn = PeerConn {
            id,
            addr: src,
            name: clean_name,
            role,
            platform,
            link: ReliableLink::default(),
            last_seen_us: now_us,
            last_pos: Vec3::ZERO,
            last_heading: 0.0,
            rtt_ms: 0,
            drift_ms: 0,
            in_cutscene: false,
            loading: false,
        };
        self.peers.insert(id, conn);
        self.addr_to_peer.insert(src, id);

        let peers_summary = self.peer_summaries();
        let welcome = PacketPayload::Welcome {
            assigned_peer_id: id,
            role,
            config: self.config.clone(),
            master_time_us: self.master_time_us(),
            peers: peers_summary.clone(),
            story_snapshot: self.story_snapshot.clone(),
            markers: self.markers.full_snapshot(),
        };
        self.send_to_peer(id, welcome, now_us);
        self.broadcast_except(id, PacketPayload::PeerListUpdate { peers: peers_summary }, now_us);
    }

    fn handle_peer_payload(
        &mut self,
        peer_id: PeerId,
        payload: PacketPayload,
        recv_us: MasterClockUs,
    ) {
        let is_host = self
            .peers
            .get(&peer_id)
            .map(|p| p.role == PeerRole::Host)
            .unwrap_or(false);

        match payload {
            PacketPayload::ClockPing { client_send_us, seq } => {
                let send_us = self.master_time_us();
                self.send_to_peer(
                    peer_id,
                    PacketPayload::ClockPong {
                        client_send_us,
                        server_recv_us: recv_us,
                        server_send_us: send_us,
                        seq,
                    },
                    send_us,
                );
            }
            PacketPayload::Disconnect { reason, .. } => {
                println!("[RedCoop] Peer #{peer_id} disconnected: {reason}");
                self.remove_peer(peer_id, recv_us, &reason);
            }
            PacketPayload::ClientTelemetry {
                fps: _,
                frame_time_ms: _,
                drift_ms,
                in_cutscene,
                loading,
                active_conv_line: _,
                active_scene_phase,
                ..
            } => {
                if let Some(p) = self.peers.get_mut(&peer_id) {
                    p.drift_ms = drift_ms;
                    p.in_cutscene = in_cutscene;
                    p.loading = loading;
                }
                if let Some((scene_id, phase)) = active_scene_phase {
                    self.pacing.report_peer_phase(peer_id, scene_id, phase, recv_us);
                }
            }
            PacketPayload::PlayerStateUpdate(mut state) => {
                state.peer_id = peer_id;
                state.master_time_us = recv_us;
                if let Some(p) = self.peers.get_mut(&peer_id) {
                    p.last_pos = state.pos;
                    p.last_heading = state.heading;
                }
                self.broadcast_except(peer_id, PacketPayload::PlayerStateUpdate(state), recv_us);
            }
            PacketPayload::WorldEntityBatch {
                entities,
                removed_net_ids,
                ..
            } if is_host => {
                self.broadcast_except(
                    peer_id,
                    PacketPayload::WorldEntityBatch {
                        master_time_us: recv_us,
                        entities,
                        removed_net_ids,
                    },
                    recv_us,
                );
            }
            PacketPayload::CombatHit(mut hit) => {
                hit.attacker_peer = peer_id;
                hit.master_time_us = recv_us;
                self.broadcast_except(peer_id, PacketPayload::CombatHit(hit), recv_us);
            }
            PacketPayload::StoryState(mut snap) if is_host => {
                snap.master_time_us = recv_us;
                self.story_snapshot = snap.clone();
                self.broadcast_except(peer_id, PacketPayload::StoryState(snap), recv_us);
            }
            PacketPayload::MarkerDelta(delta) if is_host => {
                let _ = self.markers.apply_delta(delta.clone());
                self.broadcast_except(peer_id, PacketPayload::MarkerDelta(delta), recv_us);
            }
            PacketPayload::RequestFullResync { reason, .. } => {
                println!("[RedCoop] Full resync requested by Peer #{peer_id}: {reason}");
                let story = self.story_snapshot.clone();
                let markers = self.markers.full_snapshot();
                self.send_to_peer(peer_id, PacketPayload::StoryState(story), recv_us);
                self.send_to_peer(peer_id, PacketPayload::MarkerDelta(markers), recv_us);
            }
            PacketPayload::AmbientSpeech(mut ev) => {
                // Schedule slightly in the future on the authoritative clock so EVERY peer plays in unison
                let lead_us = self.dynamic_sync_lead_us();
                ev.scheduled_play_us = recv_us + lead_us;
                ev.speaker_peer_id = Some(peer_id);
                self.broadcast_all(PacketPayload::AmbientSpeech(ev), recv_us);
            }
            PacketPayload::ConversationEvent(mut ev) if is_host => {
                let lead_us = self.dynamic_sync_lead_us();
                match &mut ev.action {
                    ConversationAction::Start { scheduled_start_us } => {
                        *scheduled_start_us = recv_us + lead_us;
                    }
                    ConversationAction::AdvanceLine { scheduled_us, .. } => {
                        *scheduled_us = recv_us + lead_us;
                    }
                    ConversationAction::ResumeFromSync { resume_at_us, .. } => {
                        *resume_at_us = recv_us + lead_us;
                    }
                    _ => {}
                }
                self.broadcast_all(PacketPayload::ConversationEvent(ev), recv_us);
            }
            PacketPayload::DialogueLineAck {
                conversation_id,
                line_index,
                local_elapsed_ms,
                ..
            } => {
                self.broadcast_except(
                    peer_id,
                    PacketPayload::DialogueLineAck {
                        peer_id,
                        conversation_id,
                        line_index,
                        local_elapsed_ms,
                    },
                    recv_us,
                );
            }
            PacketPayload::RideAlongUpdate(mut ride) if is_host => {
                ride.master_time_us = recv_us;
                self.broadcast_except(peer_id, PacketPayload::RideAlongUpdate(ride), recv_us);
            }
            PacketPayload::CutsceneTick(mut tick) if is_host => {
                tick.master_time_us = recv_us;
                if tick.stage == CutsceneStage::Finished {
                    self.active_scene_id = None;
                    self.pacing.reset();
                } else {
                    self.active_scene_id = Some(tick.scene_instance_id);
                    // Evaluate if any peer stalled -> automatically advise host/clients!
                    match self.pacing.evaluate_host(
                        tick.scene_instance_id,
                        tick.time_sec,
                        recv_us,
                        self.config.hard_drift_ms,
                    ) {
                        HostPacingDecision::PauseForLaggingPeer { peer_id: slow, lag_ms } => {
                            tick.stage = CutsceneStage::PausedForCatchup;
                            tick.playback_rate = 0.0;
                            println!(
                                "[RedCoop] Cutscene auto-hold: waiting for Peer #{slow} ({lag_ms}ms behind)"
                            );
                        }
                        HostPacingDecision::ContinueNormal { recommended_rate } => {
                            tick.playback_rate = recommended_rate;
                        }
                        HostPacingDecision::ResumeAll => {
                            tick.stage = CutsceneStage::Playing;
                            tick.playback_rate = 1.0;
                        }
                    }
                }
                self.broadcast_all(PacketPayload::CutsceneTick(tick), recv_us);
            }
            PacketPayload::CutscenePhaseReport {
                scene_instance_id,
                time_sec,
                ..
            } => {
                self.pacing
                    .report_peer_phase(peer_id, scene_instance_id, time_sec, recv_us);
            }
            PacketPayload::BarrierAnnounce(ev) if is_host => {
                let all_peers: Vec<PeerId> = self.peers.keys().copied().collect();
                let opened = self.barriers.open_barrier(
                    ev.kind,
                    ev.context_hash,
                    ev.label,
                    all_peers,
                    recv_us,
                    self.config.proton_stutter_grace_ms,
                );
                self.broadcast_all(PacketPayload::BarrierAnnounce(opened), recv_us);
            }
            PacketPayload::BarrierReady { barrier_id, .. } => {
                let lead_us = self.dynamic_sync_lead_us();
                if let Some((bid, release_at_us)) =
                    self.barriers.mark_ready(barrier_id, peer_id, recv_us, lead_us)
                {
                    self.broadcast_all(
                        PacketPayload::BarrierRelease {
                            barrier_id: bid,
                            release_at_us,
                        },
                        recv_us,
                    );
                }
            }
            PacketPayload::ChatMessage { text, .. } => {
                let sender_name = self
                    .peers
                    .get(&peer_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("Peer-{peer_id}"));
                self.broadcast_all(
                    PacketPayload::ChatMessage {
                        sender_id: peer_id,
                        sender_name,
                        text,
                    },
                    recv_us,
                );
            }
            PacketPayload::TeleportToPeerRequest { target_id, .. } => {
                if let Some(target) = self.peers.get(&target_id) {
                    let cmd = PacketPayload::TeleportCommand {
                        pos: target.last_pos,
                        heading: target.last_heading,
                        reason: format!("Regrouped with {}", target.name),
                    };
                    self.send_to_peer(peer_id, cmd, recv_us);
                }
            }
            _ => {}
        }
    }

    fn run_maintenance(&mut self, now_us: MasterClockUs) {
        // 1. Retransmit unacked reliable frames
        let peer_ids: Vec<PeerId> = self.peers.keys().copied().collect();
        for pid in peer_ids {
            let (addr, retx) = if let Some(p) = self.peers.get_mut(&pid) {
                (p.addr, p.link.collect_retransmits(now_us))
            } else {
                continue;
            };
            for frame in retx {
                self.send_raw(addr, &frame);
            }
        }

        // 2. Timeout inactive peers (20s silence — generous for RDR2 loading screens & Proton stalls)
        let timed_out: Vec<PeerId> = self
            .peers
            .values()
            .filter(|p| now_us - p.last_seen_us > 20_000_000)
            .map(|p| p.id)
            .collect();
        for pid in timed_out {
            println!("[RedCoop] Peer #{pid} timed out");
            self.remove_peer(pid, now_us, "Connection timed out");
        }

        // 3. Release any expired barriers so no client hangs permanently
        let lead_us = self.dynamic_sync_lead_us();
        for (barrier_id, release_at_us) in self.barriers.poll_timeouts(now_us, lead_us) {
            println!("[RedCoop] Barrier #{barrier_id} released on grace timeout");
            self.broadcast_all(
                PacketPayload::BarrierRelease {
                    barrier_id,
                    release_at_us,
                },
                now_us,
            );
        }
    }

    fn remove_peer(&mut self, peer_id: PeerId, now_us: MasterClockUs, reason: &str) {
        let Some(removed) = self.peers.remove(&peer_id) else {
            return;
        };
        self.addr_to_peer.remove(&removed.addr);
        self.pacing.remove_peer(peer_id);

        // Migrate Host role if Host disconnected
        if removed.role == PeerRole::Host {
            if let Some(next_host_id) = self.peers.keys().copied().min() {
                if let Some(p) = self.peers.get_mut(&next_host_id) {
                    p.role = PeerRole::Host;
                    println!("[RedCoop] Migrated Host authority to Peer #{next_host_id} ({})", p.name);
                }
            }
        }

        let lead_us = self.dynamic_sync_lead_us();
        for (barrier_id, release_at_us) in self.barriers.on_peer_disconnected(peer_id, now_us, lead_us) {
            self.broadcast_all(
                PacketPayload::BarrierRelease {
                    barrier_id,
                    release_at_us,
                },
                now_us,
            );
        }

        self.broadcast_all(
            PacketPayload::Disconnect {
                peer_id,
                reason: reason.to_string(),
            },
            now_us,
        );
        let summaries = self.peer_summaries();
        self.broadcast_all(PacketPayload::PeerListUpdate { peers: summaries }, now_us);
    }

    fn dynamic_sync_lead_us(&self) -> i64 {
        let max_rtt_ms = self.peers.values().map(|p| p.rtt_ms).max().unwrap_or(20);
        let computed = (max_rtt_ms + 60).max(self.config.sync_lead_ms).min(500);
        (computed as i64) * 1000
    }

    fn peer_summaries(&self) -> Vec<PeerSummary> {
        let mut out: Vec<PeerSummary> = self
            .peers
            .values()
            .map(|p| PeerSummary {
                id: p.id,
                name: p.name.clone(),
                role: p.role,
                platform: p.platform,
                rtt_ms: p.rtt_ms,
                drift_ms: p.drift_ms,
                in_cutscene: p.in_cutscene,
                loading: p.loading,
            })
            .collect();
        out.sort_by_key(|p| p.id);
        out
    }

    fn send_to_peer(&mut self, peer_id: PeerId, payload: PacketPayload, now_us: MasterClockUs) {
        let (addr, frame) = match self.peers.get_mut(&peer_id) {
            Some(p) => (p.addr, p.link.build_frame(payload, now_us)),
            None => return,
        };
        self.send_raw(addr, &frame);
    }

    fn broadcast_all(&mut self, payload: PacketPayload, now_us: MasterClockUs) {
        let ids: Vec<PeerId> = self.peers.keys().copied().collect();
        for id in ids {
            self.send_to_peer(id, payload.clone(), now_us);
        }
    }

    fn broadcast_except(&mut self, exclude: PeerId, payload: PacketPayload, now_us: MasterClockUs) {
        let ids: Vec<PeerId> = self.peers.keys().copied().filter(|&id| id != exclude).collect();
        for id in ids {
            self.send_to_peer(id, payload.clone(), now_us);
        }
    }

    fn broadcast_to_clients(&mut self, payload: PacketPayload, now_us: MasterClockUs) {
        let ids: Vec<PeerId> = self
            .peers
            .values()
            .filter(|p| p.role == PeerRole::Client)
            .map(|p| p.id)
            .collect();
        for id in ids {
            self.send_to_peer(id, payload.clone(), now_us);
        }
    }

    fn send_control_direct(&self, dst: SocketAddr, payload: PacketPayload) {
        let frame = WireFrame {
            version: PROTOCOL_VERSION,
            channel: DeliveryChannel::Control,
            flags: 0,
            seq: 0,
            ack: 0,
            ack_bits: 0,
            payload: Some(payload),
        };
        self.send_raw(dst, &frame);
    }

    fn send_raw(&self, dst: SocketAddr, frame: &WireFrame) {
        if let Ok(bytes) = frame.encode() {
            let _ = self.socket.send_to(&bytes, dst);
        }
    }

    fn send_lan_beacon(&self) {
        let Some(sock) = &self.beacon_socket else {
            return;
        };
        let port = self.socket.local_addr().map(|a| a.port()).unwrap_or(DEFAULT_PORT);
        let host_name = self
            .peers
            .values()
            .find(|p| p.role == PeerRole::Host)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Open Lobby".into());

        let beacon = LanBeacon {
            protocol_version: PROTOCOL_VERSION,
            session_name: self.config.session_name.clone(),
            host_name,
            game_port: port,
            player_count: self.peers.len() as u8,
            max_players: self.config.max_players,
            in_mission: self.story_snapshot.in_mission,
            chapter_id: self.story_snapshot.chapter_id,
        };
        if let Ok(bytes) = serde_json::to_vec(&beacon) {
            let _ = sock.send_to(&bytes, ("255.255.255.255", LAN_DISCOVERY_PORT));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_handshake_clock_sync_and_barrier_release() {
        let mut server = RedCoopServer::bind(ServerOptions {
            bind_addr: "127.0.0.1:0".into(),
            password: "posse".into(),
            config: SessionConfig::default(),
            enable_lan_beacon: false,
        })
        .expect("bind server");
        let addr = server.local_addr().unwrap();

        let c1 = UdpSocket::bind("127.0.0.1:0").unwrap();
        let c2 = UdpSocket::bind("127.0.0.1:0").unwrap();
        c1.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        c2.set_read_timeout(Some(Duration::from_millis(500))).unwrap();

        let send_hello = |sock: &UdpSocket, name: &str, platform: PlatformKind| {
            let f = WireFrame {
                version: PROTOCOL_VERSION,
                channel: DeliveryChannel::Control,
                flags: 0,
                seq: 1,
                ack: 0,
                ack_bits: 0,
                payload: Some(PacketPayload::Hello {
                    protocol_version: PROTOCOL_VERSION,
                    player_name: name.into(),
                    platform,
                    password: "posse".into(),
                    save_meta: None,
                }),
            };
            sock.send_to(&f.encode().unwrap(), addr).unwrap();
        };

        send_hello(&c1, "ArthurHost", PlatformKind::LinuxProton);
        send_hello(&c2, "JohnClient", PlatformKind::Windows);

        let mut sbuf = vec![0u8; 65535];
        for _ in 0..5 {
            server.step(&mut sbuf).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.peer_count(), 2);

        let mut rbuf = [0u8; 65535];
        let (n1, _) = c1.recv_from(&mut rbuf).unwrap();
        let w1 = WireFrame::decode(&rbuf[..n1]).unwrap();
        assert!(matches!(
            w1.payload,
            Some(PacketPayload::Welcome {
                role: PeerRole::Host,
                ..
            })
        ));

        let (n2, _) = c2.recv_from(&mut rbuf).unwrap();
        let w2 = WireFrame::decode(&rbuf[..n2]).unwrap();
        assert!(matches!(
            w2.payload,
            Some(PacketPayload::Welcome {
                role: PeerRole::Client,
                ..
            })
        ));
    }
}
