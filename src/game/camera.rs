//! Angled top-down camera rig (GDD §2): perspective camera at ~55° with
//! keyboard pan and scroll zoom, so the M0 map is actually navigable.

use bevy::prelude::*;

/// Camera state. `target` is the point the camera looks at on the ground;
/// the camera sits at a fixed offset from it, keeping the ~55° angle.
#[derive(Resource)]
pub struct CameraRig {
    pub target: Vec3,
    pub distance: f32,
    pub target_distance: f32,
    pitch: f32,
    pub yaw: f32,
    last_cursor: Option<Vec2>,
}

impl Default for CameraRig {
    fn default() -> Self {
        // ~55° pitch above the horizon (GDD §2). Target is the anchor
        // (Warsaw) at fallback elevation until the terrain grids load.
        let offset = super::terrain::anchor_offset(&super::terrain::world_config());
        Self {
            target: Vec3::new(offset.x, super::terrain::FALLBACK_GROUND_Y, offset.z),
            distance: 48.0,
            target_distance: 48.0,
            pitch: 55.0f32.to_radians(),
            yaw: 0.0,
            last_cursor: None,
        }
    }
}

const MIN_DISTANCE: f32 = 15.0;
// Issue #11: zoom out far beyond the 80 m tactical area, so the
// streamed terrain can be surveyed over the whole Finland-to-Poland
// extent. At this distance the camera sits ~1.6 km above the terrain,
// so the LOD thresholds keep distant tiles coarse (see terrain::
// streaming_config); the far plane below is raised to match.
const MAX_DISTANCE: f32 = 2000.0;
const PAN_SPEED: f32 = 24.0; // units/s at distance 1
/// One unit of mouse-wheel scroll multiplies the target distance by
/// this factor (up = zoom in, down = zoom out). Multiplicative, so
/// the same wheel amount covers the same *ratio* at any distance —
/// zooming out from 48 m to 2000 m takes the same number of notches
/// as zooming in from 2000 m to 15 m, and the absolute speed grows
/// with distance instead of crawling linearly.
const ZOOM_WHEEL: f32 = 1.3;
/// Continuous exponential zoom rate for Q/E, per second (e.g. ~1.6 s
/// to traverse the whole 15..2000 m range either way).
const ZOOM_KEYS: f32 = 3.0;

/// Apply one multiplicative zoom step to a distance, clamped to the
/// zoom range. Scale-invariant: the same factor always covers the
/// same ratio, regardless of the starting distance.
fn zoom_step(distance: f32, factor: f32) -> f32 {
    (distance * factor).clamp(MIN_DISTANCE, MAX_DISTANCE)
}

/// Smooth `current` toward `target` frame-rate independently: an
/// exponential approach that never overshoots, however large `dt` is.
fn smooth_step(current: f32, target: f32, dt: f32) -> f32 {
    current + (target - current) * (1.0 - (-8.0 * dt).exp())
}

/// Spawn the camera at the anchor with the `TerrainCamera` marker, so
/// bevytiles knows which camera to stream terrain around. The initial
/// transform is set here (Startup) so the first `update_desired` sees
/// a placed camera.
pub fn setup_camera(mut commands: Commands, rig: Res<CameraRig>) {
    let offset = Vec3::new(
        0.0,
        rig.distance * rig.pitch.sin(),
        rig.distance * rig.pitch.cos(),
    );
    commands.spawn((
        bevytiles::config::TerrainCamera,
        Name::new("MainCamera"),
        Camera3d::default(),
        // Far plane must exceed MAX_DISTANCE so the zoomed-out view
        // still reaches the terrain (the default 1000.0 would cut it off).
        Projection::Perspective(PerspectiveProjection {
            far: MAX_DISTANCE * 5.0,
            ..Default::default()
        }),
        Transform::from_translation(rig.target + offset),
    ));
}

