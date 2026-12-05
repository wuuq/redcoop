use crate::config::ModConfig;
use crate::dialogue_sync::{GuestDialoguePlayer, HostDialogueMonitor};
use crate::natives::{self, Blip, Entity, Ped};
use crate::proton;
use crate::story_catalog::STORY_MISSIONS;
use crate::world_sync::{GuestMirrorWorld, HostWorldScanner};
use redcoop_protocol::*;
use redcoop_server::{RedCoopServer, ServerOptions};
use redcoop_sync::{
    DialogueDirective, DialogueSyncEngine, EntityInterpolator, MarkerReconciler,
    MasterClockEstimator, PllAction, StoryAction, StoryStateReconciler, TemporalPhaseLock,
    TransformSample,
};
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

struct RemotePeerVisual {
    peer_id: PeerId,
    ped_handle: Ped,
    mount_handle: Entity,
    blip_handle: Blip,
    model_hash: JoaatHash,
    mount_model_hash: JoaatHash,
    is_mounted: bool,
    mount_is_wagon: bool,
    interp: EntityInterpolator,
    mount_interp: EntityInterpolator,
    last_weapon: JoaatHash,
    aiming: bool,
    firing: bool,
    aim_target: Vec3,
    sprinting: bool,
    ragdoll: bool,
    last_move_task_us: i64,
    last_mount_task_us: i64,
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeHudStats {
    pub connected: bool,
    pub peer_id: PeerId,
    pub role: Option<PeerRole>,
    pub peer_count: usize,
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub sync_drift_ms: i32,
    pub active_mission: String,
    pub active_barrier: Option<String>,
    pub pll_status: String,
    pub last_subtitle: Option<String>,
}

pub struct RedCoopRuntime {
    config: ModConfig,
    config_path: PathBuf,
    local_server_stop: Option<Arc<AtomicBool>>,
    local_server_thread: Option<JoinHandle<()>>,
    host_port: u16,
    socket: Option<UdpSocket>,
    server_addr: Option<SocketAddr>,
    link: ReliableLink,
    clock: MasterClockEstimator,
    pll: TemporalPhaseLock,
    dialogue: DialogueSyncEngine,
    markers: MarkerReconciler,
    story: StoryStateReconciler,

    // Single-Authority Host World + Guest Mirror World + Live Dialogue/Fade Sync
    host_world: HostWorldScanner,
    guest_mirror: GuestMirrorWorld,
    host_dialogue: HostDialogueMonitor,
    guest_dialogue: GuestDialoguePlayer,

    epoch: Instant,
    connected: bool,
    my_peer_id: PeerId,
    my_role: PeerRole,
    session_config: SessionConfig,
    peers_summary: Vec<PeerSummary>,
    remote_visuals: HashMap<PeerId, RemotePeerVisual>,
    synced_blips: HashMap<u64, Blip>,

    active_anim_scene_handle: i32,
    active_mission_hash: JoaatHash,
    active_cutscene_tick: Option<CutsceneSyncTick>,
    active_ride_along: Option<RideAlongState>,
    held_barrier_id: Option<u64>,
    barrier_release_at_us: Option<MasterClockUs>,

    last_ping_us: i64,
    last_state_send_us: i64,
    last_world_scan_us: i64,
    last_story_scan_us: i64,
    last_guest_block_us: i64,
    ping_seq: u32,
    story_revision: u64,
    hud: RuntimeHudStats,
}

impl RedCoopRuntime {
    pub fn new(config: ModConfig) -> Self {
        let env = proton::detect_environment();
        proton::log_line(
            &config.log_file,
            &format!(
                "Initialized RedCoop Runtime on {:?} (wine={:?}, proton_grace={}ms)",
                env.platform, env.wine_version, config.proton_stutter_grace_ms
            ),
        );

        let session_config = SessionConfig {
            proton_stutter_grace_ms: config.proton_stutter_grace_ms,
            strict_dialogue_lockstep: config.strict_dialogue_lockstep,
            strict_cutscene_barriers: config.strict_cutscene_barriers,
            ..SessionConfig::default()
        };

        let mut rt = Self {
            pll: TemporalPhaseLock::new(session_config.soft_drift_ms, session_config.hard_drift_ms),
            config,
            config_path: PathBuf::from("RedCoop.toml"),
            local_server_stop: None,
            local_server_thread: None,
            host_port: DEFAULT_PORT,
            socket: None,
            server_addr: None,
            link: ReliableLink::default(),
            clock: MasterClockEstimator::new(),
            dialogue: DialogueSyncEngine::new(),
            markers: MarkerReconciler::new(),
            story: StoryStateReconciler::new(),
            host_world: HostWorldScanner::new(),
            guest_mirror: GuestMirrorWorld::new(),
            host_dialogue: HostDialogueMonitor::new(),
            guest_dialogue: GuestDialoguePlayer::new(),
            epoch: Instant::now(),
            connected: false,
            my_peer_id: 0,
            my_role: PeerRole::Client,
            session_config,
            peers_summary: Vec::new(),
            remote_visuals: HashMap::new(),
            synced_blips: HashMap::new(),
            active_anim_scene_handle: 0,
            active_mission_hash: 0,
            active_cutscene_tick: None,
            active_ride_along: None,
            held_barrier_id: None,
            barrier_release_at_us: None,
            last_ping_us: 0,
            last_state_send_us: 0,
            last_world_scan_us: 0,
            last_story_scan_us: 0,
            last_guest_block_us: 0,
            ping_seq: 0,
            story_revision: 0,
            hud: RuntimeHudStats::default(),
        };

        if rt.config.auto_connect {
            let _ = rt.connect();
        }
        rt
    }

    pub fn local_now_us(&self) -> i64 {
        self.epoch.elapsed().as_micros() as i64
    }

