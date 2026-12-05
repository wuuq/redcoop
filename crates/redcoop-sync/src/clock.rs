use redcoop_protocol::MasterClockUs;
use std::collections::VecDeque;

const MAX_SAMPLES: usize = 16;

#[derive(Debug, Clone, Copy)]
struct ClockSample {
    rtt_us: i64,
    offset_us: i64,
}

/// NTP-style master clock synchronizer with outlier rejection and monotonic slewing.
/// Keeps every peer aligned to the host's authoritative microsecond timeline so scheduled
/// voicelines, cutscene starts, and ride-along dialogue beats fire simultaneously.
#[derive(Debug, Clone)]
pub struct MasterClockEstimator {
    samples: VecDeque<ClockSample>,
    estimated_offset_us: i64,
    smoothed_rtt_us: i64,
    jitter_us: i64,
    initialized: bool,
    last_master_us: MasterClockUs,
}

impl Default for MasterClockEstimator {
    fn default() -> Self {
        Self::new()
    }
}

impl MasterClockEstimator {
    pub fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(MAX_SAMPLES),
            estimated_offset_us: 0,
            smoothed_rtt_us: 0,
            jitter_us: 0,
            initialized: false,
            last_master_us: 0,
        }
    }

    /// Directly seed clock offset (e.g. from `Welcome` packet on join).
    pub fn seed(&mut self, local_now_us: i64, server_master_us: MasterClockUs) {
        self.estimated_offset_us = server_master_us - local_now_us;
        self.initialized = true;
        self.last_master_us = server_master_us;
    }

    /// Record a completed NTP 4-timestamp ping/pong exchange:
    /// - `t1`: client send timestamp (local monotonic clock)
    /// - `t2`: server receive timestamp (master clock)
    /// - `t3`: server send timestamp (master clock)
    /// - `t4`: client receive timestamp (local monotonic clock)
    pub fn record_pong(&mut self, t1: i64, t2: MasterClockUs, t3: MasterClockUs, t4: i64) {
        let rtt = (t4 - t1) - (t3 - t2);
        if rtt < 0 || rtt > 10_000_000 {
            return; // Ignore bogus/wildly stalled samples (>10s)
        }
        let offset = ((t2 - t1) + (t3 - t4)) / 2;

        if self.samples.len() == MAX_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(ClockSample {
            rtt_us: rtt,
            offset_us: offset,
        });

        self.recompute();
    }

    fn recompute(&mut self) {
        if self.samples.is_empty() {
            return;
        }
        // Filter to lowest-RTT half of samples (standard NTP clock filter to reject queuing spikes)
        let mut by_rtt: Vec<ClockSample> = self.samples.iter().copied().collect();
        by_rtt.sort_by_key(|s| s.rtt_us);
        let keep = (by_rtt.len() / 2).max(1);
        let best = &by_rtt[..keep];

        let mut offsets: Vec<i64> = best.iter().map(|s| s.offset_us).collect();
        offsets.sort_unstable();
        let median_offset = offsets[offsets.len() / 2];

        let avg_rtt: i64 = best.iter().map(|s| s.rtt_us).sum::<i64>() / (best.len() as i64);
        let max_rtt = by_rtt.last().map(|s| s.rtt_us).unwrap_or(avg_rtt);
        let min_rtt = by_rtt.first().map(|s| s.rtt_us).unwrap_or(avg_rtt);

        self.smoothed_rtt_us = avg_rtt;
        self.jitter_us = (max_rtt - min_rtt) / 2;

        if !self.initialized {
            self.estimated_offset_us = median_offset;
            self.initialized = true;
        } else {
            // Slew gradually (25% per update) to prevent sudden discontinuities unless drift > 250ms
            let delta = median_offset - self.estimated_offset_us;
            if delta.abs() > 250_000 {
                self.estimated_offset_us = median_offset;
            } else {
                self.estimated_offset_us += delta / 4;
            }
        }
    }

    /// Convert local monotonic microseconds into authoritative session master microseconds.
    /// Guaranteed monotonic non-decreasing once initialized.
    pub fn local_to_master(&mut self, local_now_us: i64) -> MasterClockUs {
        let raw = local_now_us + self.estimated_offset_us;
        if raw > self.last_master_us {
            self.last_master_us = raw;
        }
        self.last_master_us
    }

    /// Peek current master time estimate without mutating monotonic watermark.
    pub fn peek_master(&self, local_now_us: i64) -> MasterClockUs {
        (local_now_us + self.estimated_offset_us).max(self.last_master_us)
    }

    pub fn rtt_ms(&self) -> u32 {
        (self.smoothed_rtt_us / 1000).max(0) as u32
    }

    pub fn jitter_ms(&self) -> u32 {
        (self.jitter_us / 1000).max(0) as u32
    }

    pub fn is_synced(&self) -> bool {
        self.initialized
    }

    /// Recommended future scheduling lead time (in us) so all peers receive an event before execution.
    pub fn recommended_lead_us(&self, base_lead_ms: u32) -> i64 {
        let dynamic = self.smoothed_rtt_us + self.jitter_us * 2 + 30_000;
        let base = (base_lead_ms as i64) * 1000;
        dynamic.max(base).min(600_000)
    }
}