/// Pan with WASD/arrows, zoom with scroll wheel or Q/E. Pan direction is
/// camera-relative (projected onto the ground plane).
#[allow(clippy::too_many_arguments)] // Bevy system: many system parameters.
pub fn camera_control(
    mut rig: ResMut<CameraRig>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    mut scroll: MessageReader<bevy::input::mouse::MouseWheel>,
    time: Res<Time>,
    grids: Res<bevytiles::height::HeightGrids>,
    world: Res<bevytiles::config::WorldConfig>,
    anchor: Res<bevytiles::config::TerrainAnchor>,
    mut cameras: Query<(&mut Transform, &Camera)>,
) {
    let dt = time.delta_secs();

    // Camera sits south (+Z) looking north (-Z), so W/up = -Z, A/left = -X.
    let mut move_dir = Vec3::ZERO;
    if keyboard.pressed(KeyCode::KeyW) || keyboard.pressed(KeyCode::ArrowUp) {
        move_dir -= Vec3::Z;
    }
    if keyboard.pressed(KeyCode::KeyS) || keyboard.pressed(KeyCode::ArrowDown) {
        move_dir += Vec3::Z;
    }
    if keyboard.pressed(KeyCode::KeyA) || keyboard.pressed(KeyCode::ArrowLeft) {
        move_dir -= Vec3::X;
    }
    if keyboard.pressed(KeyCode::KeyD) || keyboard.pressed(KeyCode::ArrowRight) {
        move_dir += Vec3::X;
    }
    if move_dir != Vec3::ZERO {
        let dir = Quat::from_rotation_y(rig.yaw) * move_dir.normalize_or_zero();
        let speed = PAN_SPEED * rig.distance * 0.02;
        rig.target += dir * speed * dt;
        clamp_target(&mut rig.target, &world);
    }

    // Drag pan with the middle button (cursor delta, scaled by zoom).
    if mouse.pressed(MouseButton::Middle) {
        if let Some(window) = windows.iter().next()
            && let Some(cursor) = window.cursor_position()
        {
            if let Some(prev) = rig.last_cursor {
                let delta = cursor - prev;
                // Screen up (cursor y increases) pans north (-Z).
                let pan = Quat::from_rotation_y(rig.yaw)
                    * Vec3::new(-delta.x, 0.0, -delta.y)
                    * rig.distance
                    * 0.006;
                rig.target += pan;
                clamp_target(&mut rig.target, &world);
            }
            rig.last_cursor = Some(cursor);
        }
    } else {
        rig.last_cursor = None;
    }

    // Keep the target on the terrain surface (fallback elevation until
    // the height grids arrive).
    rig.target.y = super::terrain::ground_y(&grids, &world, &anchor, rig.target);

    // Rotate view: Z / X turn the camera around the target.
    if keyboard.pressed(KeyCode::KeyZ) {
        rig.yaw += 0.9 * dt;
    }
    if keyboard.pressed(KeyCode::KeyX) {
        rig.yaw -= 0.9 * dt;
    }

    // Wheel: one unit of scroll multiplies the distance by ZOOM_WHEEL
    // (down = out, up = in), so the same scroll covers the same ratio
    // at any distance instead of a fixed number of metres per frame.
    let mut wheel = 0.0;
    for ev in scroll.read() {
        wheel += ev.y;
    }
    if wheel != 0.0 {
        rig.target_distance = zoom_step(rig.target_distance, ZOOM_WHEEL.powf(-wheel));
    }
    // Q/E: continuous exponential zoom, frame-rate independent.
    if keyboard.pressed(KeyCode::KeyQ) {
        rig.target_distance = zoom_step(rig.target_distance, (-ZOOM_KEYS * dt).exp());
    }
    if keyboard.pressed(KeyCode::KeyE) {
        rig.target_distance = zoom_step(rig.target_distance, (ZOOM_KEYS * dt).exp());
    }
    // Smooth zoom toward the target distance.
    rig.distance = smooth_step(rig.distance, rig.target_distance, dt);

    let (mut transform, _) = match cameras.single_mut() {
        Ok(pair) => pair,
        Err(_) => return,
    };
    let offset = Quat::from_rotation_y(rig.yaw)
        * Vec3::new(
            0.0,
            rig.distance * rig.pitch.sin(),
            rig.distance * rig.pitch.cos(),
        );
    transform.translation = rig.target + offset;
    transform.look_at(rig.target, Vec3::Y);
}

