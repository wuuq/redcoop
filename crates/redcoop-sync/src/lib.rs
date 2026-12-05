pub mod barrier;
pub mod clock;
pub mod dialogue;
pub mod interpolator;
pub mod markers;
pub mod pll;
pub mod story;

pub use barrier::*;
pub use clock::*;
pub use dialogue::*;
pub use interpolator::*;
pub use markers::*;
pub use pll::*;
pub use story::*;

#[cfg(test)]
mod tests {
    use super::*;
    use redcoop_protocol::*;

    #[test]
    fn master_clock_rejects_jitter_spikes() {
        let mut clk = MasterClockEstimator::new();
        // True offset = +5_000_000 us, normal RTT = 40ms
        for i in 0..8 {
            let t1 = 1_000_000 + i * 100_000;
            let t2 = t1 + 5_000_000 + 20_000;
            let t3 = t2 + 1_000;
            let t4 = t1 + 41_000;
            clk.record_pong(t1, t2, t3, t4);
        }
        // Inject a massive 700ms Proton shader hitch spike
        let spike_t1 = 2_000_000;
        clk.record_pong(spike_t1, spike_t1 + 5_000_000 + 680_000, spike_t1 + 5_000_000 + 681_000, spike_t1 + 700_000);

        let est = clk.local_to_master(3_000_000);
        let err_us = (est - 8_000_000).abs();
        assert!(err_us < 10_000, "clock offset drifted too much: {err_us}us");
        assert!(clk.rtt_ms() <= 45);
    }

    #[test]
    fn pll_keeps_cutscene_locked_under_fps_mismatch_and_stutter() {
        let mut pll = TemporalPhaseLock::new(35, 220);
        let mut client_time_sec = 0.0f32;
        let duration = 20.0f32;

        // Simulate 10 seconds of cutscene where client runs 4% slower naturally (e.g. FPS mismatch)
        // plus a sudden 450ms shader compilation hitch at t = 4.0s!
        let dt = 1.0 / 60.0;
        let mut max_drift_after_converge_ms = 0i32;

        for step in 0..600 {
            let host_time = step as f32 * dt;
            let master_us = (host_time * 1_000_000.0) as i64;
            let tick = CutsceneSyncTick {
                scene_instance_id: 1,
                scene_hash: joaat("PB_COLTER_INTRO"),
                scene_name: "PB_COLTER_INTRO".into(),
                playback_list: "pl_main".into(),
                stage: CutsceneStage::Playing,
                phase: host_time / duration,
                time_sec: host_time,
                duration_sec: duration,
                playback_rate: 1.0,
                master_time_us: master_us,
                origin: Vec3::ZERO,
                heading: 0.0,
            };

            // Simulate a 450ms freeze at step 240
            if step == 240 {
                client_time_sec = (client_time_sec - 0.45).max(0.0);
            }

            let action = pll.evaluate_cutscene(&tick, client_time_sec / duration, client_time_sec, master_us, dt);
            match action {
                PllAction::Nominal => {
                    client_time_sec += dt * 0.96; // natural 4% drift
                }
                PllAction::AdjustRate { anim_scene_rate, .. } => {
                    client_time_sec += dt * 0.96 * anim_scene_rate;
                }
                PllAction::PauseUntilAligned { .. } => {
                    // client pauses this frame
                }
                PllAction::HardSeek { target_time_sec, .. } => {
                    client_time_sec = target_time_sec;
                }
            }

            if step > 260 {
                let err_ms = ((host_time - client_time_sec).abs() * 1000.0) as i32;
                max_drift_after_converge_ms = max_drift_after_converge_ms.max(err_ms);
            }
        }

        assert!(
            max_drift_after_converge_ms < 40,
            "cutscene failed to stay locked, max drift was {max_drift_after_converge_ms}ms"
        );
    }

