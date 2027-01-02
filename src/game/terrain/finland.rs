//! Finland map style generator (issue #22):
//! - Lots of snow (rolling Lapland snowfields, drifts, snow-capped fells)
//! - Dramatic granite mountains / fells framing the north and flanks
//! - A few organic lakes and meandering rivers carved below water level
//! - A few sparse plowed gravel roads with snowbank verges and bridges
//! - Dense boreal spruce/pine forests clustered naturally around clearings

use bevy::math::{Vec2, Vec3};

use super::noise::{
    Rng, fbm, polyline_closest, polyline_distance, ridged_fbm, sample_catmull_rom, smoothstep,
};
use super::{Biome, Bridge, Lake, RockInstance, TerrainConfig, TerrainData, TreeInstance};
use crate::game::world::{FRONT_LINE_X, HQ_POS, MAP_EXTENT};

/// Elevation of lakes and river surfaces in world metres.
pub const WATER_LEVEL: f32 = 0.0;

/// Minimum height of the sculpted diorama slab beneath the terrain.
pub const BASE_Y: f32 = -12.0;

/// Half-width of plowed rural gravel roads (metres).
const MAIN_ROAD_HALF_WIDTH: f32 = 1.9;
const SPUR_ROAD_HALF_WIDTH: f32 = 1.45;

/// Parameters for a mountain fell peak.
struct Peak {
    center: Vec2,
    radius: f32,
    height: f32,
    elongation: Vec2,
}

/// Parameters for a river channel.
struct RiverDef {
    points: Vec<Vec2>,
    half_width: f32,
    depth: f32,
}

/// Parameters for a road path.
struct RoadDef {
    points: Vec<Vec2>,
    half_width: f32,
}

/// Build the full deterministic Finland `TerrainData` from `config`.
pub fn generate(config: &TerrainConfig) -> TerrainData {
    let seed = config.seed;
    let half = config.half_extent;
    let res = config.resolution.max(32);
    let side = res + 1;
    let step = (half * 2.0) / res as f32;

    let mut rng = Rng::new(seed ^ 0x51a7_f141_a9d0_0001);
    let features = define_features(half, &mut rng);
    let (heights, road_mask, forest_mask, water_carve) =
        build_heightfield(seed, half, side, step, &features);
    let heights = grade_roads(heights, &road_mask, &water_carve, &features.bridges, side, half, step);

    let mut data = TerrainData {
        style: config.style,
        seed,
        half_extent: half,
        resolution: res,
        water_level: WATER_LEVEL,
        base_y: BASE_Y,
        heights,
        road_mask,
        forest_mask,
        rivers: features.rivers.into_iter().map(|r| r.points).collect(),
        lakes: features.lakes,
        roads: features.roads.into_iter().map(|r| r.points).collect(),
        bridges: features.bridges,
        trees: Vec::new(),
        rocks: Vec::new(),
    };

    scatter_forest(&mut data, seed ^ 0xf0ae_5700_0001);
    scatter_rocks(&mut data, seed ^ 0xb01d_e200_0002);
    data
}

/// The deterministic feature layout: peaks, lakes, rivers, roads, and
/// the bridges where roads cross rivers. RNG draws happen in the
/// original order so seeds produce the same maps as before.
struct FinlandFeatures {
    peaks: Vec<Peak>,
    lakes: Vec<Lake>,
    rivers: Vec<RiverDef>,
    roads: Vec<RoadDef>,
    bridges: Vec<Bridge>,
}

