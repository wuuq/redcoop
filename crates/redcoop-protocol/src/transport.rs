use crate::packet::{DeliveryChannel, FLAG_ACK_ONLY, PacketPayload, WireFrame};
use crate::types::PROTOCOL_VERSION;
use std::collections::{BTreeMap, VecDeque};

/// Lightweight reliable-ordered + unreliable-sequenced UDP framing layer.
/// Guarantees that story updates, voicelines, markers, and sync barriers arrive in-order
/// even across lossy Wi-Fi or WAN links, while real-time 30Hz movement stays low-latency.
#[derive(Debug)]
pub struct ReliableLink {
    next_reliable_seq: u32,
    next_unreliable_seq: u32,
    /// Highest contiguous reliable sequence received from remote.
    remote_reliable_expected: u32,
    /// Out-of-order reliable packets buffered until gap fills.
    reorder_buf: BTreeMap<u32, PacketPayload>,
    /// Recent received reliable sequence bitmask relative to `remote_highest_seq`.
    remote_highest_seq: u32,
    remote_ack_bits: u32,
    has_received_reliable: bool,
    /// Highest unreliable sequence accepted (drop older).
    remote_unreliable_highest: u32,
    has_received_unreliable: bool,
    /// Unacknowledged reliable outbound frames for retransmission.
    in_flight: BTreeMap<u32, InFlightPacket>,
    /// Delivered ordered payloads ready for application consumption.
    inbox: VecDeque<PacketPayload>,
    retransmit_interval_us: i64,
}

#[derive(Debug, Clone)]
struct InFlightPacket {
    frame: WireFrame,
    last_sent_us: i64,
    attempts: u32,
}

impl Default for ReliableLink {
    fn default() -> Self {
        Self::new(120_000) // 120ms default retransmit timer
    }
}

impl ReliableLink {
    pub fn new(retransmit_interval_us: i64) -> Self {
        Self {
            next_reliable_seq: 1,
            next_unreliable_seq: 1,
            remote_reliable_expected: 1,
            reorder_buf: BTreeMap::new(),
            remote_highest_seq: 0,
            remote_ack_bits: 0,
            has_received_reliable: false,
            remote_unreliable_highest: 0,
            has_received_unreliable: false,
            in_flight: BTreeMap::new(),
            inbox: VecDeque::new(),
            retransmit_interval_us,
        }
    }

    pub fn set_retransmit_interval_us(&mut self, us: i64) {
        self.retransmit_interval_us = us.clamp(40_000, 1_000_000);
    }

    pub fn pending_unacked_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Wrap an outgoing payload into a sequenced `WireFrame`.
    pub fn build_frame(&mut self, payload: PacketPayload, now_us: i64) -> WireFrame {
        let channel = payload.channel();
        let seq = match channel {
            DeliveryChannel::ReliableOrdered => {
                let s = self.next_reliable_seq;
                self.next_reliable_seq = self.next_reliable_seq.wrapping_add(1).max(1);
                s
            }
            DeliveryChannel::UnreliableSequenced | DeliveryChannel::Control => {
                let s = self.next_unreliable_seq;
                self.next_unreliable_seq = self.next_unreliable_seq.wrapping_add(1).max(1);
                s
            }
        };

        let frame = WireFrame {
            version: PROTOCOL_VERSION,
            channel,
            flags: 0,
            seq,
            ack: self.remote_highest_seq,
            ack_bits: self.remote_ack_bits,
            payload: Some(payload),
        };

        if channel == DeliveryChannel::ReliableOrdered {
            self.in_flight.insert(
                seq,
                InFlightPacket {
                    frame: frame.clone(),
                    last_sent_us: now_us,
                    attempts: 1,
                },
            );
        }

        frame
    }