    pub fn hud_stats(&self) -> &RuntimeHudStats {
        &self.hud
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn config(&self) -> &ModConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut ModConfig {
        &mut self.config
    }

    pub fn peers(&self) -> &[PeerSummary] {
        &self.peers_summary
    }

    pub fn apply_config_live(&mut self) {
        self.session_config.strict_dialogue_lockstep = self.config.strict_dialogue_lockstep;
        self.session_config.strict_cutscene_barriers = self.config.strict_cutscene_barriers;
        self.session_config.proton_stutter_grace_ms = self.config.proton_stutter_grace_ms;
    }

    pub fn save_config(&self) {
        if let Err(e) = self.config.save_to(&self.config_path) {
            proton::log_line(&self.config.log_file, &format!("Failed to save RedCoop.toml: {e}"));
        }
    }

    pub fn is_hosting_local_server(&self) -> bool {
        self.local_server_stop.is_some()
    }

    pub fn host_port(&self) -> u16 {
        self.host_port
    }

    pub fn set_host_port(&mut self, port: u16) {
        self.host_port = port;
    }

    pub fn start_local_server_and_connect(&mut self) -> io::Result<SocketAddr> {
        if self.is_hosting_local_server() {
            self.stop_local_server();
        }
        let port = self.host_port;
        let bind_addr = format!("0.0.0.0:{port}");
        let srv_cfg = SessionConfig {
            strict_dialogue_lockstep: self.config.strict_dialogue_lockstep,
            strict_cutscene_barriers: self.config.strict_cutscene_barriers,
            proton_stutter_grace_ms: self.config.proton_stutter_grace_ms,
            ..SessionConfig::default()
        };
        let mut server = RedCoopServer::bind(ServerOptions {
            bind_addr,
            password: self.config.password.clone(),
            config: srv_cfg,
            enable_lan_beacon: true,
        })?;
        let bound_addr = server.local_addr()?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let log_file = self.config.log_file.clone();
        let handle = std::thread::spawn(move || {
            if let Err(e) = server.run_until(stop_bg) {
                proton::log_line(&log_file, &format!("Embedded host server stopped with error: {e}"));
            }
        });

        self.local_server_stop = Some(stop);
        self.local_server_thread = Some(handle);
        self.host_port = bound_addr.port();
        let local_target: SocketAddr = format!("127.0.0.1:{}", bound_addr.port())
            .parse()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("{e}")))?;
        let _ = self.connect_to_addr(local_target);
        proton::log_line(
            &self.config.log_file,
            &format!("Started embedded host server on UDP {bound_addr}"),
        );
        Ok(bound_addr)
    }

    pub fn stop_local_server(&mut self) {
        if let Some(stop) = self.local_server_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.local_server_thread.take() {
            let _ = handle.join();
        }
    }

