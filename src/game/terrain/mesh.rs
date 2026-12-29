//! Procedural flat-shaded 3D mesh builders for the isometric terrain diorama.
//!
//! All geometry uses non-shared triangle vertices with per-face normals and
//! linear RGBA vertex colors so the orthographic isometric sunlight gives
//! every ridge, cliff, snowdrift, tree tier, and boulder crisp low-poly facets.

use bevy::asset::RenderAssetUsages;
use bevy::color::{Color, ColorToComponents, LinearRgba};
use bevy::math::Vec3;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};

use super::TerrainData;
use super::noise::{fbm, smoothstep};

/// Helper converting sRGB `(r, g, b)` to linear RGBA for `Mesh::ATTRIBUTE_COLOR`.
#[inline]
fn srgb(r: f32, g: f32, b: f32) -> [f32; 4] {
    LinearRgba::from(Color::srgb(r, g, b)).to_f32_array()
}

/// Helper converting sRGB `(r, g, b, a)` to linear RGBA for translucent meshes.
#[inline]
fn srgba(r: f32, g: f32, b: f32, a: f32) -> [f32; 4] {
    LinearRgba::from(Color::srgba(r, g, b, a)).to_f32_array()
}

#[inline]
fn lerp_color(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Accumulator for flat-shaded triangle meshes with per-triangle normals.
#[derive(Default)]
struct MeshBuilder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n == Vec3::ZERO {
            return;
        }
        let base = self.positions.len() as u32;
        self.positions.push(a.to_array());
        self.positions.push(b.to_array());
        self.positions.push(c.to_array());
        let na = n.to_array();
        self.normals.push(na);
        self.normals.push(na);
        self.normals.push(na);
        self.colors.push(color);
        self.colors.push(color);
        self.colors.push(color);
        self.indices.push(base);
        self.indices.push(base + 1);
        self.indices.push(base + 2);
    }

    fn push_tri_grad(
        &mut self,
        a: Vec3,
        b: Vec3,
        c: Vec3,
        ca: [f32; 4],
        cb: [f32; 4],
        cc: [f32; 4],
    ) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        if n == Vec3::ZERO {
            return;
        }
        let base = self.positions.len() as u32;
        self.positions.push(a.to_array());
        self.positions.push(b.to_array());
        self.positions.push(c.to_array());
        let na = n.to_array();
        self.normals.push(na);
        self.normals.push(na);
        self.normals.push(na);
        self.colors.push(ca);
        self.colors.push(cb);
        self.colors.push(cc);
        self.indices.push(base);
        self.indices.push(base + 1);
        self.indices.push(base + 2);
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 4]) {
        self.push_tri(a, b, c, color);
        self.push_tri(a, c, d, color);
    }

    /// Push a rotated box centered at `center`, oriented along `forward` (XZ), `up` (+Y).
    fn push_box(
        &mut self,
        center: Vec3,
        size: Vec3,
        forward: Vec3,
        color: [f32; 4],
        top_color: [f32; 4],
    ) {
        let fwd = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::X);
        let right = fwd.cross(Vec3::Y).normalize_or(Vec3::Z);
        let up = Vec3::Y;
        let hx = fwd * (size.x * 0.5);
        let hy = up * (size.y * 0.5);
        let hz = right * (size.z * 0.5);

        let p000 = center - hx - hy - hz;
        let p100 = center + hx - hy - hz;
        let p110 = center + hx + hy - hz;
        let p010 = center - hx + hy - hz;
        let p001 = center - hx - hy + hz;
        let p101 = center + hx - hy + hz;
        let p111 = center + hx + hy + hz;
        let p011 = center - hx + hy + hz;

        // Top (+Y)
        self.push_quad(p010, p011, p111, p110, top_color);
        // Bottom (-Y)
        self.push_quad(p000, p100, p101, p001, color);
        // +forward
        self.push_quad(p100, p110, p111, p101, color);
        // -forward
        self.push_quad(p001, p011, p010, p000, color);
        // +right
        self.push_quad(p001, p101, p111, p011, color);
        // -right
        self.push_quad(p100, p000, p010, p110, color);
    }

    fn build(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Evaluate surface sRGB color for a terrain facet based on Finland winter biome blending.
fn finland_facet_color(data: &TerrainData, center: Vec3, normal: Vec3) -> [f32; 4] {
    let slope = (1.0 - normal.y.clamp(0.0, 1.0)) * 2.0; // ~0 flat, ~1+ cliff
    let h = center.y;
    let depth = data.water_level - h;
    let road = data.road_at(center.x, center.z);
    let forest = data.forest_at(center.x, center.z);

    // Subtle deterministic tonal variation across facets for rich low-poly texture.
    let grain = fbm(
        center.x * 0.11,
        center.z * 0.11,
        data.seed + 509,
        2,
        2.0,
        0.5,
    );
    let macro_var = fbm(
        center.x * 0.032,
        center.z * 0.032,
        data.seed + 617,
        2,
        2.0,
        0.5,
    );

    // Curated Nordic winter palette (sRGB).
    let snow_sun = [0.92, 0.95, 0.98];
    let snow_cool = [0.81, 0.87, 0.94];
    let snow_peak = [0.96, 0.98, 1.00];
    let forest_snow = [0.64, 0.72, 0.69];
    let tundra_rock = [0.40, 0.44, 0.49];
    let granite_dark = [0.27, 0.30, 0.35];
    let road_gravel = [0.33, 0.33, 0.34];
    let road_slush = [0.54, 0.57, 0.61];
    let shore_pebble = [0.48, 0.53, 0.57];
    let riverbed = [0.18, 0.27, 0.34];

    // Base snow color varies gently with cool drift shadows and altitude.
    let mut col = lerp_color(snow_cool, snow_sun, 0.52 + 0.35 * macro_var + 0.18 * grain);

    // High peaks are brighter wind-scoured snow.
    let peak_t = smoothstep(11.0, 22.0, h);
    col = lerp_color(col, snow_peak, peak_t * 0.7);

    // Forest floor beneath pines has hints of muted mossy lichen showing through snow.
    let forest_t = smoothstep(0.32, 0.85, forest) * (1.0 - smoothstep(8.5, 13.0, h));
    col = lerp_color(col, forest_snow, forest_t * 0.55);

    // Steep slopes expose Nordic granite & slate cliffs.
    let rock_t = smoothstep(0.28, 0.56, slope) * smoothstep(2.0, 5.5, h + 1.8);
    let cliff_t = smoothstep(0.50, 0.88, slope);
    col = lerp_color(col, tundra_rock, rock_t * 0.88);
    col = lerp_color(col, granite_dark, cliff_t * 0.82);

    // Subtle rock dusting on very flat ledges high up stays snowy; steep crevices darken.
    let ledge_snow = smoothstep(0.75, 0.94, normal.y) * smoothstep(7.0, 14.0, h);
    col = lerp_color(col, snow_peak, ledge_snow * 0.6);

    // Plowed rural gravel roads with slushy snowbank shoulders.
    if road > 0.05 && depth < 0.05 {
        let shoulder_t = smoothstep(0.05, 0.42, road);
        let core_t = smoothstep(0.38, 0.78, road);
        col = lerp_color(col, road_slush, shoulder_t * 0.82);
        col = lerp_color(col, road_gravel, core_t * 0.92);
    }

    // Wet frosted shoreline pebbles around lakes and rivers.
    if h < data.water_level + 0.65 && depth <= 0.0 {
        let shore_t = 1.0 - smoothstep(data.water_level + 0.05, data.water_level + 0.65, h);
        col = lerp_color(col, shore_pebble, shore_t * 0.75);
    } else if depth > 0.0 {
        let bed_t = smoothstep(0.0, 2.2, depth);
        col = lerp_color(shore_pebble, riverbed, bed_t);
    }

    // Gentle facet shading nuance from grain.
    let lift = 1.0 + grain * 0.025;
    srgb(
        (col[0] * lift).clamp(0.0, 1.0),
        (col[1] * lift).clamp(0.0, 1.0),
        (col[2] * lift).clamp(0.0, 1.0),
    )
}

/// Build the flat-shaded heightfield terrain mesh.
pub fn build_terrain_mesh(data: &TerrainData) -> Mesh {
    let res = data.resolution;
    let side = res + 1;
    let step = (data.half_extent * 2.0) / res as f32;
    let mut b = MeshBuilder::default();
    b.positions.reserve(res * res * 6);
    b.normals.reserve(res * res * 6);
    b.colors.reserve(res * res * 6);
    b.indices.reserve(res * res * 6);

    for iz in 0..res {
        let z0 = -data.half_extent + iz as f32 * step;
        let z1 = z0 + step;
        for ix in 0..res {
            let x0 = -data.half_extent + ix as f32 * step;
            let x1 = x0 + step;

            let p00 = Vec3::new(x0, data.heights[iz * side + ix], z0);
            let p10 = Vec3::new(x1, data.heights[iz * side + ix + 1], z0);
            let p01 = Vec3::new(x0, data.heights[(iz + 1) * side + ix], z1);
            let p11 = Vec3::new(x1, data.heights[(iz + 1) * side + ix + 1], z1);

            // Alternate diagonal split across cells for more organic low-poly facets.
            let flip = (ix + iz) % 2 == 1;
            let tris = if flip {
                [(p00, p01, p11), (p00, p11, p10)]
            } else {
                [(p00, p01, p10), (p10, p01, p11)]
            };
            for (v0, v1, v2) in tris {
                let n = (v1 - v0).cross(v2 - v0).normalize_or_zero();
                let center = (v0 + v1 + v2) / 3.0;
                let color = finland_facet_color(data, center, n);
                b.push_tri(v0, v1, v2, color);
            }
        }
    }
    b.build()
}

/// Build the dark overlay for terrain that is outside every friendly
/// sensor's current coverage. The grid uses the terrain's triangle layout
/// so the overlay follows slopes, water, and bridges without z-fighting.
pub fn build_fog_mesh(data: &TerrainData, sensors: &[(Vec3, f32)]) -> Mesh {
    let res = data.resolution;
    let step = (data.half_extent * 2.0) / res as f32;
    let lift = 0.10;
    let fade_width = step * 1.5;
    let mut b = MeshBuilder::default();

    let fog_alpha = |position: Vec3| {
        sensors.iter().fold(1.0f32, |fog, (sensor, radius)| {
            let dx = position.x - sensor.x;
            let dz = position.z - sensor.z;
            let t = ((dx * dx + dz * dz).sqrt() - radius) / fade_width;
            let t = t.clamp(0.0, 1.0);
            fog.min(t * t * (3.0 - 2.0 * t))
        })
    };

    for iz in 0..res {
        let z0 = -data.half_extent + iz as f32 * step;
        let z1 = z0 + step;
        for ix in 0..res {
            let x0 = -data.half_extent + ix as f32 * step;
            let x1 = x0 + step;

            let p00 = Vec3::new(x0, data.surface_y(x0, z0) + lift, z0);
            let p10 = Vec3::new(x1, data.surface_y(x1, z0) + lift, z0);
            let p01 = Vec3::new(x0, data.surface_y(x0, z1) + lift, z1);
            let p11 = Vec3::new(x1, data.surface_y(x1, z1) + lift, z1);

            let flip = (ix + iz) % 2 == 1;
            let tris = if flip {
                [(p00, p01, p11), (p00, p11, p10)]
            } else {
                [(p00, p01, p10), (p10, p01, p11)]
            };
            for (a, c, d) in tris {
                let alpha_a = fog_alpha(a);
                let alpha_c = fog_alpha(c);
                let alpha_d = fog_alpha(d);
                if alpha_a.max(alpha_c).max(alpha_d) > 0.0 {
                    b.push_tri_grad(
                        a,
                        c,
                        d,
                        [1.0, 1.0, 1.0, alpha_a],
                        [1.0, 1.0, 1.0, alpha_c],
                        [1.0, 1.0, 1.0, alpha_d],
                    );
                }
            }
        }
    }
    b.build()
}

/// Build geological cross-section side walls & bottom cap around the diorama slab.
pub fn build_diorama_skirt_mesh(data: &TerrainData) -> Mesh {
    let res = data.resolution;
    let side = res + 1;
    let step = (data.half_extent * 2.0) / res as f32;
    let half = data.half_extent;
    let base_y = data.base_y;

    let snow_rim = srgb(0.84, 0.89, 0.94);
    let frost_soil = srgb(0.32, 0.35, 0.38);
    let bedrock_top = srgb(0.20, 0.23, 0.27);
    let bedrock_deep = srgb(0.12, 0.14, 0.18);

    let mut b = MeshBuilder::default();

    let emit_wall_segment = |b: &mut MeshBuilder, a_top: Vec3, b_top: Vec3| {
        let rim_h = 0.75;
        let soil_h = 2.4;
        let a_rim = Vec3::new(a_top.x, (a_top.y - rim_h).max(base_y), a_top.z);
        let b_rim = Vec3::new(b_top.x, (b_top.y - rim_h).max(base_y), b_top.z);
        let a_soil = Vec3::new(a_top.x, (a_top.y - soil_h).max(base_y), a_top.z);
        let b_soil = Vec3::new(b_top.x, (b_top.y - soil_h).max(base_y), b_top.z);
        let a_bot = Vec3::new(a_top.x, base_y, a_top.z);
        let b_bot = Vec3::new(b_top.x, base_y, b_top.z);

        // Snow/frost rim strip.
        b.push_quad(a_rim, b_rim, b_top, a_top, snow_rim);
        // Frozen subsoil strip.
        b.push_quad(a_soil, b_soil, b_rim, a_rim, frost_soil);
        // Stratified dark granite bedrock down to the slab base.
        b.push_tri_grad(
            a_bot,
            b_bot,
            b_soil,
            bedrock_deep,
            bedrock_deep,
            bedrock_top,
        );
        b.push_tri_grad(
            a_bot,
            b_soil,
            a_soil,
            bedrock_deep,
            bedrock_top,
            bedrock_top,
        );
    };

    // South edge (+Z, outward normal +Z).
    for ix in 0..res {
        let x0 = -half + ix as f32 * step;
        let x1 = x0 + step;
        let a = Vec3::new(x0, data.heights[res * side + ix], half);
        let c = Vec3::new(x1, data.heights[res * side + ix + 1], half);
        emit_wall_segment(&mut b, a, c);
    }
    // North edge (-Z, outward normal -Z).
    for ix in 0..res {
        let x0 = -half + ix as f32 * step;
        let x1 = x0 + step;
        let a = Vec3::new(x1, data.heights[ix + 1], -half);
        let c = Vec3::new(x0, data.heights[ix], -half);
        emit_wall_segment(&mut b, a, c);
    }
    // East edge (+X, outward normal +X).
    for iz in 0..res {
        let z0 = -half + iz as f32 * step;
        let z1 = z0 + step;
        let a = Vec3::new(half, data.heights[(iz + 1) * side + res], z1);
        let c = Vec3::new(half, data.heights[iz * side + res], z0);
        emit_wall_segment(&mut b, a, c);
    }
    // West edge (-X, outward normal -X).
    for iz in 0..res {
        let z0 = -half + iz as f32 * step;
        let z1 = z0 + step;
        let a = Vec3::new(-half, data.heights[iz * side], z0);
        let c = Vec3::new(-half, data.heights[(iz + 1) * side], z1);
        emit_wall_segment(&mut b, a, c);
    }

    // Bottom cap.
    let c00 = Vec3::new(-half, base_y, -half);
    let c10 = Vec3::new(half, base_y, -half);
    let c11 = Vec3::new(half, base_y, half);
    let c01 = Vec3::new(-half, base_y, half);
    b.push_quad(c00, c10, c11, c01, bedrock_deep);

    b.build()
}

/// Build the water & frosted shore-ice mesh at `data.water_level`, including
/// cutaway side walls where rivers cross the edge of the diorama slab.
pub fn build_water_mesh(data: &TerrainData) -> Mesh {
    let res = data.resolution;
    let side = res + 1;
    let step = (data.half_extent * 2.0) / res as f32;
    let half = data.half_extent;
    let wl = data.water_level;

    let shallow_ice = [0.68, 0.84, 0.91];
    let mid_water = [0.24, 0.50, 0.64];
    let deep_water = [0.12, 0.30, 0.44];

    let mut b = MeshBuilder::default();

    for iz in 0..res {
        let z0 = -half + iz as f32 * step;
        let z1 = z0 + step;
        for ix in 0..res {
            let x0 = -half + ix as f32 * step;
            let x1 = x0 + step;

            let h00 = data.heights[iz * side + ix];
            let h10 = data.heights[iz * side + ix + 1];
            let h01 = data.heights[(iz + 1) * side + ix];
            let h11 = data.heights[(iz + 1) * side + ix + 1];

            // Emit only cells that actually touch water (with a slight shore overlap).
            if h00.min(h10).min(h01).min(h11) > wl + 0.08 {
                continue;
            }

            let color_at = |h: f32| {
                let d = (wl - h).max(0.0);
                if d < 0.7 {
                    let t = smoothstep(0.0, 0.7, d);
                    let rgb = lerp_color(shallow_ice, mid_water, t);
                    srgba(rgb[0], rgb[1], rgb[2], 0.82 + 0.08 * t)
                } else {
                    let t = smoothstep(0.7, 2.8, d);
                    let rgb = lerp_color(mid_water, deep_water, t);
                    srgba(rgb[0], rgb[1], rgb[2], 0.90 + 0.05 * t)
                }
            };

            let p00 = Vec3::new(x0, wl, z0);
            let p10 = Vec3::new(x1, wl, z0);
            let p01 = Vec3::new(x0, wl, z1);
            let p11 = Vec3::new(x1, wl, z1);

            let c00 = color_at(h00);
            let c10 = color_at(h10);
            let c01 = color_at(h01);
            let c11 = color_at(h11);

            b.push_tri_grad(p00, p01, p11, c00, c01, c11);
            b.push_tri_grad(p00, p11, p10, c00, c11, c10);
        }
    }

    // Water cross-section caps along the diorama boundary where rivers exit.
    let edge_water = srgba(0.16, 0.42, 0.56, 0.85);
    let emit_water_wall =
        |b: &mut MeshBuilder, a_x: f32, a_z: f32, a_h: f32, c_x: f32, c_z: f32, c_h: f32| {
            if a_h >= wl && c_h >= wl {
                return;
            }
            let ab = Vec3::new(a_x, a_h.min(wl), a_z);
            let at = Vec3::new(a_x, wl, a_z);
            let cb = Vec3::new(c_x, c_h.min(wl), c_z);
            let ct = Vec3::new(c_x, wl, c_z);
            b.push_quad(ab, cb, ct, at, edge_water);
        };

    for ix in 0..res {
        let x0 = -half + ix as f32 * step;
        let x1 = x0 + step;
        // South
        emit_water_wall(
            &mut b,
            x0,
            half,
            data.heights[res * side + ix],
            x1,
            half,
            data.heights[res * side + ix + 1],
        );
        // North
        emit_water_wall(
            &mut b,
            x1,
            -half,
            data.heights[ix + 1],
            x0,
            -half,
            data.heights[ix],
        );
    }
    for iz in 0..res {
        let z0 = -half + iz as f32 * step;
        let z1 = z0 + step;
        // East
        emit_water_wall(
            &mut b,
            half,
            z1,
            data.heights[(iz + 1) * side + res],
            half,
            z0,
            data.heights[iz * side + res],
        );
        // West
        emit_water_wall(
            &mut b,
            -half,
            z0,
            data.heights[iz * side],
            -half,
            z1,
            data.heights[(iz + 1) * side],
        );
    }

    b.build()
}

/// Build a single batched mesh containing all snow-laden Nordic spruce/pine trees.
pub fn build_forest_mesh(data: &TerrainData) -> Mesh {
    let mut b = MeshBuilder::default();
    let bark = srgb(0.24, 0.18, 0.14);
    let snow_cap = [0.91, 0.95, 0.98];

    for tree in &data.trees {
        let base = tree.position;
        let h = tree.height;
        let r = tree.radius;
        let (sy, cy) = tree.yaw.sin_cos();

        let rot = |lx: f32, lz: f32| -> (f32, f32) { (lx * cy - lz * sy, lx * sy + lz * cy) };

        // Tapered square-ish trunk.
        let trunk_h = h * 0.28;
        let tr = (r * 0.16).max(0.08);
        let sides_t = 5usize;
        for i in 0..sides_t {
            let a0 = i as f32 / sides_t as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / sides_t as f32 * std::f32::consts::TAU;
            let (x0, z0) = rot(a0.cos() * tr, a0.sin() * tr);
            let (x1, z1) = rot(a1.cos() * tr, a1.sin() * tr);
            let v00 = base + Vec3::new(x0, 0.0, z0);
            let v10 = base + Vec3::new(x1, 0.0, z1);
            let v11 = base + Vec3::new(x1 * 0.72, trunk_h, z1 * 0.72);
            let v01 = base + Vec3::new(x0 * 0.72, trunk_h, z0 * 0.72);
            b.push_quad(v00, v01, v11, v10, bark);
        }

        // 3 stacked hexagonal spruce tiers with rich green undersides and snowy upper faces.
        let needle_base = [
            (0.14 + tree.shade).clamp(0.06, 0.30),
            (0.29 + tree.shade).clamp(0.14, 0.44),
            (0.23 + tree.shade).clamp(0.10, 0.38),
        ];
        let tiers = [
            (0.20 * h, 0.56 * h, r * 1.02),
            (0.42 * h, 0.79 * h, r * 0.80),
            (0.64 * h, 1.00 * h, r * 0.54),
        ];
        let segs = 6usize;
        for (ti, (y_bot, y_top, tr_rad)) in tiers.iter().enumerate() {
            let apex = base + Vec3::new(0.0, *y_top, 0.0);
            let tier_snow = (tree.snow_amount * (0.48 + ti as f32 * 0.22)).clamp(0.0, 0.92);
            let top_rgb = lerp_color(needle_base, snow_cap, tier_snow);
            let under_rgb = lerp_color(needle_base, [0.09, 0.19, 0.16], 0.35);
            let top_col = srgb(top_rgb[0], top_rgb[1], top_rgb[2]);
            let under_col = srgb(under_rgb[0], under_rgb[1], under_rgb[2]);

            let yaw_off = ti as f32 * 0.52;
            for i in 0..segs {
                let a0 = yaw_off + i as f32 / segs as f32 * std::f32::consts::TAU;
                let a1 = yaw_off + (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
                let (x0, z0) = rot(a0.cos() * tr_rad, a0.sin() * tr_rad);
                let (x1, z1) = rot(a1.cos() * tr_rad, a1.sin() * tr_rad);
                let p0 = base + Vec3::new(x0, *y_bot, z0);
                let p1 = base + Vec3::new(x1, *y_bot, z1);
                let center_bot = base + Vec3::new(0.0, *y_bot, 0.0);

                // Side conical face blended with snow on upper portion.
                let snow_col = lerp_color(needle_base, snow_cap, (tier_snow + 0.18).min(0.96));
                let s_apex = srgb(snow_col[0], snow_col[1], snow_col[2]);
                b.push_tri_grad(p1, p0, apex, top_col, top_col, s_apex);
                // Bottom cap so angled isometric camera sees solid branch undersides.
                b.push_tri(p0, p1, center_bot, under_col);
            }
        }
    }

    b.build()
}

/// Build a single batched mesh containing all snow-dusted Nordic granite boulders.
pub fn build_rocks_mesh(data: &TerrainData) -> Mesh {
    let mut b = MeshBuilder::default();
    let snow_rgb = [0.89, 0.93, 0.97];

    // Simple low-poly octahedron-like boulder template (6 vertices, 8 triangles).
    let verts = [
        Vec3::new(0.0, 0.95, 0.0),
        Vec3::new(0.85, 0.15, 0.0),
        Vec3::new(0.0, 0.08, 0.88),
        Vec3::new(-0.82, 0.18, 0.0),
        Vec3::new(0.0, 0.12, -0.84),
        Vec3::new(0.0, -0.6, 0.0),
    ];
    let faces = [
        (0, 2, 1),
        (0, 3, 2),
        (0, 4, 3),
        (0, 1, 4),
        (5, 1, 2),
        (5, 2, 3),
        (5, 3, 4),
        (5, 4, 1),
    ];

    for rock in &data.rocks {
        let (sy, cy) = rock.yaw.sin_cos();
        let xform = |v: Vec3| -> Vec3 {
            let sx = v.x * rock.scale.x;
            let sy_v = v.y * rock.scale.y;
            let sz = v.z * rock.scale.z;
            rock.position + Vec3::new(sx * cy - sz * sy, sy_v, sx * sy + sz * cy)
        };
        let granite = [
            (0.37 + rock.shade).clamp(0.22, 0.55),
            (0.40 + rock.shade).clamp(0.24, 0.58),
            (0.45 + rock.shade).clamp(0.28, 0.62),
        ];
        for (i0, i1, i2) in faces {
            let a = xform(verts[i0]);
            let c = xform(verts[i1]);
            let d = xform(verts[i2]);
            let n = (c - a).cross(d - a).normalize_or_zero();
            let snow_t = smoothstep(0.45, 0.85, n.y);
            let rgb = lerp_color(granite, snow_rgb, snow_t * 0.85);
            b.push_tri(a, c, d, srgb(rgb[0], rgb[1], rgb[2]));
        }
    }

    b.build()
}

/// Build low-poly Nordic timber-and-stone bridges over every road-river crossing.
pub fn build_bridges_mesh(data: &TerrainData) -> Mesh {
    let mut b = MeshBuilder::default();
    let stone = srgb(0.34, 0.36, 0.40);
    let stone_top = srgb(0.58, 0.62, 0.66);
    let deck = srgb(0.30, 0.25, 0.21);
    let deck_top = srgb(0.42, 0.36, 0.31);
    let rail = srgb(0.22, 0.20, 0.18);
    let rail_snow = srgb(0.86, 0.90, 0.94);

    for bridge in &data.bridges {
        let fwd = Vec3::new(bridge.direction.x, 0.0, bridge.direction.y).normalize_or(Vec3::X);
        let right = fwd.cross(Vec3::Y).normalize_or(Vec3::Z);
        let c = Vec3::new(bridge.center.x, bridge.deck_y, bridge.center.y);

        // Main deck slab.
        b.push_box(
            c,
            Vec3::new(bridge.length, 0.45, bridge.width),
            fwd,
            deck,
            deck_top,
        );

        // Stone abutments anchored into both banks down below water level.
        for side in [-1.0f32, 1.0] {
            let abut_pos = c + fwd * (side * (bridge.length * 0.44)) - Vec3::Y * 1.1;
            b.push_box(
                abut_pos,
                Vec3::new(1.5, 2.3, bridge.width + 0.6),
                fwd,
                stone,
                stone_top,
            );
        }

        // Guardrails with light snow dusting along both sides.
        for side in [-1.0f32, 1.0] {
            let rail_pos = c + right * (side * (bridge.width * 0.46)) + Vec3::Y * 0.56;
            b.push_box(
                rail_pos,
                Vec3::new(bridge.length, 0.24, 0.22),
                fwd,
                rail,
                rail_snow,
            );
            // Vertical railing posts.
            let posts = 5usize;
            for i in 0..posts {
                let t = i as f32 / (posts - 1) as f32 - 0.5;
                let post_pos = c
                    + fwd * (t * (bridge.length - 0.8))
                    + right * (side * (bridge.width * 0.46))
                    + Vec3::Y * 0.34;
                b.push_box(post_pos, Vec3::new(0.24, 0.55, 0.24), fwd, rail, rail_snow);
            }
        }
    }

    b.build()
}

/// Build a terrain-hugging amber ribbon along `front_x` from `-extent` to `+extent`.
pub fn build_front_line_mesh(data: &TerrainData, front_x: f32, extent: f32) -> Mesh {
    let mut b = MeshBuilder::default();
    let half_w = 0.38;
    let segments = 96usize;
    let amber = srgb(0.96, 0.76, 0.34);

    for i in 0..segments {
        let z0 = -extent + (i as f32 / segments as f32) * extent * 2.0;
        let z1 = -extent + ((i + 1) as f32 / segments as f32) * extent * 2.0;
        let y0 = data.surface_y(front_x, z0) + 0.16;
        let y1 = data.surface_y(front_x, z1) + 0.16;

        let p00 = Vec3::new(front_x - half_w, y0, z0);
        let p10 = Vec3::new(front_x + half_w, y0, z0);
        let p01 = Vec3::new(front_x - half_w, y1, z1);
        let p11 = Vec3::new(front_x + half_w, y1, z1);
        b.push_quad(p00, p01, p11, p10, amber);
    }

    b.build()
}
