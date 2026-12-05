use crate::types::*;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryChannel {
    /// Latest-state updates (30Hz player/entity transforms, cutscene ticks): drop stale out-of-order packets.
    UnreliableSequenced = 0,
    /// Story state, markers, voicelines, barriers, combat hits: guaranteed in-order delivery.
    ReliableOrdered = 1,
    /// Handshake, clock pings, heartbeats, disconnects.
    Control = 2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PacketPayload {
    // --- Control & Clock Synchronization ---
    Hello {
        protocol_version: u16,
        player_name: String,
        platform: PlatformKind,
        password: String,
        save_meta: Option<SaveCheckpointMeta>,
    },
    Welcome {
        assigned_peer_id: PeerId,
        role: PeerRole,
        config: SessionConfig,
        master_time_us: MasterClockUs,
        peers: Vec<PeerSummary>,
        story_snapshot: StoryStateSnapshot,
        markers: MarkerSyncDelta,
    },
    Reject {
        reason: String,
    },
    Disconnect {
        peer_id: PeerId,
        reason: String,
    },
    PeerListUpdate {
        peers: Vec<PeerSummary>,
    },
    ClockPing {
        client_send_us: i64,
        seq: u32,
    },
    ClockPong {
        client_send_us: i64,
        server_recv_us: MasterClockUs,
        server_send_us: MasterClockUs,
        seq: u32,
    },
    ClientTelemetry {
        peer_id: PeerId,
        fps: u16,
        frame_time_ms: f32,
        drift_ms: i32,
        in_cutscene: bool,
        loading: bool,
        active_conv_line: Option<(u64, u32)>,
        active_scene_phase: Option<(u64, f32)>,
    },

    // --- Real-Time State ---
    PlayerStateUpdate(PlayerState),
    WorldEntityBatch {
        master_time_us: MasterClockUs,
        entities: Vec<WorldEntityState>,
        removed_net_ids: Vec<u64>,
    },
    CombatHit(CombatHitEvent),

    // --- Story, Mission, Markers & World Sync ---
    StoryState(StoryStateSnapshot),
    MarkerDelta(MarkerSyncDelta),
    RequestFullResync {
        peer_id: PeerId,
        reason: String,
    },

    // --- Voicelines, Scripted Conversations & Ride-Along Lockstep ---
    ConversationEvent(ConversationSyncEvent),
    AmbientSpeech(AmbientSpeechEvent),
    DialogueLineAck {
        peer_id: PeerId,
        conversation_id: u64,
        line_index: u32,
        local_elapsed_ms: u32,
    },
    RideAlongUpdate(RideAlongState),

    // --- Cutscenes & AnimScenes ---
    CutsceneTick(CutsceneSyncTick),
    CutscenePhaseReport {
        peer_id: PeerId,
        scene_instance_id: u64,
        phase: f32,
        time_sec: f32,
        paused: bool,
    },

    // --- Distributed Sync Barriers ---
    BarrierAnnounce(BarrierEvent),
    BarrierReady {
        peer_id: PeerId,
        barrier_id: u64,
    },
    BarrierRelease {
        barrier_id: u64,
        release_at_us: MasterClockUs,
    },

    // --- Chat / Posse Callouts ---
    ChatMessage {
        sender_id: PeerId,
        sender_name: String,
        text: String,
    },
    TeleportToPeerRequest {
        requester_id: PeerId,
        target_id: PeerId,
    },
    TeleportCommand {
        pos: Vec3,
        heading: f32,
        reason: String,
    },
}

impl PacketPayload {
    pub fn channel(&self) -> DeliveryChannel {
        match self {
            PacketPayload::PlayerStateUpdate(_)
            | PacketPayload::WorldEntityBatch { .. }
            | PacketPayload::CutsceneTick(_)
            | PacketPayload::CutscenePhaseReport { .. }
            | PacketPayload::RideAlongUpdate(_)
            | PacketPayload::ClientTelemetry { .. } => DeliveryChannel::UnreliableSequenced,

            PacketPayload::Hello { .. }
            | PacketPayload::Welcome { .. }
            | PacketPayload::Reject { .. }
            | PacketPayload::Disconnect { .. }
            | PacketPayload::ClockPing { .. }
            | PacketPayload::ClockPong { .. } => DeliveryChannel::Control,

            _ => DeliveryChannel::ReliableOrdered,
        }
    }
}

/// Wire frame header (20 bytes before payload):
/// - magic: [u8; 4] ("RDCP")
/// - version: u16 (LE)
/// - channel: u8
/// - flags: u8 (bit 0 = ack-only heartbeat)
/// - seq: u32 (LE)
/// - ack: u32 (LE)
/// - ack_bits: u32 (LE)
/// - crc32: u32 (LE) covering header[0..20] + payload
pub const FRAME_HEADER_LEN: usize = 24;
pub const FLAG_ACK_ONLY: u8 = 0x01;

#[derive(Debug, Clone)]
pub struct WireFrame {
    pub version: u16,
    pub channel: DeliveryChannel,
    pub flags: u8,
    pub seq: u32,
    pub ack: u32,
    pub ack_bits: u32,
    pub payload: Option<PacketPayload>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    TooShort,
    InvalidMagic,
    UnsupportedVersion(u16),
    ChecksumMismatch { expected: u32, actual: u32 },
    InvalidChannel(u8),
    Serialize(String),
    Deserialize(String),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "packet frame shorter than header"),
            Self::InvalidMagic => write!(f, "invalid RedCoop packet magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported protocol version {v}"),
            Self::ChecksumMismatch { expected, actual } => {
                write!(f, "CRC32 mismatch (expected {expected:#010x}, got {actual:#010x})")
            }
            Self::InvalidChannel(c) => write!(f, "invalid channel id {c}"),
            Self::Serialize(e) => write!(f, "serialization error: {e}"),
            Self::Deserialize(e) => write!(f, "deserialization error: {e}"),
        }
    }
}