/// Keep the pan target on the map, relative to the anchor. The bounds
/// are the Finland-to-Poland extent (issue #11) from
/// `terrain::map_bounds`, with a 5 m margin inside them — not the
/// ±40 m tactical area, which only bounds gameplay positions.
fn clamp_target(target: &mut Vec3, world: &bevytiles::config::WorldConfig) {
    let (min, max) = super::terrain::map_bounds(world);
    target.x =
        (target.x - world.origin_offset.x).clamp(min.x + 5.0, max.x - 5.0) + world.origin_offset.x;
    target.z =
        (target.z - world.origin_offset.z).clamp(min.y + 5.0, max.y - 5.0) + world.origin_offset.z;
    // `y` is set by the caller via `terrain::ground_y`.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_out_reaches_beyond_the_tactical_map() {
        // Issue #11: MAX_DISTANCE must let the camera survey well
        // beyond the ±40 m tactical area (whose full width is 80 m).
        assert!(MAX_DISTANCE > 2.0 * crate::game::world::MAP_EXTENT);
        assert!(MIN_DISTANCE < MAX_DISTANCE);
    }

    #[test]
    fn zoom_step_is_multiplicative_and_clamped() {
        // Same factor = same ratio at any starting distance: the fix
        // for the linear, dt-scaled zoom that crawled at large distances.
        assert_eq!(zoom_step(48.0, 2.0), 96.0);
        assert_eq!(zoom_step(96.0, 2.0), 192.0);
        // Repeated steps compose: two wheel notches = ZOOM_WHEEL^2.
        assert_eq!(
            zoom_step(zoom_step(48.0, ZOOM_WHEEL), ZOOM_WHEEL),
            48.0 * ZOOM_WHEEL * ZOOM_WHEEL
        );
        // Clamped at both ends, never beyond the zoom range.
        assert_eq!(zoom_step(48.0, 100.0), MAX_DISTANCE);
        assert_eq!(zoom_step(48.0, 0.01), MIN_DISTANCE);
    }

    #[test]
    fn smooth_step_approaches_without_overshoot() {
        // Frame-rate independent: small dt moves a little, large dt
        // converges without ever passing the target.
        assert!(smooth_step(48.0, 96.0, 1.0 / 60.0) > 48.0);
        assert!(smooth_step(48.0, 96.0, 1.0 / 60.0) < 96.0);
        let far = smooth_step(48.0, 96.0, 1.0);
        assert!(far > 90.0 && far <= 96.0);
    }

    #[test]
    fn clamp_target_stays_within_finland_to_poland_bounds() {
        let world = crate::game::terrain::world_config();
        let (min, max) = crate::game::terrain::map_bounds(&world);
        // Inside the bounds (including the tactical area) is untouched.
        let mut target = Vec3::new(
            world.origin_offset.x - 40.0,
            0.0,
            world.origin_offset.z + 40.0,
        );
        clamp_target(&mut target, &world);
        assert_eq!(target.x, world.origin_offset.x - 40.0);
        assert_eq!(target.z, world.origin_offset.z + 40.0);
        // Far beyond the north (Finland) and south (Poland) bounds clamps
        // to the 5 m margin inside them. (min/max are Vec2: .x east,
        // .y north-south.)
        target = Vec3::new(
            world.origin_offset.x,
            0.0,
            world.origin_offset.z + min.y - 1000.0,
        );
        clamp_target(&mut target, &world);
        assert_eq!(target.z, world.origin_offset.z + min.y + 5.0);
        target = Vec3::new(
            world.origin_offset.x,
            0.0,
            world.origin_offset.z + max.y + 1000.0,
        );
        clamp_target(&mut target, &world);
        assert_eq!(target.z, world.origin_offset.z + max.y - 5.0);
        target = Vec3::new(
            world.origin_offset.x + min.x - 1000.0,
            0.0,
            world.origin_offset.z,
        );
        clamp_target(&mut target, &world);
        assert_eq!(target.x, world.origin_offset.x + min.x + 5.0);
        target = Vec3::new(
            world.origin_offset.x + max.x + 1000.0,
            0.0,
            world.origin_offset.z,
        );
        clamp_target(&mut target, &world);
        assert_eq!(target.x, world.origin_offset.x + max.x - 5.0);
    }
}
