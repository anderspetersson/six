//! Real terrain from `bevytiles`, anchored at Warsaw (issue #9).
//!
//! Gameplay coordinates stay in metres relative to the anchor: `x` east,
//! `z` south (north is `-Z`, as before). `WorldConfig::from_lat_lon`
//! places the anchor at the origin of user space; `origin_offset`
//! shifts gameplay positions into that user space, so the streamed
//! height grids align with the map. Entities then ride the terrain
//! surface via `GroundAnchored`.
//!
//! Until the height grids arrive, `FALLBACK_GROUND_Y` (Warsaw's
//! elevation) stands in, so the camera and ground clicks use a
//! reasonable height from the first frame.
//!
//! Resolution (issue #10): the camera sits only ~39 m above the
//! terrain, so the default LOD thresholds never reach the default
//! `max_zoom` — the distance test includes the camera's absolute
//! altitude (~152 m), and every threshold below that can never
//! subdivide. `world_config` raises `max_zoom` to 20 and
//! `streaming_config` keeps the deep thresholds above that altitude,
//! so tiles near the camera reach zoom 20 (~23 m tiles, 256 px
//! imagery) instead of zoom ~12 (~6 km tiles).

use bevy::prelude::*;
use bevytiles::config::{StreamingConfig, TerrainAnchor, WorldConfig};
use bevytiles::height::{HeightGrids, ground_height};

/// Warsaw (central), the anchor for the whole map.
pub const ANCHOR_LAT: f64 = 52.2297;
pub const ANCHOR_LON: f64 = 21.0122;

/// Elevation of Warsaw (~113 m). Used for the camera target and ground
/// clicks until the streamed height grids arrive.
pub const FALLBACK_GROUND_Y: f32 = 113.0;

/// The world configuration anchoring user space at Warsaw.
///
/// `max_zoom` is raised above the native terrain zoom (15): imagery
/// still fetches natively at zoom 20, while heightmaps above 15 are
/// synthesized from the native ancestors (see bevytiles' `source`),
/// so the ground near the camera gets ~23 m tiles instead of the
/// ~6 km tiles the default LOD actually reaches.
pub fn world_config() -> WorldConfig {
    let mut world = WorldConfig::from_lat_lon(ANCHOR_LAT, ANCHOR_LON);
    world.max_zoom = 20;
    world
}

/// Terrain texture source (issue #11): shaded-relief topographic tiles
/// from Esri's World Topo Map instead of the plugin default's World
/// Imagery satellite tiles. Heightmaps and normals keep the Terrarium
/// defaults — those are terrain data, not imagery. The template keeps
/// the `:zoom:/:y:/:x:` token order the Esri MapServer expects (same
/// as the imagery default); the service was verified to serve slippy
/// tiles at zooms 9..17.
///
/// `cache_dir` is distinct from the plugin default (`.cache`) on purpose:
/// bevytiles keys its on-disk cache by kind/zoom/x/y only, with no
/// provider component, so reusing the default dir would serve stale
/// World Imagery PNGs cached before the switch on the first load — the
/// game would start on imagery and only switch to topo tiles once new
/// (uncached) tiles were fetched by moving. A provider-specific dir
/// makes every first load fetch the topo source.
pub fn network_config() -> bevytiles::config::NetworkConfig {
    bevytiles::config::NetworkConfig {
        cache_dir: std::path::PathBuf::from("topo-cache"),
        texture_url: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/:zoom:/:y:/:x:"
            .into(),
        ..Default::default()
    }
}

/// Map extent (issue #11): the northernmost point of Finland to the
/// southernmost point of Poland, and the west/east extremes of the two
/// countries. Latitudes/longitudes, converted to game-space metres
/// relative to the Warsaw anchor with the same web-mercator slippy
/// formula `WorldConfig::from_lat_lon` uses — so the bounds are real
/// metres, not a rescaled tactical grid. The tactical gameplay area
/// (world::MAP_EXTENT, ±40 m around Warsaw) is unchanged; only the
/// camera pan bounds grow, and the streamed terrain follows the camera.
pub const NORTH_LAT: f32 = 70.1; // northernmost Finland (North Cape)
pub const SOUTH_LAT: f32 = 49.0; // southernmost Poland
pub const WEST_LON: f32 = 14.0; // westernmost Poland
pub const EAST_LON: f32 = 31.0; // easternmost Finland

/// Slippy tile coordinates for (lat, lon) at `zoom` — the same
/// web-mercator formula `WorldConfig::from_lat_lon` uses for the anchor.
fn slippy_xy(lat: f32, lon: f32, zoom: u8) -> (f32, f32) {
    let n = 2.0f32.powi(zoom as i32);
    let lat_rad = lat.to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f32::consts::PI) / 2.0 * n;
    (x, y)
}

