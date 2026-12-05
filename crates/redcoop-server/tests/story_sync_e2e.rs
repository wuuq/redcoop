use redcoop_protocol::*;
use redcoop_server::{RedCoopServer, ServerOptions};
use redcoop_sync::{DialogueSyncEngine, MarkerReconciler, TemporalPhaseLock};
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

struct TestPeer {
    sock: UdpSocket,
    server_addr: SocketAddr,
    link: ReliableLink,
    id: PeerId,
    role: PeerRole,
}

impl TestPeer {
    fn connect(server: &mut RedCoopServer, name: &str, platform: PlatformKind) -> Self {
        let addr = server.local_addr().unwrap();
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_nonblocking(true).unwrap();

        let mut link = ReliableLink::default();
        let hello = link.build_frame(
            PacketPayload::Hello {
                protocol_version: PROTOCOL_VERSION,
                player_name: name.into(),
                platform,
                password: String::new(),
                save_meta: None,
            },
            0,
        );
        sock.send_to(&hello.encode().unwrap(), addr).unwrap();

        let mut sbuf = vec![0u8; 65535];
        let mut rbuf = vec![0u8; 65535];
        for _ in 0..20 {
            server.step(&mut sbuf).unwrap();
            while let Ok((n, _)) = sock.recv_from(&mut rbuf) {
                let f = WireFrame::decode(&rbuf[..n]).unwrap();
                if link.on_receive(f) {
                    let ack = link.build_ack_frame();
                    sock.send_to(&ack.encode().unwrap(), addr).unwrap();
                }
                while let Some(p) = link.pop_received() {
                    if let PacketPayload::Welcome {
                        assigned_peer_id,
                        role,
                        ..
                    } = p
                    {
                        return Self {
                            sock,
                            server_addr: addr,
                            link,
                            id: assigned_peer_id,
                            role,
                        };
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("peer {name} failed to complete handshake");
    }

    fn send(&mut self, payload: PacketPayload, now_us: i64) {
        let f = self.link.build_frame(payload, now_us);
        self.sock.send_to(&f.encode().unwrap(), self.server_addr).unwrap();
    }

    fn drain(&mut self) -> Vec<PacketPayload> {
        let mut rbuf = vec![0u8; 65535];
        let mut out = Vec::new();
        while let Ok((n, _)) = self.sock.recv_from(&mut rbuf) {
            if let Ok(f) = WireFrame::decode(&rbuf[..n]) {
                if self.link.on_receive(f) {
                    let ack = self.link.build_ack_frame();
                    let _ = self.sock.send_to(&ack.encode().unwrap(), self.server_addr);
                }
                while let Some(p) = self.link.pop_received() {
                    out.push(p);
                }
            }
        }
        out
    }
}

fn pump(server: &mut RedCoopServer) {
    let mut sbuf = vec![0u8; 65535];
    for _ in 0..8 {
        server.step(&mut sbuf).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn full_story_markers_voicelines_barriers_and_cutscene_auto_hold_e2e() {
    let mut server = RedCoopServer::bind(ServerOptions {
        bind_addr: "127.0.0.1:0".into(),
        password: String::new(),
        config: SessionConfig::default(),
        enable_lan_beacon: false,
    })
    .unwrap();

    let mut host = TestPeer::connect(&mut server, "Arthur (Linux)", PlatformKind::LinuxProton);
    let mut client = TestPeer::connect(&mut server, "John (Windows)", PlatformKind::Windows);
    assert_eq!(host.role, PeerRole::Host);
    assert_eq!(client.role, PeerRole::Client);

    // 1. Host pushes a story mission + mission marker + GPS route
    let mut host_markers = MarkerReconciler::new();
    let mut client_markers = MarkerReconciler::new();
    let delta = host_markers
        .diff_from_scan(
            vec![MapMarker {
                id: 77,
                kind: MarkerKind::MainStoryMission,
                sprite_hash: joaat("BLIP_MISSION"),
                modifier_hash: 0,
                blip_style_hash: joaat("BLIP_STYLE_WAYPOINT"),
                pos: Vec3::new(-185.0, 625.0, 114.2),
                radius: 15.0,
                label: "Dutch — Eastward Bound".into(),
                owner_peer: None,
                flash: true,
                route_enabled: true,
            }],
            Some(GpsRoute {
                active: true,
                color_hash: joaat("COLOR_YELLOW"),
                waypoints: vec![Vec3::new(-185.0, 625.0, 114.2)],
            }),
        )
        .unwrap();
    host.send(PacketPayload::MarkerDelta(delta), 1000);
    pump(&mut server);

    let mut client_got_marker = false;
    for p in client.drain() {
        if let PacketPayload::MarkerDelta(d) = p {
            let (up, _, route) = client_markers.apply_delta(d);
            assert_eq!(up.len(), 1);
            assert_eq!(up[0].label, "Dutch — Eastward Bound");
            assert!(route.unwrap().active);
            client_got_marker = true;
        }
    }
    assert!(client_got_marker);

    // 2. Host triggers an ambient ride-along voiceline -> BOTH Host and Client receive exact same scheduled timestamp
    host.send(
        PacketPayload::AmbientSpeech(AmbientSpeechEvent {
            speech_id: 500,
            speaker_entity_net_id: 12,
            speaker_peer_id: None,
            speaker_pos: Vec3::new(-180.0, 620.0, 114.0),
            speech_name: "DUTCH_WAGON_RIDE_01".into(),
            voice_name: "DUTCH".into(),
            speech_param: "SPEECH_PARAMS_FORCE".into(),
            speech_line: 1,
            scheduled_play_us: 0,
            subtitle: Some(SubtitleLine {
                speaker_name: "Dutch".into(),
                text: "Keep up, boys. Horseshoe Overlook isn't far.".into(),
                duration_ms: 2800,
            }),
        }),
        2000,
    );
    pump(&mut server);

    let mut host_sched = None;
    let mut client_sched = None;
    let mut client_dlg = DialogueSyncEngine::new();
    for p in host.drain() {
        if let PacketPayload::AmbientSpeech(ev) = p {
            host_sched = Some(ev.scheduled_play_us);
        }
    }
    for p in client.drain() {
        if let PacketPayload::AmbientSpeech(ev) = p {
            client_sched = Some(ev.scheduled_play_us);
            client_dlg.enqueue_ambient_speech(ev);
        }
    }
    assert!(host_sched.is_some());
    assert_eq!(
        host_sched, client_sched,
        "Host and Client MUST receive identical scheduled_play_us for voiceline sync!"
    );
    let play_at = client_sched.unwrap();
    assert!(client_dlg.tick(play_at - 1).is_empty());
    assert_eq!(client_dlg.tick(play_at).len(), 2);

    // 3. Cutscene Enter Barrier -> holds until BOTH peers report ready -> releases together
    host.send(
        PacketPayload::BarrierAnnounce(BarrierEvent {
            barrier_id: 0,
            kind: BarrierKind::CutsceneEnter,
            context_hash: 0xCAFE,
            label: "Eastward Bound Camp Arrival".into(),
            release_at_us: None,
            waiting_peers: vec![],
        }),
        3000,
    );
    pump(&mut server);

    let mut opened_id = None;
    for p in host.drain() {
        if let PacketPayload::BarrierAnnounce(ev) = p {
            opened_id = Some(ev.barrier_id);
        }
    }
    let bid = opened_id.expect("barrier announced");
    let _ = client.drain();

    // Only host ready -> must NOT release yet
    host.send(
        PacketPayload::BarrierReady {
            peer_id: host.id,
            barrier_id: bid,
        },
        4000,
    );
    pump(&mut server);
    assert!(
        !host
            .drain()
            .iter()
            .any(|p| matches!(p, PacketPayload::BarrierRelease { .. })),
        "barrier must not release before client is ready"
    );

    // Client ready -> releases BOTH peers at identical release_at_us
    client.send(
        PacketPayload::BarrierReady {
            peer_id: client.id,
            barrier_id: bid,
        },
        5000,
    );
    pump(&mut server);
    let host_rel = host.drain().into_iter().find_map(|p| match p {
        PacketPayload::BarrierRelease { release_at_us, .. } => Some(release_at_us),
        _ => None,
    });
    let client_rel = client.drain().into_iter().find_map(|p| match p {
        PacketPayload::BarrierRelease { release_at_us, .. } => Some(release_at_us),
        _ => None,
    });
    assert!(host_rel.is_some());
    assert_eq!(host_rel, client_rel);

    // 4. Cutscene Auto-Hold: Client reports phase 4.2s while Host is at 5.1s (900ms shader stall!)
    //    Server MUST automatically switch CutsceneTick to PausedForCatchup so Host waits!
    client.send(
        PacketPayload::CutscenePhaseReport {
            peer_id: client.id,
            scene_instance_id: 99,
            phase: 0.21,
            time_sec: 4.2,
            paused: false,
        },
        6000,
    );
    pump(&mut server);

    host.send(
        PacketPayload::CutsceneTick(CutsceneSyncTick {
            scene_instance_id: 99,
            scene_hash: joaat("MUDTOWN1_CS"),
            scene_name: "MUDTOWN1_CS".into(),
            playback_list: "pl_main".into(),
            stage: CutsceneStage::Playing,
            phase: 0.255,
            time_sec: 5.1,
            duration_sec: 20.0,
            playback_rate: 1.0,
            master_time_us: 0,
            origin: Vec3::ZERO,
            heading: 0.0,
        }),
        7000,
    );
    pump(&mut server);

    let host_tick = host.drain().into_iter().find_map(|p| match p {
        PacketPayload::CutsceneTick(t) => Some(t),
        _ => None,
    });
    let tick = host_tick.expect("host received pacing decision");
    assert_eq!(
        tick.stage,
        CutsceneStage::PausedForCatchup,
        "Server must automatically pause cutscene when a peer stalls behind!"
    );

    let mut pll = TemporalPhaseLock::default();
    let act = pll.evaluate_cutscene(&tick, 0.255, 5.1, tick.master_time_us, 0.016);
    assert!(matches!(act, redcoop_sync::PllAction::PauseUntilAligned { .. }));
}
