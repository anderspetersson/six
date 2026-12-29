//! Procedural terrain generation with selectable map styles (issue #22).
//!
//! Replaces streamed `bevytiles` maps with crisp, deterministic, flat-shaded
//! 3D diorama terrain. Gameplay coordinates live directly in world metres
//! centered at `(0, 0)`: `x` east, `z` south (north is `-Z`), `y` elevation.
//!
//! Currently implemented map style:
//! - [`MapStyle::Finland`]: dense boreal spruce/pine forests, a few sparse
//!   plowed gravel roads with bridges, snow-capped mountains/fells, lots of
//!   snow, and organic lakes and meandering rivers.

pub mod finland;
pub mod mesh;
pub mod noise;

use bevy::prelude::*;

/// Selectable terrain biome/region styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapStyle {
    #[default]
    Finland,
}

/// Default half-width/half-length of the generated diorama slab in metres.
pub const DEFAULT_TERRAIN_HALF_EXTENT: f32 = 96.0;

impl MapStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Finland => "FINLAND",
        }
    }
}

/// Configuration for procedural terrain generation.
#[derive(Resource, Debug, Clone)]
pub struct TerrainConfig {
    pub style: MapStyle,
    pub seed: u64,
    /// Half-width/half-length of the generated diorama slab in metres.
    pub half_extent: f32,
    /// Number of grid cells along each axis (`resolution + 1` height samples).
    pub resolution: usize,
}

impl Default for TerrainConfig {
    fn default() -> Self {
        Self {
            style: MapStyle::Finland,
            seed: 1939_0022,
            half_extent: DEFAULT_TERRAIN_HALF_EXTENT,
            resolution: 144,
        }
    }
}

/// Logical surface classification used by tests and gameplay queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Biome {
    DeepWater,
    ShallowWater,
    Shore,
    Road,
    ForestFloor,
    SnowField,
    TundraRock,
    MountainCliff,
    MountainPeak,
}

/// An organic lake basin carved beneath `water_level`.
#[derive(Debug, Clone)]
pub struct Lake {
    pub center: Vec2,
    pub radii: Vec2,
    pub rotation: f32,
    pub depth: f32,
}

/// A bridge automatically placed where a road crosses a river.
#[derive(Debug, Clone)]
pub struct Bridge {
    pub center: Vec2,
    pub direction: Vec2,
    pub length: f32,
    pub width: f32,
    pub deck_y: f32,
}

/// Placement metadata for a single snow-laden boreal spruce/pine tree.
#[derive(Debug, Clone)]
pub struct TreeInstance {
    pub position: Vec3,
    pub height: f32,
    pub radius: f32,
    pub yaw: f32,
    pub snow_amount: f32,
    pub shade: f32,
}

/// Placement metadata for a single Nordic granite boulder.
#[derive(Debug, Clone)]
pub struct RockInstance {
    pub position: Vec3,
    pub scale: Vec3,
    pub yaw: f32,
    pub shade: f32,
}

/// Generated heightfield, masks, and feature placements for the active map.
#[derive(Resource, Debug, Clone)]
pub struct TerrainData {
    pub style: MapStyle,
    pub seed: u64,
    pub half_extent: f32,
    pub resolution: usize,
    pub water_level: f32,
    pub base_y: f32,
    pub heights: Vec<f32>,
    pub road_mask: Vec<f32>,
    pub forest_mask: Vec<f32>,
    pub rivers: Vec<Vec<Vec2>>,
    pub lakes: Vec<Lake>,
    pub roads: Vec<Vec<Vec2>>,
    pub bridges: Vec<Bridge>,
    pub trees: Vec<TreeInstance>,
    pub rocks: Vec<RockInstance>,
}

/// Handle and cached sensor coverage for the dynamic fog-of-war mesh.
#[derive(Resource)]
pub struct FogOfWar {
    mesh: Handle<Mesh>,
    last_sensors: Vec<(Vec3, f32)>,
}

/// Marker for the terrain overlay that darkens areas outside sensor coverage.
#[derive(Component)]
pub struct FogOverlay;

impl TerrainData {
    /// Generate terrain deterministically for the given configuration.
    pub fn generate(config: &TerrainConfig) -> Self {
        match config.style {
            MapStyle::Finland => finland::generate(config),
        }
    }