/// Game-space offset (metres, relative to the anchor) of a lat/lon point,
/// using the anchor's tile size — the same way `from_lat_lon` derives
/// `origin_offset`. North is `-Z`, east is `+X`.
pub fn lat_lon_offset(world: &WorldConfig, lat: f32, lon: f32) -> Vec2 {
    let (anchor_x, anchor_z) = slippy_xy(ANCHOR_LAT as f32, ANCHOR_LON as f32, world.base_zoom);
    let (x, z) = slippy_xy(lat, lon, world.base_zoom);
    Vec2::new(
        (x - anchor_x) * world.tile_size,
        (z - anchor_z) * world.tile_size,
    )
}

/// Pan bounds in game space (metres relative to the anchor):
/// `(min, max)` corners covering northernmost Finland to southernmost
/// Poland. The camera clamp keeps the pan target inside these.
pub fn map_bounds(world: &WorldConfig) -> (Vec2, Vec2) {
    let west = lat_lon_offset(world, SOUTH_LAT, WEST_LON).x;
    let east = lat_lon_offset(world, SOUTH_LAT, EAST_LON).x;
    let north = lat_lon_offset(world, NORTH_LAT, ANCHOR_LON as f32).y;
    let south = lat_lon_offset(world, SOUTH_LAT, ANCHOR_LON as f32).y;
    (Vec2::new(west, north), Vec2::new(east, south))
}

/// Streaming policy tuned for a low camera over an 80 m map (issue #10).
///
/// The defaults assume a flying camera kilometres above the ground;
/// here the camera is ~39 m above the terrain (~152 m absolute), so
/// the LOD distance test can never subdivide past a threshold below
/// 152 m. The deep thresholds are raised to 200 m so tiles within
/// ~130 m of the camera reach `max_zoom`, while the coarse thresholds
/// are unchanged, so distant tiles stay coarse and the desired set
/// stays small. `radius` 2 loads only the one base tile containing
/// the camera — one ~48 km tile covers the whole map, and its
/// subdivision supplies the fine detail.
pub fn streaming_config() -> StreamingConfig {
    StreamingConfig {
        radius: 2,
        thresholds: [
            100_000.0, 80_000.0, 40_000.0, 20_000.0, 10_000.0, 5_000.0, 2_500.0, 1_250.0, 625.0,
            312.0, 200.0, 200.0, 200.0, 200.0,
        ],
        update_distance: 500.0,
        max_promotions_per_frame: 32,
    }
}

/// The anchor's position in user space (XZ; `y` is always 0).
pub fn anchor_offset(world: &WorldConfig) -> Vec3 {
    world.origin_offset
}

/// Shift a gameplay position (relative to the anchor) into user space.
pub fn shift(world: &WorldConfig, pos: Vec3) -> Vec3 {
    pos + world.origin_offset
}

/// Terrain height at a user-space position, or `FALLBACK_GROUND_Y`
/// while the height grids are still loading.
pub fn ground_y(
    grids: &HeightGrids,
    world: &WorldConfig,
    anchor: &TerrainAnchor,
    pos: Vec3,
) -> f32 {
    ground_height(grids, world, anchor, pos).unwrap_or(FALLBACK_GROUND_Y)
}

/// An entity riding the terrain surface: its `y` is the terrain height
/// at its XZ plus `offset`.
#[derive(Component)]
pub struct GroundAnchored {
    pub offset: f32,
}