fn define_features(half: f32, rng: &mut Rng) -> FinlandFeatures {
    // Slight deterministic jitter so different seeds produce noticeably varied Finland maps
    // while always keeping the tactical core readable and balanced.
    let j = |rng: &mut Rng, amt: f32| rng.range(-amt, amt);

    // 1. Mountains / Finnish fells framing north, NW, NE, and SE flanks.
    let peaks = vec![
        // High northern Lapland fell massif.
        Peak {
            center: Vec2::new(-44.0 + j(rng, 6.0), -58.0 + j(rng, 5.0)),
            radius: 36.0,
            height: 24.5,
            elongation: Vec2::new(1.25, 0.85),
        },
        Peak {
            center: Vec2::new(-16.0 + j(rng, 6.0), -66.0 + j(rng, 5.0)),
            radius: 30.0,
            height: 21.0,
            elongation: Vec2::new(1.15, 0.90),
        },
        Peak {
            center: Vec2::new(34.0 + j(rng, 7.0), -62.0 + j(rng, 5.0)),
            radius: 38.0,
            height: 26.0,
            elongation: Vec2::new(1.2, 0.92),
        },
        Peak {
            center: Vec2::new(66.0 + j(rng, 6.0), -42.0 + j(rng, 6.0)),
            radius: 32.0,
            height: 20.5,
            elongation: Vec2::new(0.95, 1.2),
        },
        // Western ridge framing behind HQ.
        Peak {
            center: Vec2::new(-68.0 + j(rng, 5.0), -18.0 + j(rng, 6.0)),
            radius: 28.0,
            height: 15.5,
            elongation: Vec2::new(0.85, 1.25),
        },
        // Distant south-eastern ridge on the hostile side.
        Peak {
            center: Vec2::new(68.0 + j(rng, 5.0), 48.0 + j(rng, 5.0)),
            radius: 34.0,
            height: 17.5,
            elongation: Vec2::new(1.1, 0.95),
        },
        // Low rolling hill flanking the south-west far corner.
        Peak {
            center: Vec2::new(-66.0 + j(rng, 5.0), 56.0 + j(rng, 5.0)),
            radius: 26.0,
            height: 10.5,
            elongation: Vec2::new(1.1, 1.0),
        },
    ];

    // 2. A few lakes: one visible near the southern-west edge of the tactical view,
    //    plus scenic lakes framing east, NW, and SE.
    let lakes = vec![
        Lake {
            center: Vec2::new(-28.0 + j(rng, 3.0), 28.0 + j(rng, 3.0)),
            radii: Vec2::new(15.5, 10.5),
            rotation: rng.range(-0.35, 0.35),
            depth: 3.4,
        },
        Lake {
            center: Vec2::new(42.0 + j(rng, 4.0), -20.0 + j(rng, 4.0)),
            radii: Vec2::new(14.5, 10.0),
            rotation: rng.range(-0.5, 0.5),
            depth: 3.2,
        },
        Lake {
            center: Vec2::new(-54.0 + j(rng, 4.0), 16.0 + j(rng, 4.0)),
            radii: Vec2::new(12.0, 9.0),
            rotation: rng.range(-0.4, 0.4),
            depth: 2.8,
        },
        Lake {
            center: Vec2::new(36.0 + j(rng, 4.0), 54.0 + j(rng, 4.0)),
            radii: Vec2::new(17.0, 11.5),
            rotation: rng.range(-0.3, 0.3),
            depth: 3.6,
        },
    ];

    // 3. Two meandering rivers flowing down from the northern highlands.
    let main_river_ctrl = [
        Vec2::new(8.0 + j(rng, 3.0), -half - 4.0),
        Vec2::new(14.0 + j(rng, 3.0), -64.0),
        Vec2::new(4.0 + j(rng, 2.5), -38.0),
        Vec2::new(6.0 + j(rng, 1.5), -18.0),
        Vec2::new(5.5 + j(rng, 1.0), -4.0),
        Vec2::new(4.5 + j(rng, 1.0), 10.0),
        Vec2::new(-2.0 + j(rng, 2.0), 28.0),
        Vec2::new(-10.0 + j(rng, 3.0), 52.0),
        Vec2::new(-4.0 + j(rng, 4.0), 76.0),
        Vec2::new(-12.0 + j(rng, 4.0), half + 4.0),
    ];
    let east_river_ctrl = [
        Vec2::new(52.0 + j(rng, 3.0), -half - 4.0),
        Vec2::new(46.0 + j(rng, 3.0), -58.0),
        Vec2::new(44.0 + j(rng, 3.0), -34.0),
        Vec2::new(42.0 + j(rng, 2.5), -18.0),
        Vec2::new(50.0 + j(rng, 3.0), 6.0),
        Vec2::new(46.0 + j(rng, 3.0), 28.0),
        Vec2::new(38.0 + j(rng, 3.0), 52.0),
        Vec2::new(26.0 + j(rng, 4.0), 78.0),
        Vec2::new(22.0 + j(rng, 4.0), half + 4.0),
    ];
    let rivers = vec![
        RiverDef {
            points: sample_catmull_rom(&main_river_ctrl, 16),
            half_width: 2.35,
            depth: 2.4,
        },
        RiverDef {
            points: sample_catmull_rom(&east_river_ctrl, 14),
            half_width: 1.75,
            depth: 1.9,
        },
    ];

    // 4. Few sparse plowed gravel roads: one main east-west supply road,
    //    one branching forest spur curving north-south.
    let main_road_ctrl = [
        Vec2::new(-half - 2.0, -8.0 + j(rng, 2.0)),
        Vec2::new(-64.0, -5.0 + j(rng, 2.0)),
        Vec2::new(-40.0, -2.5 + j(rng, 1.5)),
        Vec2::new(-24.0, -0.5 + j(rng, 1.0)),
        Vec2::new(-6.0, 0.5 + j(rng, 1.0)),
        Vec2::new(14.0, 1.5 + j(rng, 1.0)),
        Vec2::new(36.0, 4.0 + j(rng, 2.0)),
        Vec2::new(62.0, 7.5 + j(rng, 2.5)),
        Vec2::new(half + 2.0, 4.0 + j(rng, 3.0)),
    ];
    let spur_road_ctrl = [
        Vec2::new(-24.0, -0.5),
        Vec2::new(-22.0 + j(rng, 2.0), -20.0),
        Vec2::new(-16.0 + j(rng, 2.0), -42.0),
        Vec2::new(-12.0 + j(rng, 3.0), -66.0),
        Vec2::new(-8.0 + j(rng, 3.0), -half - 2.0),
    ];
    let south_spur_ctrl = [
        Vec2::new(-6.0, 0.5),
        Vec2::new(-8.0 + j(rng, 1.5), 18.0),
        Vec2::new(-10.0 + j(rng, 2.0), 38.0),
        Vec2::new(2.0 + j(rng, 3.0), 58.0),
        Vec2::new(6.0 + j(rng, 3.0), half + 2.0),
    ];
    let roads = vec![
        RoadDef {
            points: sample_catmull_rom(&main_road_ctrl, 16),
            half_width: MAIN_ROAD_HALF_WIDTH,
        },
        RoadDef {
            points: sample_catmull_rom(&spur_road_ctrl, 12),
            half_width: SPUR_ROAD_HALF_WIDTH,
        },
        RoadDef {
            points: sample_catmull_rom(&south_spur_ctrl, 12),
            half_width: SPUR_ROAD_HALF_WIDTH,
        },
    ];

    // Precompute bridge locations where roads cross rivers.
    let mut bridges = Vec::new();
    for road in &roads {
        for river in &rivers {
            let mut best_crossing: Option<(f32, Vec2, Vec2)> = None;
            for window in road.points.windows(2) {
                let mid = (window[0] + window[1]) * 0.5;
                let (d, _, _) = polyline_closest(mid, &river.points);
                if d < river.half_width + 0.6 && best_crossing.is_none_or(|(bd, _, _)| d < bd) {
                    let dir = (window[1] - window[0]).normalize_or_zero();
                    best_crossing = Some((d, mid, dir));
                }
            }
            if let Some((_, center, dir)) = best_crossing {
                // Avoid duplicate bridges at virtually identical spots.
                if bridges
                    .iter()
                    .all(|b: &Bridge| b.center.distance(center) > 6.0)
                {
                    let length = (river.half_width * 2.0 + 4.4).max(8.0);
                    let width = road.half_width * 2.0 + 0.45;
                    bridges.push(Bridge {
                        center,
                        direction: dir,
                        length,
                        width,
                        deck_y: WATER_LEVEL + 1.05,
                    });
                }
            }
        }
    }

    FinlandFeatures {
        peaks,
        lakes,
        rivers,
        roads,
        bridges,
    }
}