    /// Pan/camera bounds covering the generated diorama: `(min_xz, max_xz)`.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        (
            Vec2::splat(-self.half_extent),
            Vec2::splat(self.half_extent),
        )
    }

    /// Bilinear sample helper for any `(resolution + 1)^2` grid array.
    fn sample_grid(&self, grid: &[f32], x: f32, z: f32) -> f32 {
        let res = self.resolution;
        let side = res + 1;
        let span = self.half_extent * 2.0;
        let gx = ((x + self.half_extent) / span * res as f32).clamp(0.0, res as f32);
        let gz = ((z + self.half_extent) / span * res as f32).clamp(0.0, res as f32);

        let ix0 = (gx.floor() as usize).min(res - 1);
        let iz0 = (gz.floor() as usize).min(res - 1);
        let ix1 = ix0 + 1;
        let iz1 = iz0 + 1;
        let tx = gx - ix0 as f32;
        let tz = gz - iz0 as f32;

        let v00 = grid[iz0 * side + ix0];
        let v10 = grid[iz0 * side + ix1];
        let v01 = grid[iz1 * side + ix0];
        let v11 = grid[iz1 * side + ix1];

        let top = v00 + (v10 - v00) * tx;
        let bot = v01 + (v11 - v01) * tx;
        top + (bot - top) * tz
    }

    /// Exact terrain bed elevation at `(x, z)` (below `water_level` inside lakes/rivers).
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        self.sample_grid(&self.heights, x, z)
    }

    /// Walkable/visible surface height at `(x, z)` (clamped up to `water_level` over water
    /// and raised to bridge deck height when directly on a bridge).
    pub fn surface_y(&self, x: f32, z: f32) -> f32 {
        let mut y = self.height_at(x, z).max(self.water_level);
        let p = Vec2::new(x, z);
        for bridge in &self.bridges {
            let local = p - bridge.center;
            let fwd = bridge.direction;
            let right = Vec2::new(-fwd.y, fwd.x);
            let along = local.dot(fwd).abs();
            let across = local.dot(right).abs();
            if along <= bridge.length * 0.5 && across <= bridge.width * 0.55 {
                y = y.max(bridge.deck_y + 0.22);
            }
        }
        y
    }

    /// Approximate unit surface normal at `(x, z)` via central finite differences.
    pub fn normal_at(&self, x: f32, z: f32) -> Vec3 {
        let eps = (self.half_extent * 2.0) / self.resolution as f32;
        let h_l = self.height_at(x - eps, z);
        let h_r = self.height_at(x + eps, z);
        let h_d = self.height_at(x, z - eps);
        let h_u = self.height_at(x, z + eps);
        Vec3::new(h_l - h_r, 2.0 * eps, h_d - h_u).normalize_or(Vec3::Y)
    }

    /// Steepness metric `0.0` (flat) to `~2.0` (vertical cliff).
    pub fn slope_at(&self, x: f32, z: f32) -> f32 {
        let n = self.normal_at(x, z);
        (1.0 - n.y.clamp(0.0, 1.0)) * 2.0
    }

    /// Road mask in `[0.0, 1.0]`.
    pub fn road_at(&self, x: f32, z: f32) -> f32 {
        self.sample_grid(&self.road_mask, x, z)
    }

    /// Boreal forest density mask in `[0.0, 1.0]`.
    pub fn forest_at(&self, x: f32, z: f32) -> f32 {
        self.sample_grid(&self.forest_mask, x, z)
    }

    /// Biome classification at `(x, z)`.
    pub fn biome_at(&self, x: f32, z: f32) -> Biome {
        let h = self.height_at(x, z);
        let slope = self.slope_at(x, z);
        let road = self.road_at(x, z);
        let forest = self.forest_at(x, z);
        finland::classify_biome(h, self.water_level, slope, road, forest)
    }

    /// Intersect a camera ray `(origin, dir)` with the terrain/water surface
    /// using coarse raymarching followed by binary refinement for crisp picking
    /// under orthographic isometric projection.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<Vec3> {
        let dir = dir.normalize_or_zero();
        if dir == Vec3::ZERO {
            return None;
        }
        let step = 1.5f32;
        let mut prev_t = 0.0f32;
        let mut prev_diff = origin.y - self.surface_y(origin.x, origin.z);
        let mut t = step;
        while t <= max_dist {
            let p = origin + dir * t;
            if p.x.abs() <= self.half_extent && p.z.abs() <= self.half_extent {
                let diff = p.y - self.surface_y(p.x, p.z);
                if diff <= 0.0 && prev_diff > 0.0 {
                    // Binary refinement inside [prev_t, t].
                    let mut lo = prev_t;
                    let mut hi = t;
                    for _ in 0..10 {
                        let mid = (lo + hi) * 0.5;
                        let mp = origin + dir * mid;
                        if mp.y - self.surface_y(mp.x, mp.z) > 0.0 {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    let hit = origin + dir * ((lo + hi) * 0.5);
                    return Some(Vec3::new(hit.x, self.surface_y(hit.x, hit.z), hit.z));
                }
                prev_diff = diff;
            }
            prev_t = t;
            t += step;
        }
        // Fallback: intersect average ground plane if the ray grazes just outside the slab.
        if dir.y.abs() > 1e-5 {
            let plane_t = (2.0 - origin.y) / dir.y;
            if plane_t >= 0.0 {
                let p = origin + dir * plane_t;
                return Some(Vec3::new(p.x, self.surface_y(p.x, p.z), p.z));
            }
        }
        None
    }
}

