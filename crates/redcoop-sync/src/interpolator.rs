use redcoop_protocol::{MasterClockUs, Vec3};
use std::collections::VecDeque;

const MAX_BUFFER: usize = 8;

#[derive(Debug, Clone, Copy)]
pub struct TransformSample {
    pub master_time_us: MasterClockUs,
    pub pos: Vec3,
    pub vel: Vec3,
    pub heading: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct InterpolatedTransform {
    pub pos: Vec3,
    pub vel: Vec3,
    pub heading: f32,
    pub snapped: bool,
}

/// Smooth jitter-buffered entity interpolator with Hermite/velocity extrapolation and
/// automatic teleport snap detection (for cutscenes, doors, and fast travel).
#[derive(Debug, Clone)]
pub struct EntityInterpolator {
    samples: VecDeque<TransformSample>,
    interp_delay_us: i64,
    snap_distance_sq: f32,
}

impl Default for EntityInterpolator {
    fn default() -> Self {
        Self::new(90_000, 18.0) // 90ms jitter buffer, 18m teleport snap threshold
    }
}

impl EntityInterpolator {
    pub fn new(interp_delay_us: i64, snap_distance_m: f32) -> Self {
        Self {
            samples: VecDeque::with_capacity(MAX_BUFFER),
            interp_delay_us,
            snap_distance_sq: snap_distance_m * snap_distance_m,
        }
    }

    pub fn push_sample(&mut self, sample: TransformSample) {
        if let Some(last) = self.samples.back() {
            if sample.master_time_us <= last.master_time_us {
                return;
            }
            // Clear buffer on sudden teleport so we never interpolate through walls/terrain
            if last.pos.distance_sq(sample.pos) > self.snap_distance_sq {
                self.samples.clear();
            }
        }
        if self.samples.len() == MAX_BUFFER {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    pub fn sample_at(&self, now_master_us: MasterClockUs) -> Option<InterpolatedTransform> {
        let render_time = now_master_us - self.interp_delay_us;
        if self.samples.is_empty() {
            return None;
        }
        if self.samples.len() == 1 {
            let s = self.samples[0];
            let dt = ((render_time - s.master_time_us) as f32 * 1e-6).clamp(0.0, 0.25);
            return Some(InterpolatedTransform {
                pos: s.pos.add_scaled(s.vel, dt),
                vel: s.vel,
                heading: s.heading,
                snapped: true,
            });
        }

        // Find bracketing pair [a, b] such that a.time <= render_time <= b.time
        for i in 0..(self.samples.len() - 1) {
            let a = self.samples[i];
            let b = self.samples[i + 1];
            if render_time >= a.master_time_us && render_time <= b.master_time_us {
                let span = (b.master_time_us - a.master_time_us).max(1) as f32;
                let t = ((render_time - a.master_time_us) as f32 / span).clamp(0.0, 1.0);
                let dt_sec = span * 1e-6;
                let pos = hermite_vec3(a.pos, a.vel, b.pos, b.vel, dt_sec, t);
                let vel = a.vel.lerp(b.vel, t);
                let heading = lerp_angle_deg(a.heading, b.heading, t);
                return Some(InterpolatedTransform {
                    pos,
                    vel,
                    heading,
                    snapped: false,
                });
            }
        }

        let first = self.samples.front().copied().unwrap();
        if render_time < first.master_time_us {
            return Some(InterpolatedTransform {
                pos: first.pos,
                vel: first.vel,
                heading: first.heading,
                snapped: false,
            });
        }

        // Extrapolate smoothly up to 250ms past latest packet
        let last = self.samples.back().copied().unwrap();
        let dt = ((render_time - last.master_time_us) as f32 * 1e-6).clamp(0.0, 0.25);
        Some(InterpolatedTransform {
            pos: last.pos.add_scaled(last.vel, dt),
            vel: last.vel,
            heading: last.heading,
            snapped: false,
        })
    }
}

fn hermite_vec3(p0: Vec3, v0: Vec3, p1: Vec3, v1: Vec3, dt: f32, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;

    Vec3::new(
        h00 * p0.x + h10 * (v0.x * dt) + h01 * p1.x + h11 * (v1.x * dt),
        h00 * p0.y + h10 * (v0.y * dt) + h01 * p1.y + h11 * (v1.y * dt),
        h00 * p0.z + h10 * (v0.z * dt) + h01 * p1.z + h11 * (v1.z * dt),
    )
}

pub fn lerp_angle_deg(a: f32, b: f32, t: f32) -> f32 {
    let mut diff = (b - a) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    } else if diff < -180.0 {
        diff += 360.0;
    }
    (a + diff * t.clamp(0.0, 1.0)).rem_euclid(360.0)
}
