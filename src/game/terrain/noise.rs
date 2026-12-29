//! Deterministic pure-Rust procedural noise and spline utilities for terrain generation.

use bevy::math::Vec2;

/// Compact deterministic PRNG (SplitMix64) for reproducible terrain generation.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0.0, 1.0)`.
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / (1u64 << 24) as f32)
    }

    /// Uniform float in `[min, max)`.
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + self.next_f32() * (max - min)
    }
}

/// Deterministic 2D hash to a unit gradient vector.
#[inline]
fn gradient_2d(ix: i32, iy: i32, seed: u64) -> (f32, f32) {
    let mut h = seed
        ^ (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iy as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h = h ^ (h >> 27);
    let angle = ((h & 0xffff) as f32) * (std::f32::consts::TAU / 65536.0);
    angle.sin_cos()
}

/// Smooth quintic fade curve (`6t^5 - 15t^4 + 10t^3`) for C2-continuous noise.
#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth 2D gradient (Perlin-style) noise returning roughly `[-1.0, 1.0]`.
pub fn gradient_noise(x: f32, y: f32, seed: u64) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;

    let u = fade(fx);
    let v = fade(fy);

    let (g00x, g00y) = gradient_2d(ix, iy, seed);
    let (g10x, g10y) = gradient_2d(ix + 1, iy, seed);
    let (g01x, g01y) = gradient_2d(ix, iy + 1, seed);
    let (g11x, g11y) = gradient_2d(ix + 1, iy + 1, seed);

    let n00 = g00x * fx + g00y * fy;
    let n10 = g10x * (fx - 1.0) + g10y * fy;
    let n01 = g01x * fx + g01y * (fy - 1.0);
    let n11 = g11x * (fx - 1.0) + g11y * (fy - 1.0);

    let nx0 = lerp(n00, n10, u);
    let nx1 = lerp(n01, n11, u);
    lerp(nx0, nx1, v) * std::f32::consts::SQRT_2
}

/// Multi-octave fractional Brownian motion in roughly `[-1.0, 1.0]`.
pub fn fbm(x: f32, y: f32, seed: u64, octaves: usize, lacunarity: f32, gain: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut freq = 1.0;
    for i in 0..octaves {
        sum += amp * gradient_noise(x * freq, y * freq, seed.wrapping_add(i as u64 * 1013));
        norm += amp;
        freq *= lacunarity;
        amp *= gain;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

/// Ridged multifractal noise in `[0.0, 1.0]` for sharp mountain spines and alpine peaks.
pub fn ridged_fbm(x: f32, y: f32, seed: u64, octaves: usize, lacunarity: f32, gain: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut freq = 1.0;
    let mut weight = 1.0;
    for i in 0..octaves {
        let n = gradient_noise(x * freq, y * freq, seed.wrapping_add(i as u64 * 2027));
        let ridge = (1.0 - n.abs()).clamp(0.0, 1.0);
        let signal = ridge * ridge * weight;
        weight = (signal * 1.8).clamp(0.0, 1.0);
        sum += signal * amp;
        norm += amp;
        freq *= lacunarity;
        amp *= gain;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

/// Smoothstep interpolation returning `[0.0, 1.0]`.
#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sample a smooth open Catmull-Rom spline passing through `control_points`.
pub fn sample_catmull_rom(control_points: &[Vec2], samples_per_segment: usize) -> Vec<Vec2> {
    if control_points.len() < 2 {
        return control_points.to_vec();
    }
    let n = control_points.len();
    let mut out = Vec::with_capacity((n - 1) * samples_per_segment + 1);
    for i in 0..(n - 1) {
        let p0 = if i == 0 {
            control_points[0] + (control_points[0] - control_points[1])
        } else {
            control_points[i - 1]
        };
        let p1 = control_points[i];
        let p2 = control_points[i + 1];
        let p3 = if i + 2 >= n {
            control_points[n - 1] + (control_points[n - 1] - control_points[n - 2])
        } else {
            control_points[i + 2]
        };
        let steps = samples_per_segment.max(1);
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let pt = 0.5
                * ((2.0 * p1)
                    + (-p0 + p2) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
            out.push(pt);
        }
    }
    out.push(*control_points.last().expect("len >= 2"));
    out
}

/// Closest point and distance from `p` to a polyline.
/// Returns `(distance, closest_point, normalized_tangent)`.
pub fn polyline_closest(p: Vec2, pts: &[Vec2]) -> (f32, Vec2, Vec2) {
    if pts.is_empty() {
        return (f32::MAX, Vec2::ZERO, Vec2::X);
    }
    if pts.len() == 1 {
        return (p.distance(pts[0]), pts[0], Vec2::X);
    }
    let mut best_dist_sq = f32::MAX;
    let mut best_pt = pts[0];
    let mut best_dir = Vec2::X;
    for seg in pts.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let ab = b - a;
        let len_sq = ab.length_squared();
        let t = if len_sq > 1e-8 {
            ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let closest = a + ab * t;
        let d_sq = p.distance_squared(closest);
        if d_sq < best_dist_sq {
            best_dist_sq = d_sq;
            best_pt = closest;
            best_dir = ab.normalize_or_zero();
        }
    }
    (best_dist_sq.sqrt(), best_pt, best_dir)
}

/// Shortest distance from `p` to a polyline.
pub fn polyline_distance(p: Vec2, pts: &[Vec2]) -> f32 {
    polyline_closest(p, pts).0
}