/// An entity riding the terrain surface: its `y` tracks `surface_y(x, z) + offset`.
#[derive(Component)]
pub struct GroundAnchored {
    pub offset: f32,
}

/// Generate the terrain data resource and spawn all 3D diorama meshes at startup.
pub fn setup_terrain(
    mut commands: Commands,
    config: Res<TerrainConfig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let data = TerrainData::generate(&config);

    // Matte snow/rock/forest terrain material using vertex colors.
    let terrain_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.94,
        metallic: 0.0,
        reflectance: 0.25,
        ..default()
    });

    let skirt_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.96,
        metallic: 0.0,
        ..default()
    });

    let water_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.14,
        metallic: 0.08,
        reflectance: 0.65,
        ..default()
    });

    let forest_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.90,
        metallic: 0.0,
        ..default()
    });

    let rock_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.92,
        metallic: 0.02,
        ..default()
    });

    let bridge_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        metallic: 0.05,
        ..default()
    });

    let fog_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.018, 0.027, 0.044, 0.62),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });

    let fog_mesh = meshes.add(mesh::build_fog_mesh(&data, &[]));
    commands.spawn((
        Name::new("Fog of War"),
        FogOverlay,
        Visibility::Hidden,
        Mesh3d(fog_mesh.clone()),
        MeshMaterial3d(fog_mat),
        Transform::IDENTITY,
    ));
    commands.insert_resource(FogOfWar {
        mesh: fog_mesh,
        last_sensors: Vec::new(),
    });

    commands.spawn((
        Name::new("TerrainSurface"),
        Mesh3d(meshes.add(mesh::build_terrain_mesh(&data))),
        MeshMaterial3d(terrain_mat),
        Transform::IDENTITY,
    ));

    commands.spawn((
        Name::new("TerrainDioramaSkirt"),
        Mesh3d(meshes.add(mesh::build_diorama_skirt_mesh(&data))),
        MeshMaterial3d(skirt_mat),
        Transform::IDENTITY,
    ));

    commands.spawn((
        Name::new("TerrainWater"),
        Mesh3d(meshes.add(mesh::build_water_mesh(&data))),
        MeshMaterial3d(water_mat),
        Transform::IDENTITY,
    ));

    commands.spawn((
        Name::new("TerrainForest"),
        Mesh3d(meshes.add(mesh::build_forest_mesh(&data))),
        MeshMaterial3d(forest_mat),
        Transform::IDENTITY,
    ));

    commands.spawn((
        Name::new("TerrainRocks"),
        Mesh3d(meshes.add(mesh::build_rocks_mesh(&data))),
        MeshMaterial3d(rock_mat),
        Transform::IDENTITY,
    ));

    if !data.bridges.is_empty() {
        commands.spawn((
            Name::new("TerrainBridges"),
            Mesh3d(meshes.add(mesh::build_bridges_mesh(&data))),
            MeshMaterial3d(bridge_mat),
            Transform::IDENTITY,
        ));
    }

    commands.insert_resource(data);
}