/// Lift every `GroundAnchored` entity onto the terrain at its current
/// XZ. Runs after movement, so positions are corrected every frame.
/// While the grids are empty this uses `FALLBACK_GROUND_Y`, keeping
/// entities at Warsaw elevation until the tiles arrive.
pub fn anchor_to_terrain(
    grids: Res<HeightGrids>,
    world: Res<WorldConfig>,
    anchor: Res<TerrainAnchor>,
    mut entities: Query<(&GroundAnchored, &mut Transform)>,
) {
    for (anchored, mut transform) in entities.iter_mut() {
        let y = ground_y(&grids, &world, &anchor, transform.translation);
        transform.translation.y = y + anchored.offset;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_is_warsaw() {
        let world = world_config();
        // `from_lat_lon` places the anchor inside its anchor tile, so the
        // origin offset is the in-tile fraction of the Warsaw coordinate:
        // non-zero and within one tile in both axes.
        assert!(world.origin_offset.length() > 0.0);
        assert!((0.0..world.tile_size).contains(&world.origin_offset.x));
        assert!((0.0..world.tile_size).contains(&world.origin_offset.z));
        assert_eq!(world.origin_offset.y, 0.0);
    }

    #[test]
    fn max_zoom_is_high_enough_for_the_map() {
        let world = world_config();
        // Zoom 20 tiles are ~23 m — fine for an 80 m map, unlike the
        // ~6 km tiles at the zoom the default LOD actually reaches.
        assert_eq!(world.max_zoom, 20);
        let tile_size_at_max =
            world.tile_size / 2.0f32.powi((world.max_zoom - world.base_zoom) as i32);
        assert!(
            tile_size_at_max < 30.0,
            "zoom {max} tile = {tile_size_at_max} m",
            max = world.max_zoom
        );
    }

    #[test]
    fn streaming_thresholds_reach_max_zoom_at_ground_level() {
        let world = world_config();
        let streaming = streaming_config();
        // Camera absolute altitude: fallback ground (~113 m) plus
        // 48 m * sin(55°) above it. Every threshold below this can
        // never subdivide (the LOD distance includes the altitude),
        // so every threshold up to max_zoom must exceed it.
        let camera_altitude = FALLBACK_GROUND_Y + 48.0 * 55.0f32.to_radians().sin();
        for zoom in world.base_zoom..world.max_zoom {
            let threshold = streaming.thresholds[(zoom - world.base_zoom) as usize];
            assert!(
                threshold > camera_altitude,
                "zoom {zoom} threshold {threshold} m must exceed camera altitude {camera_altitude} m",
            );
        }
        // And the desired set for a ground-level camera really reaches
        // max_zoom, with a bounded tile count.
        let opts = bevytiles::lod::LodOptions {
            base_zoom: world.base_zoom,
            max_zoom: world.max_zoom,
            base_tile_size: world.tile_size,
            radius: streaming.radius,
            thresholds: streaming.thresholds,
        };
        let cam = Vec3::new(
            world.origin_offset.x,
            camera_altitude,
            world.origin_offset.z,
        );
        let mut tiles = Vec::new();
        bevytiles::lod::desired_tiles(&opts, cam, &mut tiles);
        assert!(
            tiles.iter().any(|t| t.zoom == world.max_zoom),
            "no zoom-{max} tiles in desired set",
            max = world.max_zoom,
        );
        assert!(
            tiles.len() < 1000,
            "desired set exploded: {} tiles",
            tiles.len()
        );
    }

    #[test]
    fn lat_lon_offset_anchor_is_zero() {
        let world = world_config();
        let offset = lat_lon_offset(&world, ANCHOR_LAT as f32, ANCHOR_LON as f32);
        assert!(offset.x.abs() < 1e-3 && offset.y.abs() < 1e-3);
    }

    #[test]
    fn map_bounds_cover_finland_to_poland() {
        let world = world_config();
        let (min, max) = map_bounds(&world);
        // North (70.1°N) is well over 1,000 km north of Warsaw; south
        // (49.0°N) is over 300 km south; the lon extremes bracket both
        // countries, with Warsaw inside. (Vec2: .x east, .y north-south.)
        assert!(min.y < -1_000_000.0, "north bound {} m", min.y);
        assert!(max.y > 300_000.0, "south bound {} m", max.y);
        assert!(min.x < -400_000.0, "west bound {} m", min.x);
        assert!(max.x > 500_000.0, "east bound {} m", max.x);
        assert!(min.x < 0.0 && max.x > 0.0 && min.y < 0.0 && max.y > 0.0);
        // The tactical ±40 m area is well inside the bounds.
        assert!(min.x < -40.0 && max.x > 40.0 && min.y < -40.0 && max.y > 40.0);
    }

    #[test]
    fn network_config_uses_terrain_tiles_not_satellites() {
        let config = network_config();
        assert!(
            config.texture_url.contains("World_Topo_Map"),
            "texture_url = {}",
            config.texture_url
        );
        assert!(!config.texture_url.contains("World_Imagery"));
        // Esri MapServer slippy template: :zoom:/:y:/:x: order.
        assert!(config.texture_url.contains(":zoom:/:y:/:x:"));
        // Heightmaps and normals stay on the Terrarium terrain defaults.
        assert!(config.heightmap_url.contains("terrarium"));
        assert!(config.normals_url.contains("normal"));
        // Provider-specific cache dir: the default `.cache` keyed by
        // kind/zoom/x/y only would serve stale World Imagery PNGs on
        // the first load, so the topo source must get its own dir.
        assert_eq!(config.cache_dir, std::path::PathBuf::from("topo-cache"));
    }

    #[test]
    fn shift_moves_gameplay_positions_into_user_space() {
        let world = world_config();
        let pos = Vec3::new(-16.0, 1.5, -10.0); // Warsaw feature, game space
        let shifted = shift(&world, pos);
        assert_eq!(shifted.x, pos.x + world.origin_offset.x);
        assert_eq!(shifted.z, pos.z + world.origin_offset.z);
        assert_eq!(shifted.y, pos.y);
    }
}