    pub fn connect(&mut self) -> io::Result<()> {
        let normalized = crate::win_io::normalize_host_addr(&self.config.server_addr, DEFAULT_PORT);
        if normalized.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Server address is empty",
            ));
        }
        let addr = normalized
            .parse::<SocketAddr>()
            .or_else(|_| {
                normalized
                    .to_socket_addrs()?
                    .find(|a| a.is_ipv4())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!("Could not resolve host address: {normalized}"),
                        )
                    })
            })?;
        self.connect_to_addr(addr)
    }

    fn connect_to_addr(&mut self, addr: SocketAddr) -> io::Result<()> {
        let sock = UdpSocket::bind("0.0.0.0:0")?;
        sock.set_nonblocking(true)?;
        self.socket = Some(sock);
        self.server_addr = Some(addr);
        self.link = ReliableLink::default();
        self.clock = MasterClockEstimator::new();
        self.connected = false;

        let env = proton::detect_environment();
        let hello = PacketPayload::Hello {
            protocol_version: PROTOCOL_VERSION,
            player_name: self.config.player_name.clone(),
            platform: env.platform,
            password: self.config.password.clone(),
            save_meta: None,
        };
        let now_us = self.local_now_us();
        self.send_payload(hello, now_us);
        proton::log_line(&self.config.log_file, &format!("Connecting to {addr}..."));
        Ok(())
    }

    pub fn disconnect(&mut self, reason: &str) {
        if self.connected {
            let now_us = self.local_now_us();
            self.send_payload(
                PacketPayload::Disconnect {
                    peer_id: self.my_peer_id,
                    reason: reason.to_string(),
                },
                now_us,
            );
        }
        self.connected = false;
        self.socket = None;
        self.cleanup_visuals();
        self.guest_mirror.cleanup();
        self.guest_dialogue.stop();
        self.host_world.clear();
        if self.active_anim_scene_handle != 0 {
            natives::delete_anim_scene(self.active_anim_scene_handle);
            self.active_anim_scene_handle = 0;
        }
        natives::set_time_scale(1.0);
        self.hud.connected = false;
        proton::log_line(&self.config.log_file, &format!("Disconnected: {reason}"));
    }

    pub fn request_full_resync(&mut self, reason: &str) {
        if !self.connected {
            return;
        }
        let now_us = self.local_now_us();
        self.send_payload(
            PacketPayload::RequestFullResync {
                peer_id: self.my_peer_id,
                reason: reason.to_string(),
            },
            now_us,
        );
    }

    pub fn request_regroup_to_host(&mut self) {
        if !self.connected || self.my_role == PeerRole::Host {
            return;
        }
        if let Some(host) = self.peers_summary.iter().find(|p| p.role == PeerRole::Host) {
            let now_us = self.local_now_us();
            self.send_payload(
                PacketPayload::TeleportToPeerRequest {
                    requester_id: self.my_peer_id,
                    target_id: host.id,
                },
                now_us,
            );
        }
    }

    /// Called once per RDR2 game frame from ScriptHookRDR2's `ScriptMain` fiber.
    pub fn tick_frame(&mut self, dt_sec: f32) {
        let local_us = self.local_now_us();
        self.poll_network(local_us);

        if !self.connected {
            return;
        }

        let master_us = self.clock.local_to_master(local_us);

        // 1. Periodic NTP clock sync ping (every 500ms)
        if local_us - self.last_ping_us >= 500_000 {
            self.last_ping_us = local_us;
            self.ping_seq = self.ping_seq.wrapping_add(1);
            self.send_payload(
                PacketPayload::ClockPing {
                    client_send_us: local_us,
                    seq: self.ping_seq,
                },
                local_us,
            );
        }

        // 2. Retransmit reliable packets if needed
        let retx = self.link.collect_retransmits(local_us);
        for f in retx {
            self.send_frame(&f);
        }

        // 3. Release any scheduled barrier on exact master timestamp
        if let Some(rel_us) = self.barrier_release_at_us {
            if master_us >= rel_us {
                self.barrier_release_at_us = None;
                self.held_barrier_id = None;
                if self.active_anim_scene_handle != 0 {
                    natives::set_anim_scene_paused(self.active_anim_scene_handle, false);
                }
                self.guest_dialogue.set_paused(false);
                if natives::is_screen_faded_out() {
                    natives::do_screen_fade_in(500);
                }
                natives::set_game_paused(false);
                self.hud.active_barrier = None;
            }
        }

        // 4. Send local player transform, gait, mount, aiming & weapon state (30Hz)
        let state_interval_us =
            (1_000_000i64 / (self.session_config.tick_rate_hz.max(10) as i64)).max(16_000);
        if local_us - self.last_state_send_us >= state_interval_us {
            self.last_state_send_us = local_us;
            self.send_local_player_state(master_us, local_us);
        }

        // 5. Role-specific Host World vs Guest Mirror World loops
        if self.my_role == PeerRole::Host {
            // Host scans nearby mission NPCs, companions, enemies, mounts, wagons & entity blips (15Hz)
            if local_us - self.last_world_scan_us >= 66_000 {
                self.last_world_scan_us = local_us;
                self.host_scan_world_and_markers(master_us, local_us);
            }
            // Host scans story clock, weather, mission state & active ride-along conversations (4Hz)
            if local_us - self.last_story_scan_us >= 250_000 {
                self.last_story_scan_us = local_us;
                self.host_scan_story_and_dialogue(master_us, local_us);
            }
        } else {
            // Guest: suppress conflicting local story mission intro threads (every 1.5s)
            if local_us - self.last_guest_block_us >= 1_500_000 {
                self.last_guest_block_us = local_us;
                self.guest_suppress_conflicting_intros();
            }

            // Guest: update mirror NPCs/wagons & relay any gunfire hits to Host!
            let guest_ped = natives::player_ped_id();
            if natives::does_entity_exist(guest_ped) {
                let hits = self.guest_mirror.tick_and_collect_hits(
                    master_us,
                    local_us,
                    self.my_peer_id,
                    guest_ped,
                );
                for hit in hits {
                    self.send_payload(PacketPayload::CombatHit(hit), local_us);
                }
            }

            // Guest: advance preloaded story conversation player
            self.guest_dialogue.tick();
        }

        // 6. Execute scheduled ambient voicelines & scripted conversation directives
        for directive in self.dialogue.tick(master_us) {
            self.apply_dialogue_directive(directive);
        }

        // 7. Run Temporal Phase-Locked Loop (PLL) for cutscenes and ride-along dialogues
        self.apply_temporal_pll(master_us, dt_sec);

        // 8. Interpolate & animate all remote players and mounts smoothly
        self.update_remote_visuals(master_us, local_us);

        // 9. Update HUD diagnostics
        self.hud.connected = self.connected;
        self.hud.peer_id = self.my_peer_id;
        self.hud.role = Some(self.my_role);
        self.hud.peer_count = self.peers_summary.len();
        self.hud.rtt_ms = self.clock.rtt_ms();
        self.hud.jitter_ms = self.clock.jitter_ms();
        self.hud.sync_drift_ms = self.pll.last_drift_ms();
    }

    fn poll_network(&mut self, local_us: i64) {
        let mut buf = [0u8; 65535];
        let mut decoded = Vec::new();
        if let Some(sock) = &self.socket {
            loop {
                match sock.recv_from(&mut buf) {
                    Ok((len, _)) => {
                        if let Ok(frame) = WireFrame::decode(&buf[..len]) {
                            decoded.push(frame);
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
        }

        let mut need_ack = false;
        for frame in decoded {
            if self.link.on_receive(frame) {
                need_ack = true;
            }
        }
        if need_ack {
            let ack = self.link.build_ack_frame();
            self.send_frame(&ack);
        }

        while let Some(payload) = self.link.pop_received() {
            self.handle_incoming_payload(payload, local_us);
        }
    }

    fn handle_incoming_payload(&mut self, payload: PacketPayload, local_us: i64) {
        match payload {
            PacketPayload::Welcome {
                assigned_peer_id,
                role,
                config,
                master_time_us,
                peers,
                story_snapshot,
                markers,
            } => {
                self.connected = true;
                self.my_peer_id = assigned_peer_id;
                self.my_role = role;
                self.session_config = config.clone();
                self.pll = TemporalPhaseLock::new(config.soft_drift_ms, config.hard_drift_ms);
                self.clock.seed(local_us, master_time_us);
                self.peers_summary = peers;
                proton::log_line(
                    &self.config.log_file,
                    &format!("Joined session as Peer #{assigned_peer_id} ({role:?})"),
                );
                if role == PeerRole::Client {
                    self.apply_story_snapshot(story_snapshot);
                    self.apply_marker_delta(markers);
                }
            }
            PacketPayload::Reject { reason } => {
                proton::log_line(&self.config.log_file, &format!("Connection rejected: {reason}"));
                self.connected = false;
            }
            PacketPayload::ClockPong {
                client_send_us,
                server_recv_us,
                server_send_us,
                ..
            } => {
                self.clock
                    .record_pong(client_send_us, server_recv_us, server_send_us, local_us);
            }
            PacketPayload::PeerListUpdate { peers } => {
                self.peers_summary = peers;
            }
            PacketPayload::Disconnect { peer_id, .. } => {
                if let Some(vis) = self.remote_visuals.remove(&peer_id) {
                    natives::delete_entity(vis.ped_handle);
                    natives::delete_entity(vis.mount_handle);
                    natives::remove_blip(vis.blip_handle);
                }
            }
            PacketPayload::PlayerStateUpdate(state) => {
                self.on_remote_player_state(state);
            }
            PacketPayload::WorldEntityBatch {
                entities,
                removed_net_ids,
                ..
            } if self.my_role == PeerRole::Client => {
                self.guest_mirror.on_batch(entities, removed_net_ids);
            }
            PacketPayload::CombatHit(hit) if self.my_role == PeerRole::Host => {
                let host_ped = natives::player_ped_id();
                let _ = self.host_world.apply_guest_combat_hit(&hit, host_ped);
            }
            PacketPayload::StoryState(snap) if self.my_role == PeerRole::Client => {
                self.apply_story_snapshot(snap);
            }
            PacketPayload::MarkerDelta(delta)
                if self.my_role == PeerRole::Client && self.config.sync_markers =>
            {
                self.apply_marker_delta(delta);
            }
            PacketPayload::AmbientSpeech(ev) if self.config.sync_voicelines => {
                self.dialogue.enqueue_ambient_speech(ev);
            }
            PacketPayload::ConversationEvent(ev)
                if self.my_role == PeerRole::Client && self.config.sync_voicelines =>
            {
                let directives = self.dialogue.on_conversation_event(ev);
                for d in directives {
                    self.apply_dialogue_directive(d);
                }
            }
            PacketPayload::RideAlongUpdate(ride) if self.my_role == PeerRole::Client => {
                self.active_ride_along = if ride.active { Some(ride) } else { None };
            }
            PacketPayload::CutsceneTick(tick) => {
                if tick.stage == CutsceneStage::Finished {
                    self.active_cutscene_tick = None;
                    if self.my_role == PeerRole::Client && self.active_anim_scene_handle != 0 {
                        natives::delete_anim_scene(self.active_anim_scene_handle);
                        self.active_anim_scene_handle = 0;
                    }
                    self.pll.reset();
                    natives::set_time_scale(1.0);
                } else {
                    if self.my_role == PeerRole::Client {
                        self.ensure_guest_anim_scene(&tick);
                    }
                    self.active_cutscene_tick = Some(tick);
                }
            }
            PacketPayload::BarrierAnnounce(ev) => {
                self.held_barrier_id = Some(ev.barrier_id);
                self.hud.active_barrier = Some(ev.label.clone());
                if self.my_role == PeerRole::Client && ev.kind == BarrierKind::ScreenFade {
                    natives::do_screen_fade_out(350);
                }
                if self.session_config.strict_cutscene_barriers {
                    if self.active_anim_scene_handle != 0 {
                        natives::set_anim_scene_paused(self.active_anim_scene_handle, true);
                    }
                    if ev.kind == BarrierKind::RideAlongDialogueLine {
                        self.guest_dialogue.set_paused(true);
                    }
                }
                self.send_payload(
                    PacketPayload::BarrierReady {
                        peer_id: self.my_peer_id,
                        barrier_id: ev.barrier_id,
                    },
                    local_us,
                );
            }
            PacketPayload::BarrierRelease {
                barrier_id,
                release_at_us,
            } => {
                if self.held_barrier_id == Some(barrier_id) {
                    self.barrier_release_at_us = Some(release_at_us);
                }
            }
            PacketPayload::TeleportCommand { pos, heading, .. } => {
                let ped = natives::player_ped_id();
                if natives::does_entity_exist(ped) {
                    natives::set_entity_coords(ped, pos);
                    natives::set_entity_heading(ped, heading);
                }
            }
            _ => {}
        }
    }

    fn send_local_player_state(&mut self, master_us: MasterClockUs, local_us: i64) {
        let ped = natives::player_ped_id();
        if !natives::does_entity_exist(ped) {
            return;
        }
        let pos = natives::get_entity_coords(ped);
        let vel = natives::get_entity_velocity(ped);
        let heading = natives::get_entity_heading(ped);
        let health = natives::get_entity_health(ped);
        let max_health = natives::get_entity_max_health(ped).max(100);
        let model_hash = natives::get_entity_model(ped);
        let weapon_hash = natives::get_current_ped_weapon(ped);
        let aiming = natives::is_player_free_aiming();
        let firing = natives::is_ped_shooting(ped);
        let aim_target = if aiming || firing {
            compute_camera_aim_point()
        } else {
            Vec3::ZERO
        };

        let mut mount = MountState::default();
        if natives::is_ped_on_mount(ped) {
            let m = natives::get_mount(ped);
            if natives::does_entity_exist(m) {
                mount.mounted = true;
                mount.mount_model_hash = natives::get_entity_model(m);
                mount.mount_pos = natives::get_entity_coords(m);
                mount.mount_vel = natives::get_entity_velocity(m);
                mount.mount_heading = natives::get_entity_heading(m);
                mount.mount_speed = natives::get_entity_speed(m);
                mount.seat_index = -1;
            }
        } else if natives::is_ped_in_any_vehicle(ped) {
            let v = natives::get_vehicle_ped_is_in(ped);
            if natives::does_entity_exist(v) {
                mount.mounted = true;
                mount.is_wagon = true;
                mount.mount_model_hash = natives::get_entity_model(v);
                mount.mount_pos = natives::get_entity_coords(v);
                mount.mount_vel = natives::get_entity_velocity(v);
                mount.mount_heading = natives::get_entity_heading(v);
                mount.mount_speed = natives::get_entity_speed(v);
            }
        }

        let state = PlayerState {
            peer_id: self.my_peer_id,
            master_time_us: master_us,
            model_hash: if model_hash != 0 { model_hash } else { joaat("PLAYER_ZERO") },
            pos,
            vel,
            heading,
            health,
            max_health,
            stamina: 100.0,
            mount,
            weapon: WeaponState {
                weapon_hash,
                aiming,
                firing,
                reloading: false,
                aim_target,
            },
            anim: AnimState {
                sprinting: natives::is_ped_sprinting(ped),
                ragdoll: natives::is_ped_ragdoll(ped),
                dead: natives::is_entity_dead(ped),
                ..AnimState::default()
            },
        };
        self.send_payload(PacketPayload::PlayerStateUpdate(state), local_us);
    }

    fn host_scan_world_and_markers(&mut self, master_us: MasterClockUs, local_us: i64) {
        let host_ped = natives::player_ped_id();
        if !natives::does_entity_exist(host_ped) {
            return;
        }
        let host_pos = natives::get_entity_coords(host_ped);

        let mut excluded: HashSet<Entity> = HashSet::new();
        for vis in self.remote_visuals.values() {
            if vis.ped_handle != 0 {
                excluded.insert(vis.ped_handle);
            }
            if vis.mount_handle != 0 {
                excluded.insert(vis.mount_handle);
            }
        }

        let (entities, removed_net_ids, mut scanned_markers) =
            self.host_world.scan(host_ped, host_pos, &excluded, master_us);

        if !entities.is_empty() || !removed_net_ids.is_empty() {
            self.send_payload(
                PacketPayload::WorldEntityBatch {
                    master_time_us: master_us,
                    entities,
                    removed_net_ids,
                },
                local_us,
            );
        }

        // Sync Host's waypoint + GPS multi-route + all active mission entity blips!
        if self.config.sync_markers {
            let mut route = None;
            if natives::is_waypoint_active() {
                let wp = natives::get_waypoint_coords();
                scanned_markers.push(MapMarker {
                    id: 1,
                    kind: MarkerKind::Waypoint,
                    sprite_hash: joaat("BLIP_WAYPOINT"),
                    modifier_hash: 0,
                    blip_style_hash: joaat("BLIP_STYLE_WAYPOINT"),
                    pos: wp,
                    radius: 0.0,
                    label: "Posse Waypoint".into(),
                    owner_peer: Some(self.my_peer_id),
                    flash: false,
                    route_enabled: true,
                });
                route = Some(GpsRoute {
                    active: true,
                    color_hash: joaat("COLOR_YELLOW"),
                    waypoints: vec![wp],
                });
            }
            if let Some(delta) = self.markers.diff_from_scan(scanned_markers, route) {
                self.send_payload(PacketPayload::MarkerDelta(delta), local_us);
            }
        }
    }

    fn host_scan_story_and_dialogue(&mut self, master_us: MasterClockUs, local_us: i64) {
        let mut scripts = Vec::new();
        let mut active_mission_hash = 0;
        let mut active_mission_name = String::new();
        let mut chapter_id = 1;

        for m in STORY_MISSIONS {
            let running = natives::get_running_script_threads(m.hash) > 0;
            if running {
                active_mission_hash = m.hash;
                active_mission_name = m.display_title.to_string();
                chapter_id = m.chapter;
            }
            scripts.push(MissionScriptState {
                script_hash: m.hash,
                script_name: m.script_name.to_string(),
                running,
                stage_hash: 0,
            });
        }

        self.active_mission_hash = active_mission_hash;
        let (clock_hour, clock_minute, clock_second) = natives::get_clock_hms();
        let weather_hash = natives::get_prev_weather_type();
        let in_mission = natives::get_mission_flag() || active_mission_hash != 0;

        self.story_revision += 1;
        let snap = StoryStateSnapshot {
            revision: self.story_revision,
            master_time_us: master_us,
            in_mission,
            active_mission_hash,
            active_mission_name: active_mission_name.clone(),
            objective_text: active_mission_name.clone(),
            objective_hash: active_mission_hash as u64,
            chapter_id,
            checkpoint_id: 0,
            scripts,
            environment: WorldEnvironment {
                clock_hour,
                clock_minute,
                clock_second,
                clock_paused: false,
                weather_hash,
                next_weather_hash: weather_hash,
                weather_transition: 0.0,
                time_scale: 1.0,
            },
            wanted_level: 0,
            bounty_cents: 0,
        };
        self.hud.active_mission = active_mission_name;
        self.send_payload(PacketPayload::StoryState(snap), local_us);

        // Monitor live story mission dialogues, ride-along lines & screen fades
        if self.config.sync_voicelines {
            let host_ped = natives::player_ped_id();
            let payloads = self
                .host_dialogue
                .tick(active_mission_hash, host_ped, master_us);
            for p in payloads {
                self.send_payload(p, local_us);
            }
        }
    }

    /// Suppress Guest's own story mission intro scripts so Guests never spawn duplicate
    /// mission NPCs on top of the Host's shared story mission.
    fn guest_suppress_conflicting_intros(&self) {
        for m in STORY_MISSIONS {
            if m.intro_hash != 0 && natives::get_running_script_threads(m.intro_hash) > 0 {
                natives::request_thread_exit_for_all(m.intro_hash);
            }
        }
    }

    fn apply_story_snapshot(&mut self, snap: StoryStateSnapshot) {
        // Under the Host-Owned World model, Guests sync clock, weather, time scale & mission banner
        // WITHOUT launching duplicate copies of the Host's story mission scripts!
        let (h, m, s) = natives::get_clock_hms();
        let local_env = WorldEnvironment {
            clock_hour: h,
            clock_minute: m,
            clock_second: s,
            clock_paused: false,
            weather_hash: natives::get_prev_weather_type(),
            next_weather_hash: natives::get_prev_weather_type(),
            weather_transition: 0.0,
            time_scale: 1.0,
        };
        let local_flag = natives::get_mission_flag();

        self.active_mission_hash = snap.active_mission_hash;
        self.hud.active_mission = snap.active_mission_name.clone();
        let actions = self.story.reconcile(snap, &[], &local_env, local_flag);
        for action in actions {
            match action {
                StoryAction::SyncClock { hour, minute, second, .. } => {
                    natives::set_clock_time(hour, minute, second);
                }
                StoryAction::SyncWeather {
                    weather_hash,
                    transition,
                    ..
                } => {
                    if weather_hash != 0 {
                        natives::set_weather_type(weather_hash, transition > 0.01, transition.max(2.0));
                    }
                }
                StoryAction::SyncTimeScale(scale) => {
                    natives::set_time_scale(scale);
                }
                _ => {}
            }
        }
    }

    fn apply_marker_delta(&mut self, delta: MarkerSyncDelta) {
        let (upserted, removed, gps_route) = self.markers.apply_delta(delta);
        for id in removed {
            if let Some(blip) = self.synced_blips.remove(&id) {
                natives::remove_blip(blip);
            }
        }
        for m in upserted {
            if let Some(old) = self.synced_blips.remove(&m.id) {
                natives::remove_blip(old);
            }
            let style = if m.blip_style_hash != 0 {
                m.blip_style_hash
            } else {
                joaat("BLIP_STYLE_WAYPOINT")
            };
            let blip = natives::blip_add_for_coords(style, m.pos);
            if blip != 0 {
                if m.sprite_hash != 0 {
                    natives::set_blip_sprite(blip, m.sprite_hash);
                }
                if !m.label.is_empty() {
                    natives::set_blip_name(blip, &m.label);
                }
                self.synced_blips.insert(m.id, blip);
            }
        }
        if let Some(route) = gps_route {
            if route.active {
                natives::set_gps_route(route.color_hash, &route.waypoints);
            } else {
                natives::set_gps_route(0, &[]);
            }
        }
    }

    fn host_standin_ped(&self) -> Ped {
        self.peers_summary
            .iter()
            .find(|p| p.role == PeerRole::Host)
            .and_then(|h| self.remote_visuals.get(&h.id).map(|v| v.ped_handle))
            .unwrap_or(0)
    }

    fn companion_mirror_peds(&self) -> Vec<(Ped, JoaatHash)> {
        self.guest_mirror
            .mirror_handles()
            .into_iter()
            .filter_map(|(_, h, is_comp, model_hash)| {
                if is_comp {
                    Some((h, model_hash))
                } else {
                    None
                }
            })
            .collect()
    }

    fn apply_dialogue_directive(&mut self, directive: DialogueDirective) {
        match directive {
            DialogueDirective::PlayAmbientSpeech(ev) => {
                let target_ped = ev
                    .speaker_peer_id
                    .and_then(|pid| self.remote_visuals.get(&pid).map(|v| v.ped_handle))
                    .unwrap_or_else(natives::player_ped_id);
                if natives::does_entity_exist(target_ped) {
                    natives::play_ped_ambient_speech(
                        target_ped,
                        &ev.speech_name,
                        &ev.voice_name,
                        &ev.speech_param,
                        ev.speech_line,
                    );
                }
            }
            DialogueDirective::PreloadConversation { root_name, .. }
            | DialogueDirective::StartConversationNow { root_name, .. } => {
                let host_ped = self.host_standin_ped();
                let companions = self.companion_mirror_peds();
                self.guest_dialogue
                    .start_or_sync(&root_name, 0, host_ped, &companions);
            }
            DialogueDirective::AdvanceConversationLine { line_index, .. } => {
                let root = self.guest_dialogue.active_root().to_string();
                if !root.is_empty() {
                    let host_ped = self.host_standin_ped();
                    let companions = self.companion_mirror_peds();
                    self.guest_dialogue
                        .start_or_sync(&root, line_index, host_ped, &companions);
                }
            }
            DialogueDirective::PauseConversation { reason, .. } => {
                self.guest_dialogue.set_paused(true);
                self.hud.pll_status = format!("HOLDING DIALOGUE ({reason})");
            }
            DialogueDirective::ResumeConversation { .. } => {
                self.guest_dialogue.set_paused(false);
                self.hud.pll_status = "LOCKED".into();
            }
            DialogueDirective::StopConversation { .. } => {
                self.guest_dialogue.stop();
            }
            DialogueDirective::ShowSubtitle(sub) => {
                self.hud.last_subtitle = Some(format!("{}: {}", sub.speaker_name, sub.text));
            }
        }
    }

    fn ensure_guest_anim_scene(&mut self, tick: &CutsceneSyncTick) {
        if tick.scene_name.is_empty() {
            return;
        }
        if self.active_anim_scene_handle == 0 || !natives::does_anim_scene_exist(self.active_anim_scene_handle) {
            let scene = natives::create_anim_scene(&tick.scene_name, &tick.playback_list);
            if scene != 0 {
                natives::set_anim_scene_origin(scene, tick.origin, tick.heading);
                let host_ped = self.host_standin_ped();
                if natives::does_entity_exist(host_ped) {
                    natives::set_anim_scene_entity(scene, "ARTHUR", host_ped);
                    natives::set_anim_scene_entity(scene, "JOHN", host_ped);
                }
                natives::load_anim_scene(scene);
                self.active_anim_scene_handle = scene;
            }
        } else if natives::is_anim_scene_loaded(self.active_anim_scene_handle)
            && !natives::is_anim_scene_running(self.active_anim_scene_handle)
        {
            natives::start_anim_scene(self.active_anim_scene_handle);
        }
    }

    fn apply_temporal_pll(&mut self, master_us: MasterClockUs, dt_sec: f32) {
        if let Some(tick) = self.active_cutscene_tick.clone() {
            if self.active_anim_scene_handle != 0
                && natives::is_anim_scene_running(self.active_anim_scene_handle)
            {
                let local_phase = natives::get_anim_scene_phase(self.active_anim_scene_handle);
                let local_time = natives::get_anim_scene_time(self.active_anim_scene_handle);
                match self
                    .pll
                    .evaluate_cutscene(&tick, local_phase, local_time, master_us, dt_sec)
                {
                    PllAction::Nominal => {
                        natives::set_anim_scene_paused(self.active_anim_scene_handle, false);
                        natives::set_anim_scene_rate(self.active_anim_scene_handle, 1.0);
                        natives::set_time_scale(1.0);
                        self.hud.pll_status = "CUTSCENE LOCKED".into();
                    }
                    PllAction::AdjustRate {
                        anim_scene_rate,
                        world_time_scale,
                        drift_ms,
                    } => {
                        natives::set_anim_scene_paused(self.active_anim_scene_handle, false);
                        natives::set_anim_scene_rate(self.active_anim_scene_handle, anim_scene_rate);
                        natives::set_time_scale(world_time_scale);
                        self.hud.pll_status = format!("PLL {anim_scene_rate:.3}x ({drift_ms:+}ms)");
                    }
                    PllAction::PauseUntilAligned { drift_ms, .. } => {
                        natives::set_anim_scene_paused(self.active_anim_scene_handle, true);
                        self.hud.pll_status = format!("WAITING FOR PEERS ({drift_ms:+}ms)");
                    }
                    PllAction::HardSeek { drift_ms, .. } => {
                        natives::set_anim_scene_paused(self.active_anim_scene_handle, false);
                        if !tick.playback_list.is_empty() {
                            natives::set_anim_scene_play_list(
                                self.active_anim_scene_handle,
                                &tick.playback_list,
                                true,
                            );
                        }
                        natives::set_anim_scene_rate(self.active_anim_scene_handle, 1.35);
                        self.hud.pll_status = format!("CATCHING UP ({drift_ms:+}ms)");
                    }
                }
            }
            return;
        }

        if let Some(ride) = self.active_ride_along.clone() {
            let root = self.guest_dialogue.active_root();
            let local_line = natives::get_current_scripted_conversation_line(root).max(0) as u32;
            match self
                .pll
                .evaluate_ride_along(&ride, local_line, ride.line_elapsed_ms, master_us, dt_sec)
            {
                PllAction::Nominal => {
                    self.guest_dialogue.set_paused(false);
                    natives::set_time_scale(1.0);
                    self.hud.pll_status = "RIDE-ALONG LOCKED".into();
                }
                PllAction::AdjustRate {
                    world_time_scale,
                    drift_ms,
                    ..
                } => {
                    self.guest_dialogue.set_paused(false);
                    natives::set_time_scale(world_time_scale);
                    self.hud.pll_status = format!("RIDE PLL {world_time_scale:.3}x ({drift_ms:+}ms)");
                }
                PllAction::PauseUntilAligned { drift_ms, .. } => {
                    if self.session_config.strict_dialogue_lockstep {
                        self.guest_dialogue.set_paused(true);
                    }
                    self.hud.pll_status = format!("RIDE HOLD ({drift_ms:+}ms)");
                }
                PllAction::HardSeek { .. } => {}
            }
        }
    }

    fn on_remote_player_state(&mut self, state: PlayerState) {
        let entry = self
            .remote_visuals
            .entry(state.peer_id)
            .or_insert_with(|| RemotePeerVisual {
                peer_id: state.peer_id,
                ped_handle: 0,
                mount_handle: 0,
                blip_handle: 0,
                model_hash: state.model_hash,
                mount_model_hash: state.mount.mount_model_hash,
                is_mounted: state.mount.mounted,
                mount_is_wagon: state.mount.is_wagon,
                interp: EntityInterpolator::default(),
                mount_interp: EntityInterpolator::default(),
                last_weapon: 0,
                aiming: false,
                firing: false,
                aim_target: Vec3::ZERO,
                sprinting: false,
                ragdoll: false,
                last_move_task_us: 0,
                last_mount_task_us: 0,
            });

        entry.aiming = state.weapon.aiming;
        entry.firing = state.weapon.firing;
        entry.aim_target = state.weapon.aim_target;
        entry.sprinting = state.anim.sprinting;
        entry.ragdoll = state.anim.ragdoll;
        entry.is_mounted = state.mount.mounted;
        if state.mount.mounted {
            if entry.mount_model_hash != state.mount.mount_model_hash
                || entry.mount_is_wagon != state.mount.is_wagon
            {
                if entry.mount_handle != 0 {
                    natives::delete_entity(entry.mount_handle);
                    entry.mount_handle = 0;
                }
            }
            entry.mount_model_hash = state.mount.mount_model_hash;
            entry.mount_is_wagon = state.mount.is_wagon;
            entry.mount_interp.push_sample(TransformSample {
                master_time_us: state.master_time_us,
                pos: state.mount.mount_pos,
                vel: state.mount.mount_vel,
                heading: state.mount.mount_heading,
            });
        } else if entry.mount_handle != 0 {
            // Peer dismounted -> clean up old mirror mount & clear saddle task
            if natives::does_entity_exist(entry.ped_handle) {
                natives::clear_ped_tasks(entry.ped_handle);
            }
            natives::delete_entity(entry.mount_handle);
            entry.mount_handle = 0;
            entry.mount_model_hash = 0;
        }

        entry.interp.push_sample(TransformSample {
            master_time_us: state.master_time_us,
            pos: state.pos,
            vel: state.vel,
            heading: state.heading,
        });

        if state.weapon.weapon_hash != 0 && state.weapon.weapon_hash != entry.last_weapon {
            entry.last_weapon = state.weapon.weapon_hash;
            if natives::does_entity_exist(entry.ped_handle) {
                natives::give_delayed_weapon(entry.ped_handle, state.weapon.weapon_hash, 120);
                natives::set_current_ped_weapon(entry.ped_handle, state.weapon.weapon_hash);
            }
        }
    }

    fn update_remote_visuals(&mut self, master_us: MasterClockUs, local_us: i64) {
        for vis in self.remote_visuals.values_mut() {
            let Some(tf) = vis.interp.sample_at(master_us) else {
                continue;
            };

            if !natives::does_entity_exist(vis.ped_handle) {
                let model = if vis.model_hash != 0 {
                    vis.model_hash
                } else {
                    joaat("PLAYER_ZERO")
                };
                natives::request_model(model);
                if natives::has_model_loaded(model) {
                    let ped = natives::create_ped_visible(model, tf.pos, tf.heading);
                    if ped != 0 {
                        natives::set_entity_invincible(ped, true);
                        natives::freeze_entity_position(ped, false);
                        vis.ped_handle = ped;
                        let blip = natives::blip_add_for_entity(joaat("BLIP_STYLE_FRIENDLY"), ped);
                        if blip != 0 {
                            natives::set_blip_sprite(blip, joaat("BLIP_AMBIENT_COMPANION"));
                            if let Some(summary) = self.peers_summary.iter().find(|p| p.id == vis.peer_id) {
                                natives::set_blip_name(blip, &summary.name);
                            }
                            vis.blip_handle = blip;
                        }
                    }
                }
            }

            if natives::does_entity_exist(vis.ped_handle) {
                let cur_pos = natives::get_entity_coords(vis.ped_handle);
                let drift = cur_pos.distance(tf.pos);
                let speed = (tf.vel.x * tf.vel.x + tf.vel.y * tf.vel.y).sqrt();
                let riding_synced_mount = vis.is_mounted
                    && !vis.mount_is_wagon
                    && natives::does_entity_exist(vis.mount_handle);

                if vis.ragdoll {
                    natives::set_ped_to_ragdoll(vis.ped_handle, 800);
                } else if vis.firing && vis.aim_target.distance_sq(Vec3::ZERO) > 1.0 {
                    if local_us - vis.last_move_task_us >= 140_000 {
                        vis.last_move_task_us = local_us;
                        natives::task_shoot_at_coord(vis.ped_handle, vis.aim_target, 220);
                    }
                } else if vis.aiming && vis.aim_target.distance_sq(Vec3::ZERO) > 1.0 {
                    if local_us - vis.last_move_task_us >= 180_000 {
                        vis.last_move_task_us = local_us;
                        natives::task_aim_gun_at_coord(vis.ped_handle, vis.aim_target, 300);
                    }
                } else if riding_synced_mount {
                    // Rider stays seated on their synced horse; ensure seated if detached
                    if !natives::is_ped_on_mount(vis.ped_handle) {
                        natives::set_ped_onto_mount(vis.ped_handle, vis.mount_handle, -1);
                    }
                } else if tf.snapped || drift > 4.5 {
                    natives::clear_ped_tasks(vis.ped_handle);
                    natives::set_entity_coords(vis.ped_handle, tf.pos);
                    natives::set_entity_heading(vis.ped_handle, tf.heading);
                } else if speed > 0.35 && local_us - vis.last_move_task_us >= 200_000 {
                    vis.last_move_task_us = local_us;
                    let move_ratio = if vis.sprinting {
                        3.0
                    } else {
                        (speed / 2.0).clamp(1.0, 2.5)
                    };
                    let lead = tf.pos.add_scaled(tf.vel, 0.35);
                    natives::task_go_to_coord(vis.ped_handle, lead, move_ratio);
                } else if drift > 0.35 {
                    let blended = cur_pos.lerp(tf.pos, 0.30);
                    natives::set_entity_coords(vis.ped_handle, blended);
                    natives::set_entity_heading(vis.ped_handle, tf.heading);
                }
            }

            if vis.is_mounted {
                if let Some(mtf) = vis.mount_interp.sample_at(master_us) {
                    if vis.mount_model_hash != 0 && !natives::does_entity_exist(vis.mount_handle) {
                        natives::request_model(vis.mount_model_hash);
                        if natives::has_model_loaded(vis.mount_model_hash) {
                            let mount = if vis.mount_is_wagon {
                                natives::create_vehicle(vis.mount_model_hash, mtf.pos, mtf.heading)
                            } else {
                                natives::create_ped_visible(vis.mount_model_hash, mtf.pos, mtf.heading)
                            };
                            if mount != 0 {
                                natives::set_entity_invincible(mount, true);
                                vis.mount_handle = mount;
                                if !vis.mount_is_wagon && natives::does_entity_exist(vis.ped_handle) {
                                    natives::set_ped_onto_mount(vis.ped_handle, mount, -1);
                                }
                            }
                        }
                    }
                    if natives::does_entity_exist(vis.mount_handle) {
                        let cur_mpos = natives::get_entity_coords(vis.mount_handle);
                        let mdrift = cur_mpos.distance(mtf.pos);
                        let mspeed = (mtf.vel.x * mtf.vel.x + mtf.vel.y * mtf.vel.y).sqrt();
                        if vis.mount_is_wagon || mtf.snapped || mdrift > 5.0 {
                            natives::set_entity_coords(vis.mount_handle, mtf.pos);
                            natives::set_entity_heading(vis.mount_handle, mtf.heading);
                            natives::set_entity_velocity(vis.mount_handle, mtf.vel);
                        } else if mspeed > 0.5 && local_us - vis.last_mount_task_us >= 220_000 {
                            vis.last_mount_task_us = local_us;
                            let lead = mtf.pos.add_scaled(mtf.vel, 0.4);
                            natives::task_go_to_coord(
                                vis.mount_handle,
                                lead,
                                (mspeed / 3.0).clamp(1.0, 3.0),
                            );
                        } else if mdrift > 0.4 {
                            natives::set_entity_coords(
                                vis.mount_handle,
                                cur_mpos.lerp(mtf.pos, 0.30),
                            );
                            natives::set_entity_heading(vis.mount_handle, mtf.heading);
                        }
                    }
                }
            }
        }
    }

    fn cleanup_visuals(&mut self) {
        for (_, vis) in self.remote_visuals.drain() {
            natives::delete_entity(vis.ped_handle);
            natives::delete_entity(vis.mount_handle);
            natives::remove_blip(vis.blip_handle);
        }
        for (_, blip) in self.synced_blips.drain() {
            natives::remove_blip(blip);
        }
    }

    fn send_payload(&mut self, payload: PacketPayload, local_us: i64) {
        let frame = self.link.build_frame(payload, local_us);
        self.send_frame(&frame);
    }

    fn send_frame(&self, frame: &WireFrame) {
        let (Some(sock), Some(addr)) = (&self.socket, self.server_addr) else {
            return;
        };
        if let Ok(bytes) = frame.encode() {
            let _ = sock.send_to(&bytes, addr);
        }
    }
}

fn compute_camera_aim_point() -> Vec3 {
    let origin = natives::get_gameplay_cam_coord();
    let rot = natives::get_gameplay_cam_rot();
    let pitch = rot.x.to_radians();
    let yaw = rot.z.to_radians();
    let dir = Vec3::new(
        -yaw.sin() * pitch.cos(),
        yaw.cos() * pitch.cos(),
        pitch.sin(),
    );
    origin.add_scaled(dir, 45.0)
}