/// Refresh the fog mesh when a sensor moves or its upgraded range changes.
/// The mask stays hidden on the main menu, then darkens every uncovered area
/// while the map is open.
pub fn sync_fog_of_war(
    screen: Res<State<super::GameScreen>>,
    terrain: Res<TerrainData>,
    research: Res<super::research::ResearchState>,
    friendly_units: Query<&Transform, (With<super::world::Squad>, Without<super::world::Dead>)>,
    mut fog: ResMut<FogOfWar>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut overlays: Query<&mut Visibility, With<FogOverlay>>,
) {
    let visible = *screen.get() != super::GameScreen::MainMenu;
    for mut visibility in &mut overlays {
        *visibility = if visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    let radius = super::tactical::optical_sensor_range(&research);
    let mut coverage: Vec<(Vec3, f32)> = friendly_units
        .iter()
        .map(|transform| {
            (
                Vec3::new(transform.translation.x, 0.0, transform.translation.z),
                radius,
            )
        })
        .collect();
    coverage.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(a.z.total_cmp(&b.z)));
    if coverage == fog.last_sensors {
        return;
    }

    if let Some(mut mesh) = meshes.get_mut(&fog.mesh) {
        *mesh = mesh::build_fog_mesh(&terrain, &coverage);
        fog.last_sensors = coverage;
    }
}