    #[test]
    fn ride_along_pauses_fast_client_so_dialogue_never_races_ahead() {
        let mut pll = TemporalPhaseLock::new(35, 220);
        let host_ride = RideAlongState {
            active: true,
            convoy_id: 7,
            leader_net_id: 100,
            leader_pos: Vec3::new(10.0, 20.0, 30.0),
            leader_speed: 6.5,
            route_progress: 0.42,
            active_conversation_id: Some(99),
            current_dialogue_line: 3,
            line_elapsed_ms: 1200,
            master_time_us: 5_000_000,
            recommended_time_scale: 1.0,
        };

        // Client somehow jumped to line 4 while host is on line 3 -> MUST pause!
        let act = pll.evaluate_ride_along(&host_ride, 4, 100, 5_020_000, 0.016);
        assert!(matches!(act, PllAction::PauseUntilAligned { .. }));

        // Client on line 3 but 350ms ahead -> MUST pause!
        let act2 = pll.evaluate_ride_along(&host_ride, 3, 1570, 5_020_000, 0.016);
        assert!(matches!(act2, PllAction::PauseUntilAligned { .. }));
    }

    #[test]
    fn dialogue_scheduler_fires_voicelines_on_exact_master_timestamp() {
        let mut dlg = DialogueSyncEngine::new();
        dlg.enqueue_ambient_speech(AmbientSpeechEvent {
            speech_id: 101,
            speaker_entity_net_id: 55,
            speaker_peer_id: Some(1),
            speaker_pos: Vec3::ZERO,
            speech_name: "DUTCH_RIDE_ALONG_04".into(),
            voice_name: "DUTCH".into(),
            speech_param: "SPEECH_PARAMS_FORCE".into(),
            speech_line: 4,
            scheduled_play_us: 1_500_000,
            subtitle: Some(SubtitleLine {
                speaker_name: "Dutch".into(),
                text: "I have a plan, Arthur.".into(),
                duration_ms: 2200,
            }),
        });

        assert!(dlg.tick(1_499_999).is_empty(), "must not fire early");
        let directives = dlg.tick(1_500_000);
        assert_eq!(directives.len(), 2, "must emit subtitle + ambient speech simultaneously");
        assert!(dlg.tick(1_600_000).is_empty(), "must not double-fire");
    }

    #[test]
    fn barrier_waits_for_all_peers_and_releases_in_unison() {
        let mut bc = BarrierCoordinator::new();
        let ev = bc.open_barrier(
            BarrierKind::CutsceneEnter,
            0xDEAD_BEEF,
            "Chapter 1 Train Heist Intro",
            [1, 2, 3],
            10_000_000,
            900,
        );
        assert_eq!(ev.waiting_peers.len(), 3);
        assert!(bc.mark_ready(ev.barrier_id, 1, 10_100_000, 140_000).is_none());
        assert!(bc.mark_ready(ev.barrier_id, 2, 10_200_000, 140_000).is_none());
        let rel = bc.mark_ready(ev.barrier_id, 3, 10_500_000, 140_000);
        assert_eq!(rel, Some((ev.barrier_id, 10_640_000)));
        assert_eq!(bc.active_count(), 0);
    }

    #[test]
    fn marker_reconciler_tracks_upserts_and_removals() {
        let mut host = MarkerReconciler::new();
        let mut client = MarkerReconciler::new();

        let m1 = MapMarker {
            id: 1,
            kind: MarkerKind::MainStoryMission,
            sprite_hash: joaat("BLIP_MISSION"),
            modifier_hash: 0,
            blip_style_hash: 0,
            pos: Vec3::new(-180.0, 620.0, 114.0),
            radius: 0.0,
            label: "Dutch van der Linde".into(),
            owner_peer: None,
            flash: false,
            route_enabled: true,
        };
        let d1 = host.diff_from_scan(vec![m1.clone()], None).expect("delta 1");
        let (up1, rm1, _) = client.apply_delta(d1);
        assert_eq!(up1.len(), 1);
        assert!(rm1.is_empty());

        // No change -> None
        assert!(host.diff_from_scan(vec![m1], None).is_none());

        // Remove marker
        let d2 = host.diff_from_scan(vec![], None).expect("delta 2");
        let (up2, rm2, _) = client.apply_delta(d2);
        assert!(up2.is_empty());
        assert_eq!(rm2, vec![1]);
        assert!(client.markers().is_empty());
    }
}