    /// Build a lightweight ACK-only frame to acknowledge received reliable packets promptly.
    pub fn build_ack_frame(&self) -> WireFrame {
        WireFrame {
            version: PROTOCOL_VERSION,
            channel: DeliveryChannel::Control,
            flags: FLAG_ACK_ONLY,
            seq: 0,
            ack: self.remote_highest_seq,
            ack_bits: self.remote_ack_bits,
            payload: None,
        }
    }

    /// Process an incoming decoded `WireFrame`. Returns `true` if a prompt ACK should be sent.
    pub fn on_receive(&mut self, frame: WireFrame) -> bool {
        // 1. Process remote acknowledgments for our outbound reliable frames
        self.process_acks(frame.ack, frame.ack_bits);

        let Some(payload) = frame.payload else {
            return false;
        };

        match frame.channel {
            DeliveryChannel::Control => {
                self.inbox.push_back(payload);
                false
            }
            DeliveryChannel::UnreliableSequenced => {
                if !self.has_received_unreliable || seq_gt(frame.seq, self.remote_unreliable_highest) {
                    self.has_received_unreliable = true;
                    self.remote_unreliable_highest = frame.seq;
                    self.inbox.push_back(payload);
                }
                false
            }
            DeliveryChannel::ReliableOrdered => {
                self.record_reliable_recv(frame.seq);
                if frame.seq == self.remote_reliable_expected {
                    self.inbox.push_back(payload);
                    self.remote_reliable_expected = self.remote_reliable_expected.wrapping_add(1).max(1);
                    while let Some(next_payload) = self.reorder_buf.remove(&self.remote_reliable_expected) {
                        self.inbox.push_back(next_payload);
                        self.remote_reliable_expected = self.remote_reliable_expected.wrapping_add(1).max(1);
                    }
                } else if seq_gt(frame.seq, self.remote_reliable_expected) {
                    self.reorder_buf.entry(frame.seq).or_insert(payload);
                }
                true
            }
        }
    }

    pub fn pop_received(&mut self) -> Option<PacketPayload> {
        self.inbox.pop_front()
    }

    /// Collect any reliable frames whose retransmit timer has expired.
    pub fn collect_retransmits(&mut self, now_us: i64) -> Vec<WireFrame> {
        let mut out = Vec::new();
        for pkt in self.in_flight.values_mut() {
            if now_us - pkt.last_sent_us >= self.retransmit_interval_us {
                pkt.last_sent_us = now_us;
                pkt.attempts = pkt.attempts.saturating_add(1);
                let mut f = pkt.frame.clone();
                f.ack = self.remote_highest_seq;
                f.ack_bits = self.remote_ack_bits;
                out.push(f);
            }
        }
        out
    }

    fn record_reliable_recv(&mut self, seq: u32) {
        if !self.has_received_reliable {
            self.has_received_reliable = true;
            self.remote_highest_seq = seq;
            self.remote_ack_bits = 0;
            return;
        }
        if seq == self.remote_highest_seq {
            return;
        }
        if seq_gt(seq, self.remote_highest_seq) {
            let diff = seq.wrapping_sub(self.remote_highest_seq);
            if diff <= 32 {
                self.remote_ack_bits = (self.remote_ack_bits << diff) | (1u32 << (diff - 1));
            } else {
                self.remote_ack_bits = 0;
            }
            self.remote_highest_seq = seq;
        } else {
            let diff = self.remote_highest_seq.wrapping_sub(seq);
            if diff >= 1 && diff <= 32 {
                self.remote_ack_bits |= 1u32 << (diff - 1);
            }
        }
    }

    fn process_acks(&mut self, ack: u32, ack_bits: u32) {
        if ack == 0 {
            return;
        }
        self.in_flight.remove(&ack);
        for bit in 0..32u32 {
            if (ack_bits & (1u32 << bit)) != 0 {
                let seq = ack.wrapping_sub(bit + 1);
                self.in_flight.remove(&seq);
            }
        }
    }
}

fn seq_gt(a: u32, b: u32) -> bool {
    let diff = a.wrapping_sub(b);
    diff != 0 && diff < (u32::MAX / 2)
}