impl std::error::Error for CodecError {}

impl WireFrame {
    pub fn encode(&self) -> Result<Vec<u8>, CodecError> {
        let body = match &self.payload {
            Some(p) => serde_json::to_vec(p).map_err(|e| CodecError::Serialize(e.to_string()))?,
            None => Vec::new(),
        };

        let mut buf = Vec::with_capacity(FRAME_HEADER_LEN + body.len());
        buf.extend_from_slice(&PROTOCOL_MAGIC);
        buf.extend_from_slice(&self.version.to_le_bytes());
        buf.push(self.channel as u8);
        buf.push(self.flags);
        buf.extend_from_slice(&self.seq.to_le_bytes());
        buf.extend_from_slice(&self.ack.to_le_bytes());
        buf.extend_from_slice(&self.ack_bits.to_le_bytes());
        // Placeholder for CRC32
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&body);

        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&buf[0..20]);
        hasher.update(&buf[FRAME_HEADER_LEN..]);
        let crc = hasher.finalize();
        buf[20..24].copy_from_slice(&crc.to_le_bytes());
        Ok(buf)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, CodecError> {
        if bytes.len() < FRAME_HEADER_LEN {
            return Err(CodecError::TooShort);
        }
        if bytes[0..4] != PROTOCOL_MAGIC {
            return Err(CodecError::InvalidMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != PROTOCOL_VERSION {
            return Err(CodecError::UnsupportedVersion(version));
        }
        let channel = match bytes[6] {
            0 => DeliveryChannel::UnreliableSequenced,
            1 => DeliveryChannel::ReliableOrdered,
            2 => DeliveryChannel::Control,
            other => return Err(CodecError::InvalidChannel(other)),
        };
        let flags = bytes[7];
        let seq = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let ack = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let ack_bits = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let expected_crc = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);

        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&bytes[0..20]);
        hasher.update(&bytes[FRAME_HEADER_LEN..]);
        let actual_crc = hasher.finalize();
        if actual_crc != expected_crc {
            return Err(CodecError::ChecksumMismatch {
                expected: expected_crc,
                actual: actual_crc,
            });
        }

        let payload = if (flags & FLAG_ACK_ONLY) != 0 || bytes.len() == FRAME_HEADER_LEN {
            None
        } else {
            let p = serde_json::from_slice(&bytes[FRAME_HEADER_LEN..])
                .map_err(|e| CodecError::Deserialize(e.to_string()))?;
            Some(p)
        };

        Ok(Self {
            version,
            channel,
            flags,
            seq,
            ack,
            ack_bits,
            payload,
        })
    }
}

/// LAN discovery broadcast beacon so friends on the same Wi-Fi/Tailscale/ZeroTier see sessions automatically.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanBeacon {
    pub protocol_version: u16,
    pub session_name: String,
    pub host_name: String,
    pub game_port: u16,
    pub player_count: u8,
    pub max_players: u8,
    pub in_mission: bool,
    pub chapter_id: u8,
}