/// Evaluate the base heightfield, lake/river carving, and road/forest
/// masks for every grid sample.
fn build_heightfield(
    seed: u64,
    half: f32,
    side: usize,
    step: f32,
    features: &FinlandFeatures,
) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
    // 5. Evaluate base heightfield, lake/river carving, and masks.
    let count = side * side;
    let mut heights = vec![0.0f32; count];
    let mut road_mask = vec![0.0f32; count];
    let mut forest_mask = vec![0.0f32; count];
    let mut water_carve = vec![0.0f32; count];

    for iz in 0..side {
        let z = -half + iz as f32 * step;
        for ix in 0..side {
            let x = -half + ix as f32 * step;
            let idx = iz * side + ix;
            let p = Vec2::new(x, z);

            // Base gently rolling Finnish snowfields above water level.
            let warp_x = fbm(x * 0.012, z * 0.012, seed + 11, 3, 2.0, 0.5) * 14.0;
            let warp_z = fbm(x * 0.012, z * 0.012, seed + 29, 3, 2.0, 0.5) * 14.0;
            let broad = fbm(
                (x + warp_x) * 0.018,
                (z + warp_z) * 0.018,
                seed + 37,
                4,
                2.0,
                0.5,
            );
            let drifts = fbm(x * 0.065, z * 0.065, seed + 53, 3, 2.1, 0.48);

            // Keep the central tactical basin gently elevated (1.6 - 4.2 m) so combat is readable.
            let basin_dist = (p.length() / (MAP_EXTENT * 1.15)).clamp(0.0, 1.0);
            let basin_relief = 0.45 + 0.55 * smoothstep(0.15, 0.95, basin_dist);
            let mut h = 2.4 + broad * 2.2 * basin_relief + drifts * 0.42;

            // Add mountain fells with ridged multifractal alpine detail.
            let ridge_noise = ridged_fbm(
                (x + warp_x * 0.4) * 0.032,
                (z + warp_z * 0.4) * 0.032,
                seed + 71,
                4,
                2.05,
                0.52,
            );
            let cliff_detail = fbm(x * 0.09, z * 0.09, seed + 89, 2, 2.0, 0.5);
            for peak in &features.peaks {
                let d = (p - peak.center) / peak.elongation;
                let dist_norm = d.length() / peak.radius;
                if dist_norm < 1.0 {
                    let falloff = (1.0 - dist_norm).powf(1.85);
                    let shape = 0.55 + 0.65 * ridge_noise + 0.08 * cliff_detail;
                    h += peak.height * falloff * shape;
                }
            }

            // Carve lakes with organic domain-warped shorelines.
            let lake_warp = fbm(x * 0.055, z * 0.055, seed + 131, 3, 2.0, 0.5) * 0.24;
            let mut min_lake_h = h;
            let mut max_carve = 0.0f32;
            for lake in &features.lakes {
                let (sin_r, cos_r) = (-lake.rotation).sin_cos();
                let local = p - lake.center;
                let rx = local.x * cos_r - local.y * sin_r;
                let rz = local.x * sin_r + local.y * cos_r;
                let nd = (Vec2::new(rx / lake.radii.x, rz / lake.radii.y)).length() + lake_warp;
                if nd < 1.38 {
                    let t = smoothstep(0.62, 1.35, nd);
                    let bed = WATER_LEVEL - lake.depth * (1.0 - smoothstep(0.0, 0.92, nd));
                    // Smooth blend from deep basin to surrounding terrain.
                    let carved = bed + (h - bed) * t;
                    min_lake_h = min_lake_h.min(carved);
                    let carve_strength = 1.0 - smoothstep(0.82, 1.22, nd);
                    max_carve = max_carve.max(carve_strength);
                }
            }
            h = min_lake_h;

            // Carve meandering rivers into U-shaped glacial channels.
            for river in &features.rivers {
                let d = polyline_distance(p, &river.points);
                let bank_w = river.half_width + 3.8;
                if d < bank_w {
                    let t = smoothstep(river.half_width * 0.55, bank_w, d);
                    let center_t = 1.0 - smoothstep(0.0, river.half_width * 1.15, d);
                    let bed = WATER_LEVEL - river.depth * (0.35 + 0.65 * center_t);
                    let carved = bed + (h - bed) * t;
                    h = h.min(carved);
                    let carve_strength =
                        1.0 - smoothstep(river.half_width * 0.85, river.half_width + 1.4, d);
                    max_carve = max_carve.max(carve_strength);
                }
            }
            water_carve[idx] = max_carve;

            // Compute road proximity mask (sparse rural roads).
            let mut best_road_t = 0.0f32;
            for road in &features.roads {
                let d = polyline_distance(p, &road.points);
                let t = 1.0 - smoothstep(road.half_width * 0.72, road.half_width + 1.1, d);
                best_road_t = best_road_t.max(t);
            }
            road_mask[idx] = best_road_t;

            // Compute boreal forest density (organic groves avoiding water, peaks, and roads).
            let grove = fbm(
                (x + warp_x * 0.35) * 0.036,
                (z + warp_z * 0.35) * 0.036,
                seed + 211,
                4,
                2.0,
                0.5,
            );
            let density = smoothstep(-0.18, 0.36, grove);
            forest_mask[idx] =
                density * (1.0 - max_carve) * (1.0 - smoothstep(0.15, 0.7, best_road_t));

            heights[idx] = h;
        }
    }
    (heights, road_mask, forest_mask, water_carve)

}

