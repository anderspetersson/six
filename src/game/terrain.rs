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

use bevy::prelude::*;
use bevytiles::config::{TerrainAnchor, WorldConfig};
use bevytiles::height::{HeightGrids, ground_height};

/// Warsaw (central), the anchor for the whole map.
pub const ANCHOR_LAT: f64 = 52.2297;
pub const ANCHOR_LON: f64 = 21.0122;

/// Elevation of Warsaw (~113 m). Used for the camera target and ground
/// clicks until the streamed height grids arrive.
pub const FALLBACK_GROUND_Y: f32 = 113.0;

/// The world configuration anchoring user space at Warsaw.
pub fn world_config() -> WorldConfig {
    WorldConfig::from_lat_lon(ANCHOR_LAT, ANCHOR_LON)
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
    fn shift_moves_gameplay_positions_into_user_space() {
        let world = world_config();
        let pos = Vec3::new(-16.0, 1.5, -10.0); // Warsaw feature, game space
        let shifted = shift(&world, pos);
        assert_eq!(shifted.x, pos.x + world.origin_offset.x);
        assert_eq!(shifted.z, pos.z + world.origin_offset.z);
        assert_eq!(shifted.y, pos.y);
    }
}
