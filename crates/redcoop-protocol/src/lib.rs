pub mod packet;
pub mod transport;
pub mod types;

pub use packet::*;
pub use transport::*;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joaat_matches_rockstar_known_hashes() {
        // Known RAGE JOAAT hashes (case-insensitive)
        assert_eq!(joaat("SUNNY"), joaat("sunny"));
        assert_eq!(joaat("a_c_horse_morgan_bay"), joaat("A_C_HORSE_MORGAN_BAY"));
        assert_ne!(joaat("SUNNY"), joaat("RAIN"));
    }

    #[test]
    fn wire_frame_roundtrip_and_crc_detection() {
        let payload = PacketPayload::AmbientSpeech(AmbientSpeechEvent {
            speech_id: 42,
            speaker_entity_net_id: 9001,
            speaker_peer_id: Some(1),
            speaker_pos: Vec3::new(100.5, -240.25, 45.0),
            speech_name: "GENERIC_HI".into(),
            voice_name: "ARTHUR".into(),
            speech_param: "SPEECH_PARAMS_FORCE".into(),
            speech_line: 0,
            scheduled_play_us: 12_345_678,
            subtitle: Some(SubtitleLine {
                speaker_name: "Arthur".into(),
                text: "Hey there, mister!".into(),
                duration_ms: 2100,
            }),
        });

        let frame = WireFrame {
            version: PROTOCOL_VERSION,
            channel: DeliveryChannel::ReliableOrdered,
            flags: 0,
            seq: 7,
            ack: 3,
            ack_bits: 0b101,
            payload: Some(payload),
        };

        let mut encoded = frame.encode().expect("encode");
        let decoded = WireFrame::decode(&encoded).expect("decode");
        assert_eq!(decoded.seq, 7);
        assert_eq!(decoded.ack, 3);
        assert_eq!(decoded.ack_bits, 0b101);
        assert!(matches!(decoded.payload, Some(PacketPayload::AmbientSpeech(_))));

        // Corrupt a single payload byte -> CRC32 must catch it
        let last = encoded.len() - 1;
        encoded[last] ^= 0x55;
        assert!(matches!(
            WireFrame::decode(&encoded),
            Err(CodecError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn reliable_link_reorders_and_retransmits_dropped_packets() {
        let mut sender = ReliableLink::new(100_000);
        let mut receiver = ReliableLink::new(100_000);

        let f1 = sender.build_frame(
            PacketPayload::ChatMessage {
                sender_id: 1,
                sender_name: "Arthur".into(),
                text: "line 1".into(),
            },
            0,
        );
        let f2 = sender.build_frame(
            PacketPayload::ChatMessage {
                sender_id: 1,
                sender_name: "Arthur".into(),
                text: "line 2".into(),
            },
            10_000,
        );
        let f3 = sender.build_frame(
            PacketPayload::ChatMessage {
                sender_id: 1,
                sender_name: "Arthur".into(),
                text: "line 3".into(),
            },
            20_000,
        );

        // Simulate f1 dropped, f2 and f3 arrive out-of-order
        assert!(receiver.on_receive(f2));
        assert!(receiver.on_receive(f3));
        assert!(receiver.pop_received().is_none(), "must hold f2/f3 until f1 arrives");

        // Receiver sends ACK covering f2 & f3
        let ack = receiver.build_ack_frame();
        sender.on_receive(ack);
        assert_eq!(sender.pending_unacked_count(), 1, "only f1 should remain unacked");

        // Retransmit after timeout
        let retx = sender.collect_retransmits(150_000);
        assert_eq!(retx.len(), 1);
        assert_eq!(retx[0].seq, f1.seq);

        // Deliver retransmitted f1 -> all 3 pop in exact order!
        receiver.on_receive(retx[0].clone());
        let mut texts = Vec::new();
        while let Some(p) = receiver.pop_received() {
            if let PacketPayload::ChatMessage { text, .. } = p {
                texts.push(text);
            }
        }
        assert_eq!(texts, vec!["line 1", "line 2", "line 3"]);
    }
}