/// Gently grade roadbeds along their polylines so plowed roads ride
/// smoothly across hills and rise to meet bridge decks at crossings.
fn grade_roads(
    heights: Vec<f32>,
    road_mask: &[f32],
    water_carve: &[f32],
    bridges: &[Bridge],
    side: usize,
    half: f32,
    step: f32,
) -> Vec<f32> {
    // 6. Gently grade roadbeds along their polylines so plowed roads ride smoothly across hills
    //    and rise gracefully to meet bridge decks at river crossings.
    let mut graded = heights.clone();
    for iz in 0..side {
        let z = -half + iz as f32 * step;
        for ix in 0..side {
            let x = -half + ix as f32 * step;
            let idx = iz * side + ix;
            let r = road_mask[idx];
            if r <= 0.001 {
                continue;
            }
            let p = Vec2::new(x, z);
            // Don't fill the river bed directly beneath bridges; bridges span the water.
            let near_bridge = bridges
                .iter()
                .any(|b| p.distance(b.center) < b.length * 0.42);
            if near_bridge && water_carve[idx] > 0.35 {
                continue;
            }
            // Smooth roadbed height from local surrounding average along the corridor.
            let mut sum = 0.0;
            let mut wsum = 0.0;
            for dz in -2i32..=2 {
                for dx in -2i32..=2 {
                    let nx = (ix as i32 + dx).clamp(0, side as i32 - 1) as usize;
                    let nz = (iz as i32 + dz).clamp(0, side as i32 - 1) as usize;
                    let nidx = nz * side + nx;
                    let w = 1.0 / (1.0 + (dx * dx + dz * dz) as f32);
                    let nh = if water_carve[nidx] > 0.25 {
                        WATER_LEVEL + 0.9
                    } else {
                        heights[nidx]
                    };
                    sum += nh * w;
                    wsum += w;
                }
            }
            let avg = (sum / wsum).max(WATER_LEVEL + 0.72);
            let blend = smoothstep(0.0, 0.9, r) * 0.78;
            graded[idx] = heights[idx] * (1.0 - blend) + avg * blend;
            // Raised bridge abutment ramps right next to bridges.
            for b in bridges {
                let d = p.distance(b.center);
                if d < b.length * 0.75 && d >= b.length * 0.35 {
                    let ramp = 1.0 - smoothstep(b.length * 0.38, b.length * 0.75, d);
                    graded[idx] =
                        graded[idx] * (1.0 - ramp * 0.75) + (b.deck_y - 0.12) * ramp * 0.75;
                }
            }
        }
    }
    graded
}