/// Lift moving (or newly spawned) `GroundAnchored` entities onto the
/// generated terrain/water surface. Static entities are skipped after
/// initial anchoring because of `Changed<Transform>` and the epsilon guard.
pub fn anchor_to_terrain(
    terrain: Res<TerrainData>,
    mut entities: Query<(&GroundAnchored, &mut Transform), Changed<Transform>>,
) {
    for (anchored, mut transform) in entities.iter_mut() {
        let target_y =
            terrain.surface_y(transform.translation.x, transform.translation.z) + anchored.offset;
        if (transform.translation.y - target_y).abs() > 1e-4 {
            transform.translation.y = target_y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::world::{HQ_POS, SQUAD_STARTS};

    fn finland_data() -> TerrainData {
        TerrainData::generate(&TerrainConfig::default())
    }

    #[test]
    fn generation_is_deterministic_per_seed() {
        let a = TerrainData::generate(&TerrainConfig::default());
        let b = TerrainData::generate(&TerrainConfig::default());
        assert_eq!(a.heights, b.heights);
        assert_eq!(a.trees.len(), b.trees.len());
        assert_eq!(a.roads.len(), b.roads.len());
        assert_eq!(a.rivers.len(), b.rivers.len());

        let other = TerrainData::generate(&TerrainConfig {
            seed: 9999,
            ..Default::default()
        });
        assert_ne!(a.heights, other.heights);
    }

    #[test]
    fn finland_has_snow_mountains_water_roads_and_forests() {
        let data = finland_data();
        assert_eq!(data.style, MapStyle::Finland);

        let side = data.resolution + 1;
        let mut water_cells = 0usize;
        let mut land_cells = 0usize;
        let mut snow_cells = 0usize;
        let mut rock_or_cliff_cells = 0usize;
        let mut road_cells = 0usize;
        let mut max_h = f32::NEG_INFINITY;
        let mut min_h = f32::INFINITY;
        let step = (data.half_extent * 2.0) / data.resolution as f32;

        for iz in 0..side {
            let z = -data.half_extent + iz as f32 * step;
            for ix in 0..side {
                let x = -data.half_extent + ix as f32 * step;
                let h = data.height_at(x, z);
                max_h = max_h.max(h);
                min_h = min_h.min(h);
                match data.biome_at(x, z) {
                    Biome::DeepWater | Biome::ShallowWater => water_cells += 1,
                    Biome::SnowField | Biome::MountainPeak => {
                        land_cells += 1;
                        snow_cells += 1;
                    }
                    Biome::ForestFloor => {
                        land_cells += 1;
                        // Finnish forest floor is snow-covered as well.
                        snow_cells += 1;
                    }
                    Biome::MountainCliff | Biome::TundraRock => {
                        land_cells += 1;
                        rock_or_cliff_cells += 1;
                    }
                    Biome::Road => {
                        land_cells += 1;
                        road_cells += 1;
                    }
                    Biome::Shore => {
                        land_cells += 1;
                    }
                }
            }
        }

        // Lots of snow: majority of all land cells are snow-covered.
        let snow_ratio = snow_cells as f32 / land_cells as f32;
        assert!(
            snow_ratio > 0.72,
            "expected lots of snow (>72%), got {:.1}%",
            snow_ratio * 100.0
        );

        // Mountains: tall peaks and rocky/cliff terrain present.
        assert!(max_h > 18.0, "expected mountains >18 m, got {max_h}");
        assert!(
            rock_or_cliff_cells > 250,
            "expected exposed mountain rock/cliffs, got {rock_or_cliff_cells}"
        );

        // Lakes and rivers: recessed below water level, multiple distinct features.
        assert!(min_h < data.water_level - 1.5, "min_h = {min_h}");
        assert!(data.lakes.len() >= 2 && data.lakes.len() <= 6);
        assert!(!data.rivers.is_empty() && data.rivers.len() <= 3);
        let water_ratio = water_cells as f32 / (side * side) as f32;
        assert!(
            (0.05..0.28).contains(&water_ratio),
            "expected a few lakes/rivers (5%-28%), got {:.1}%",
            water_ratio * 100.0
        );

        // Few roads: present but sparse.
        let road_ratio = road_cells as f32 / land_cells as f32;
        assert!(data.roads.len() >= 2 && data.roads.len() <= 4);
        assert!(
            (0.01..0.10).contains(&road_ratio),
            "expected few roads (1%-10%), got {:.1}%",
            road_ratio * 100.0
        );
        assert!(
            !data.bridges.is_empty(),
            "expected at least one bridge where a road crosses a river"
        );

        // Forests: hundreds of trees, none in water, none on roads or tactical spawn clearings.
        assert!(
            data.trees.len() >= 500,
            "expected dense forests (>=500 trees), got {}",
            data.trees.len()
        );
        for tree in &data.trees {
            let h = data.height_at(tree.position.x, tree.position.z);
            assert!(
                h >= data.water_level + 0.5,
                "tree spawned too close to water at {:?} (h={h})",
                tree.position
            );
            assert!(
                data.road_at(tree.position.x, tree.position.z) <= 0.05,
                "tree spawned on road at {:?}",
                tree.position
            );
            let p = Vec2::new(tree.position.x, tree.position.z);
            assert!(p.distance(Vec2::new(HQ_POS.x, HQ_POS.z)) >= 7.5);
            for (_, _, _, pos) in SQUAD_STARTS {
                assert!(p.distance(Vec2::new(pos.x, pos.z)) >= 5.0);
            }
        }
    }

    #[test]
    fn meshes_have_valid_attributes_and_no_nans() {
        let data = finland_data();
        for (name, m) in [
            ("terrain", mesh::build_terrain_mesh(&data)),
            ("skirt", mesh::build_diorama_skirt_mesh(&data)),
            ("water", mesh::build_water_mesh(&data)),
            ("forest", mesh::build_forest_mesh(&data)),
            ("rocks", mesh::build_rocks_mesh(&data)),
            ("bridges", mesh::build_bridges_mesh(&data)),
            ("front_line", mesh::build_front_line_mesh(&data, 18.0, 40.0)),
        ] {
            let pos = m
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .expect("positions")
                .as_float3()
                .expect("float3 positions");
            assert!(!pos.is_empty(), "{name} mesh should not be empty");
            for v in pos {
                assert!(v[0].is_finite() && v[1].is_finite() && v[2].is_finite());
            }
            let nrm = m
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .expect("normals")
                .as_float3()
                .expect("float3 normals");
            assert_eq!(nrm.len(), pos.len(), "{name} normals count mismatch");
            assert!(
                m.attribute(Mesh::ATTRIBUTE_COLOR).is_some(),
                "{name} missing vertex colors"
            );
            assert!(m.indices().is_some(), "{name} missing indices");
        }
    }

    #[test]
    fn raycast_hits_surface_accurately() {
        let data = finland_data();
        let target_x = -12.0;
        let target_z = 4.0;
        let target_y = data.surface_y(target_x, target_z);
        let target = Vec3::new(target_x, target_y, target_z);
        let dir = Vec3::new(-1.0, -1.0, -1.0).normalize();
        let origin = target - dir * 180.0;
        let hit = data
            .raycast(origin, dir, 400.0)
            .expect("ray should hit terrain");
        assert!(
            hit.distance(target) < 0.15,
            "expected hit near {target:?}, got {hit:?}"
        );
    }
}
