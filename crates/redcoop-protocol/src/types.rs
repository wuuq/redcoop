use serde::{Deserialize, Serialize};

pub const PROTOCOL_MAGIC: [u8; 4] = *b"RDCP";
pub const PROTOCOL_VERSION: u16 = 1;
pub const DEFAULT_PORT: u16 = 27777;
pub const LAN_DISCOVERY_PORT: u16 = 27778;
pub const MAX_PLAYERS: usize = 8;

/// Unique peer identifier assigned by the authoritative host/server.
pub type PeerId = u16;
/// Authoritative session clock in microseconds since session start.
pub type MasterClockUs = i64;
/// RAGE Jenkins one-at-a-time (JOAAT) 32-bit hash used by RDR2 models, scripts, blips, and weather.
pub type JoaatHash = u32;

/// Compute RAGE JOAAT hash (case-insensitive ASCII lowercase, standard Rockstar algorithm).
pub const fn joaat(s: &str) -> JoaatHash {
    let bytes = s.as_bytes();
    let mut hash: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let mut b = bytes[i];
        if b >= b'A' && b <= b'Z' {
            b += 32;
        }
        hash = hash.wrapping_add(b as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
        i += 1;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn distance_sq(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        dx * dx + dy * dy + dz * dz
    }

    pub fn distance(self, other: Self) -> f32 {
        self.distance_sq(other).sqrt()
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            z: self.z + (other.z - self.z) * t,
        }
    }

    pub fn add_scaled(self, vel: Self, dt: f32) -> Self {
        Self {
            x: self.x + vel.x * dt,
            y: self.y + vel.y * dt,
            z: self.z + vel.z * dt,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlatformKind {
    Windows,
    LinuxProton,
    LinuxNative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerRole {
    Host,
    Client,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionConfig {
    pub session_name: String,
    pub max_players: u8,
    pub tick_rate_hz: u16,
    /// Lead time added to scheduled voicelines/cutscene starts so all peers fire simultaneously.
    pub sync_lead_ms: u32,
    /// Maximum allowed drift before active PLL rate correction kicks in (ms).
    pub soft_drift_ms: u32,
    /// Hard drift threshold above which pause-barrier / seek triggers (ms).
    pub hard_drift_ms: u32,
    /// Whether to automatically pause ride-along dialogue if a peer falls behind.
    pub strict_dialogue_lockstep: bool,
    /// Whether cutscenes/animscenes require all peers to reach Ready before playback starts.
    pub strict_cutscene_barriers: bool,
    /// Extra grace window for Linux/Proton shader compilation stutters (ms).
    pub proton_stutter_grace_ms: u32,
    /// Target recommended FPS cap for optimal RAGE script timing parity.
    pub recommended_fps_cap: u16,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            session_name: "RedCoop Story Posse".to_string(),
            max_players: 4,
            tick_rate_hz: 30,
            sync_lead_ms: 140,
            soft_drift_ms: 35,
            hard_drift_ms: 220,
            strict_dialogue_lockstep: true,
            strict_cutscene_barriers: true,
            proton_stutter_grace_ms: 900,
            recommended_fps_cap: 60,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerSummary {
    pub id: PeerId,
    pub name: String,
    pub role: PeerRole,
    pub platform: PlatformKind,
    pub rtt_ms: u32,
    pub drift_ms: i32,
    pub in_cutscene: bool,
    pub loading: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct MountState {
    pub mounted: bool,
    pub mount_model_hash: JoaatHash,
    pub mount_pos: Vec3,
    pub mount_vel: Vec3,
    pub mount_heading: f32,
    pub mount_speed: f32,
    pub seat_index: i8,
    pub is_wagon: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct WeaponState {
    pub weapon_hash: JoaatHash,
    pub aiming: bool,
    pub firing: bool,
    pub reloading: bool,
    pub aim_target: Vec3,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnimState {
    pub dict_hash: JoaatHash,
    pub anim_hash: JoaatHash,
    pub phase: f32,
    pub flags: u32,
    pub crouching: bool,
    pub sprinting: bool,
    pub in_cover: bool,
    pub ragdoll: bool,
    pub dead: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerState {
    pub peer_id: PeerId,
    pub master_time_us: MasterClockUs,
    pub model_hash: JoaatHash,
    pub pos: Vec3,
    pub vel: Vec3,
    pub heading: f32,
    pub health: i32,
    pub max_health: i32,
    pub stamina: f32,
    pub mount: MountState,
    pub weapon: WeaponState,
    pub anim: AnimState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionScriptState {
    pub script_hash: JoaatHash,
    pub script_name: String,
    pub running: bool,
    pub stage_hash: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldEnvironment {
    pub clock_hour: u8,
    pub clock_minute: u8,
    pub clock_second: u8,
    pub clock_paused: bool,
    pub weather_hash: JoaatHash,
    pub next_weather_hash: JoaatHash,
    pub weather_transition: f32,
    pub time_scale: f32,
}

impl Default for WorldEnvironment {
    fn default() -> Self {
        Self {
            clock_hour: 8,
            clock_minute: 0,
            clock_second: 0,
            clock_paused: false,
            weather_hash: joaat("SUNNY"),
            next_weather_hash: joaat("SUNNY"),
            weather_transition: 0.0,
            time_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryStateSnapshot {
    pub revision: u64,
    pub master_time_us: MasterClockUs,
    pub in_mission: bool,
    pub active_mission_hash: JoaatHash,
    pub active_mission_name: String,
    pub objective_text: String,
    pub objective_hash: u64,
    pub chapter_id: u8,
    pub checkpoint_id: u32,
    pub scripts: Vec<MissionScriptState>,
    pub environment: WorldEnvironment,
    pub wanted_level: u8,
    pub bounty_cents: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarkerKind {
    MainStoryMission,
    StrangerMission,
    ObjectiveTarget,
    ObjectiveArea,
    Companion,
    PlayerPeer,
    Waypoint,
    Camp,
    ShopOrService,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapMarker {
    pub id: u64,
    pub kind: MarkerKind,
    pub sprite_hash: JoaatHash,
    pub modifier_hash: JoaatHash,
    pub blip_style_hash: JoaatHash,
    pub pos: Vec3,
    pub radius: f32,
    pub label: String,
    pub owner_peer: Option<PeerId>,
    pub flash: bool,
    pub route_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpsRoute {
    pub active: bool,
    pub color_hash: JoaatHash,
    pub waypoints: Vec<Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkerSyncDelta {
    pub revision: u64,
    pub full_replace: bool,
    pub upserted: Vec<MapMarker>,
    pub removed_ids: Vec<u64>,
    pub gps_route: Option<GpsRoute>,
}

/// Scripted story conversation state (e.g. ride-along mission dialogues, camp talks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConversationAction {
    Preload,
    Start { scheduled_start_us: MasterClockUs },
    AdvanceLine { line_index: u32, scheduled_us: MasterClockUs },
    PauseForSync { reason: String, line_index: u32 },
    ResumeFromSync { line_index: u32, resume_at_us: MasterClockUs },
    Stop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSyncEvent {
    pub conversation_id: u64,
    pub root_hash: JoaatHash,
    pub root_name: String,
    pub speaker_role_hash: JoaatHash,
    pub line_index: u32,
    pub action: ConversationAction,
    pub subtitle: Option<SubtitleLine>,
}

/// Localized/ambient ped speech line triggered via AUDIO::PLAY_PED_AMBIENT_SPEECH_NATIVE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmbientSpeechEvent {
    pub speech_id: u64,
    pub speaker_entity_net_id: u64,
    pub speaker_peer_id: Option<PeerId>,
    pub speaker_pos: Vec3,
    pub speech_name: String,
    pub voice_name: String,
    pub speech_param: String,
    pub speech_line: i32,
    /// Exact master clock timestamp when EVERY peer should invoke the native.
    pub scheduled_play_us: MasterClockUs,
    pub subtitle: Option<SubtitleLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleLine {
    pub speaker_name: String,
    pub text: String,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutsceneStage {
    Preparing,
    HeldAtBarrier,
    Playing,
    PausedForCatchup,
    Finished,
}

/// Authoritative tick for RDR2 ANIMSCENE & legacy cutscenes, driven at 20Hz while active.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CutsceneSyncTick {
    pub scene_instance_id: u64,
    pub scene_hash: JoaatHash,
    pub scene_name: String,
    pub playback_list: String,
    pub stage: CutsceneStage,
    pub phase: f32,
    pub time_sec: f32,
    pub duration_sec: f32,
    pub playback_rate: f32,
    pub master_time_us: MasterClockUs,
    pub origin: Vec3,
    pub heading: f32,
}

/// Dedicated pacing state for horseback/wagon ride-along dialogues.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RideAlongState {
    pub active: bool,
    pub convoy_id: u64,
    pub leader_net_id: u64,
    pub leader_pos: Vec3,
    pub leader_speed: f32,
    /// Normalized progress [0.0, 1.0] along the current ride-along dialogue segment.
    pub route_progress: f32,
    pub active_conversation_id: Option<u64>,
    pub current_dialogue_line: u32,
    pub line_elapsed_ms: u32,
    pub master_time_us: MasterClockUs,
    /// Target speed multiplier applied to trailing players/convoy to prevent trigger desync.
    pub recommended_time_scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BarrierKind {
    MissionStart,
    CutsceneEnter,
    CutsceneExit,
    RideAlongDialogueLine,
    CheckpointReload,
    ScreenFade,
    FastTravelOrSleep,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarrierEvent {
    pub barrier_id: u64,
    pub kind: BarrierKind,
    pub context_hash: u64,
    pub label: String,
    pub release_at_us: Option<MasterClockUs>,
    pub waiting_peers: Vec<PeerId>,
}

/// Synced mission NPC, gang companion, mount, wagon, or objective prop.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldEntityState {
    pub net_id: u64,
    pub model_hash: JoaatHash,
    pub role_tag: String,
    pub is_companion: bool,
    pub is_vehicle_or_mount: bool,
    pub pos: Vec3,
    pub vel: Vec3,
    pub heading: f32,
    pub health: i32,
    pub dead: bool,
    pub weapon_hash: JoaatHash,
    pub anim_dict_hash: JoaatHash,
    pub anim_name_hash: JoaatHash,
    pub anim_phase: f32,
    pub master_time_us: MasterClockUs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatHitEvent {
    pub attacker_peer: PeerId,
    pub target_net_id: u64,
    pub weapon_hash: JoaatHash,
    pub damage: i32,
    pub bone_id: i32,
    pub lethal: bool,
    pub master_time_us: MasterClockUs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveCheckpointMeta {
    pub slot_name: String,
    pub mission_hash: JoaatHash,
    pub chapter_id: u8,
    pub sha256_hex: String,
    pub byte_len: u64,
}