fn is_tactical_clearing(p: Vec2) -> bool {
    // Keep the HQ and immediate front-line strip readable. Purchased units
    // deploy in a ring around the HQ, inside this clearing.
    if p.distance(Vec2::new(HQ_POS.x, HQ_POS.z)) < 8.0 {
        return true;
    }
    // Slight cleared corridor right along the front line marker inside the tactical box.
    (p.x - FRONT_LINE_X).abs() < 2.1 && p.y.abs() < MAP_EXTENT + 1.0
}

fn scatter_forest(data: &mut TerrainData, seed: u64) {
    let mut rng = Rng::new(seed);
    let cell = 3.2f32; // Dense boreal canopy spacing.
    let margin = 3.2f32;
    let bound = data.half_extent - margin;
    let steps = ((bound * 2.0) / cell).floor() as i32;

    for gz in 0..steps {
        for gx in 0..steps {
            let x = -bound + (gx as f32 + rng.range(0.08, 0.92)) * cell;
            let z = -bound + (gz as f32 + rng.range(0.08, 0.92)) * cell;
            let p = Vec2::new(x, z);

            let y = data.height_at(x, z);
            if y < data.water_level + 0.55 {
                continue;
            }
            // Boreal treeline: trees fade out high on snowy mountain ridges.
            if y > 13.5 {
                continue;
            }
            let slope = data.slope_at(x, z);
            if slope > 0.56 {
                continue;
            }
            // Keep road verges clear.
            if data.road_at(x, z) > 0.04 {
                continue;
            }
            if data.roads.iter().any(|r| polyline_distance(p, r) < 3.0) {
                continue;
            }
            if data
                .bridges
                .iter()
                .any(|b| p.distance(b.center) < b.length * 0.7)
            {
                continue;
            }
            if is_tactical_clearing(p) {
                continue;
            }

            let density = data.forest_at(x, z);
            // Taper slightly near treeline and keep tactical core slightly airier for unit readability.
            let treeline = 1.0 - smoothstep(9.0, 13.5, y);
            let tactical_factor = if p.x.abs() < MAP_EXTENT && p.y.abs() < MAP_EXTENT {
                0.78
            } else {
                1.05
            };
            let prob = (density * 1.15 * treeline * tactical_factor).clamp(0.0, 0.92);
            if rng.next_f32() > prob {
                continue;
            }

            let height = rng.range(2.6, 5.8) * (0.72 + 0.35 * treeline);
            let radius = height * rng.range(0.24, 0.34);
            let snow_amount = rng.range(0.45, 0.95);
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            let shade = rng.range(-0.04, 0.04);

            data.trees.push(TreeInstance {
                position: Vec3::new(x, y - 0.15, z),
                height,
                radius,
                yaw,
                snow_amount,
                shade,
            });
        }
    }
}

fn scatter_rocks(data: &mut TerrainData, seed: u64) {
    let mut rng = Rng::new(seed);
    let attempts = 650usize;
    let bound = data.half_extent - 4.0;
    for _ in 0..attempts {
        let x = rng.range(-bound, bound);
        let z = rng.range(-bound, bound);
        let p = Vec2::new(x, z);

        if is_tactical_clearing(p) || data.road_at(x, z) > 0.05 {
            continue;
        }
        let y = data.height_at(x, z);
        if y < data.water_level - 0.15 {
            continue;
        }
        let slope = data.slope_at(x, z);
        let near_shore = y < data.water_level + 1.15;
        let on_fell = y > 7.0 || slope > 0.34;
        if !near_shore && !on_fell && rng.next_f32() > 0.18 {
            continue;
        }
        if data
            .bridges
            .iter()
            .any(|b| p.distance(b.center) < b.length * 0.7)
        {
            continue;
        }
        let base_s = if on_fell {
            rng.range(0.8, 2.3)
        } else {
            rng.range(0.45, 1.35)
        };
        data.rocks.push(RockInstance {
            position: Vec3::new(x, y - base_s * 0.18, z),
            scale: Vec3::new(
                base_s * rng.range(0.85, 1.45),
                base_s * rng.range(0.55, 1.0),
                base_s * rng.range(0.85, 1.45),
            ),
            yaw: rng.range(0.0, std::f32::consts::TAU),
            shade: rng.range(-0.05, 0.05),
        });
    }
}

/// Classify a surface sample into a Nordic winter biome for color & testing.
pub fn classify_biome(height: f32, water_level: f32, slope: f32, road: f32, forest: f32) -> Biome {
    let depth = water_level - height;
    if depth > 1.05 {
        Biome::DeepWater
    } else if depth > 0.0 {
        Biome::ShallowWater
    } else if road > 0.42 {
        Biome::Road
    } else if height < water_level + 0.48 {
        Biome::Shore
    } else if slope > 0.72 {
        Biome::MountainCliff
    } else if height > 14.5 && slope <= 0.72 {
        Biome::MountainPeak
    } else if slope > 0.46 && height > 6.5 {
        Biome::TundraRock
    } else if forest > 0.45 && height < 12.0 {
        Biome::ForestFloor
    } else {
        Biome::SnowField
    }
}
