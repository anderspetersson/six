//! 3D orthographic isometric camera rig (issue #21).
//!
//! Uses `Projection::Orthographic` at the classic isometric angle:
//! pitch = arcsin(1 / sqrt(3)) ≈ 35.264° and yaw = 45°, so all three
//! world axes foreshorten equally and the generated terrain diorama reads
//! crisply with zero perspective distortion. Zoom adjusts the orthographic
//! `viewport_height` instead of moving the camera toward the ground, which
//! keeps shadows stable and eliminates near-plane clipping.

use bevy::camera::ScalingMode;
use bevy::prelude::*;

/// True isometric pitch above the horizon: `arcsin(1 / sqrt(3))` ≈ 35.264°.
pub const ISOMETRIC_PITCH_RAD: f32 = 0.615_479_7;

/// True isometric yaw around +Y: 45° diagonal view.
pub const ISOMETRIC_YAW_RAD: f32 = std::f32::consts::FRAC_PI_4;

/// Fixed distance from the look target along the viewing ray.
/// Orthographic zoom is controlled via `viewport_height`, not distance.
pub const CAMERA_DISTANCE: f32 = 240.0;

/// Minimum vertical world height visible in the orthographic frustum (zoomed in).
pub const MIN_ZOOM: f32 = 18.0;

/// Maximum vertical world height visible in the orthographic frustum (zoomed out).
pub const MAX_ZOOM: f32 = 260.0;

/// Default vertical world height framing the tactical battlefield + surrounding features.
pub const DEFAULT_ZOOM: f32 = 64.0;

const PAN_SPEED_FACTOR: f32 = 0.85;
/// Multiplicative factor per wheel unit (up = zoom in, down = zoom out).
const ZOOM_WHEEL: f32 = 1.2;
/// Continuous exponential zoom rate for Q/E (per second).
const ZOOM_KEYS: f32 = 2.4;

/// Camera state. `target` sits on the terrain surface; `zoom` is the
/// orthographic `viewport_height` in world metres.
#[derive(Resource)]
pub struct CameraRig {
    pub target: Vec3,
    pub zoom: f32,
    pub target_zoom: f32,
    pub pitch: f32,
    pub yaw: f32,
    last_cursor: Option<Vec2>,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 2.0, 0.0),
            zoom: DEFAULT_ZOOM,
            target_zoom: DEFAULT_ZOOM,
            pitch: ISOMETRIC_PITCH_RAD,
            yaw: ISOMETRIC_YAW_RAD,
            last_cursor: None,
        }
    }
}

/// Apply one multiplicative zoom step clamped to `[MIN_ZOOM, MAX_ZOOM]`.
fn zoom_step(zoom: f32, factor: f32) -> f32 {
    (zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Frame-rate independent exponential approach toward `target`.
fn smooth_step(current: f32, target: f32, dt: f32) -> f32 {
    current + (target - current) * (1.0 - (-9.0 * dt).exp())
}

/// Compute the camera world offset from `target` at the current isometric angles.
fn camera_offset(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_rotation_y(yaw)
        * Vec3::new(
            0.0,
            CAMERA_DISTANCE * pitch.sin(),
            CAMERA_DISTANCE * pitch.cos(),
        )
}

/// Spawn the orthographic isometric camera.
pub fn setup_camera(mut commands: Commands, rig: Res<CameraRig>) {
    let offset = camera_offset(rig.yaw, rig.pitch);
    let transform =
        Transform::from_translation(rig.target + offset).looking_at(rig.target, Vec3::Y);
    commands.spawn((
        Name::new("MainCamera"),
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: rig.zoom,
            },
            near: -200.0,
            far: 900.0,
            ..OrthographicProjection::default_3d()
        }),
        transform,
    ));
}

/// Pan with WASD/arrows or middle-mouse drag, rotate with Z/X, and zoom
/// smoothly with scroll wheel or Q/E (changing orthographic viewport height).
#[allow(clippy::too_many_arguments)]
pub fn camera_control(
    mut rig: ResMut<CameraRig>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    mut scroll: MessageReader<bevy::input::mouse::MouseWheel>,
    time: Res<Time>,
    terrain: Res<super::terrain::TerrainData>,
    mut cameras: Query<(&mut Transform, &mut Projection)>,
) {
    let dt = time.delta_secs();

    // Screen-relative pan on the XZ plane.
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
        let speed = rig.zoom * PAN_SPEED_FACTOR;
        rig.target += dir * speed * dt;
        clamp_target(&mut rig.target, terrain.half_extent);
    }

    // Middle-button drag pan scaled directly by orthographic viewport height.
    let win_h = windows
        .iter()
        .next()
        .map(|w| w.height().max(1.0))
        .unwrap_or(900.0);
    if mouse.pressed(MouseButton::Middle) {
        if let Some(window) = windows.iter().next()
            && let Some(cursor) = window.cursor_position()
        {
            if let Some(prev) = rig.last_cursor {
                let delta = cursor - prev;
                let world_per_px = rig.zoom / win_h;
                // Compensate vertical drag by sin(pitch) so terrain tracks the cursor naturally.
                let pan = Quat::from_rotation_y(rig.yaw)
                    * Vec3::new(
                        -delta.x * world_per_px,
                        0.0,
                        -delta.y * world_per_px / rig.pitch.sin().max(0.25),
                    );
                rig.target += pan;
                clamp_target(&mut rig.target, terrain.half_extent);
            }
            rig.last_cursor = Some(cursor);
        }
    } else {
        rig.last_cursor = None;
    }

    // Keep look target grounded on the terrain/water surface.
    rig.target.y = terrain.surface_y(rig.target.x, rig.target.z);

    // Orbit around the isometric target with Z / X.
    if keyboard.pressed(KeyCode::KeyZ) {
        rig.yaw += 1.0 * dt;
    }
    if keyboard.pressed(KeyCode::KeyX) {
        rig.yaw -= 1.0 * dt;
    }

    // Multiplicative scroll-wheel zoom.
    let mut wheel = 0.0;
    for ev in scroll.read() {
        wheel += ev.y;
    }
    if wheel != 0.0 {
        rig.target_zoom = zoom_step(rig.target_zoom, ZOOM_WHEEL.powf(-wheel));
    }
    if keyboard.pressed(KeyCode::KeyQ) {
        rig.target_zoom = zoom_step(rig.target_zoom, (-ZOOM_KEYS * dt).exp());
    }
    if keyboard.pressed(KeyCode::KeyE) {
        rig.target_zoom = zoom_step(rig.target_zoom, (ZOOM_KEYS * dt).exp());
    }
    rig.zoom = smooth_step(rig.zoom, rig.target_zoom, dt);

    let Ok((mut transform, mut projection)) = cameras.single_mut() else {
        return;
    };
    let offset = camera_offset(rig.yaw, rig.pitch);
    transform.translation = rig.target + offset;
    transform.look_at(rig.target, Vec3::Y);

    if let Projection::Orthographic(ref mut ortho) = *projection {
        ortho.scaling_mode = ScalingMode::FixedVertical {
            viewport_height: rig.zoom,
        };
    }
}

/// Keep the pan target inside the generated terrain slab with a small margin.
fn clamp_target(target: &mut Vec3, half_extent: f32) {
    let limit = (half_extent - 4.0).max(0.0);
    target.x = target.x.clamp(-limit, limit);
    target.z = target.z.clamp(-limit, limit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_camera_is_true_isometric() {
        let rig = CameraRig::default();
        let true_pitch = (1.0f32 / 3.0f32.sqrt()).asin();
        assert!(
            (rig.pitch - true_pitch).abs() < 1e-5,
            "pitch {} != true isometric pitch {}",
            rig.pitch,
            true_pitch
        );
        assert!((rig.yaw - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        assert!(rig.zoom >= MIN_ZOOM && rig.zoom <= MAX_ZOOM);
    }

    #[test]
    fn zoom_out_shows_full_diorama_and_beyond_tactical_area() {
        const {
            assert!(MAX_ZOOM > 2.0 * crate::game::world::MAP_EXTENT);
            assert!(MIN_ZOOM < MAX_ZOOM);
        }
    }

    #[test]
    fn zoom_step_is_multiplicative_and_clamped() {
        assert_eq!(zoom_step(40.0, 2.0), 80.0);
        assert_eq!(zoom_step(80.0, 2.0), 160.0);
        assert_eq!(
            zoom_step(zoom_step(40.0, ZOOM_WHEEL), ZOOM_WHEEL),
            40.0 * ZOOM_WHEEL * ZOOM_WHEEL
        );
        assert_eq!(zoom_step(40.0, 100.0), MAX_ZOOM);
        assert_eq!(zoom_step(40.0, 0.01), MIN_ZOOM);
    }

    #[test]
    fn smooth_step_approaches_without_overshoot() {
        assert!(smooth_step(48.0, 96.0, 1.0 / 60.0) > 48.0);
        assert!(smooth_step(48.0, 96.0, 1.0 / 60.0) < 96.0);
        let far = smooth_step(48.0, 96.0, 1.0);
        assert!(far > 90.0 && far <= 96.0);
    }

    #[test]
    fn clamp_target_stays_within_terrain_bounds() {
        let mut target = Vec3::new(-40.0, 0.0, 40.0);
        clamp_target(&mut target, 96.0);
        assert_eq!(target.x, -40.0);
        assert_eq!(target.z, 40.0);

        target = Vec3::new(-250.0, 0.0, 300.0);
        clamp_target(&mut target, 96.0);
        assert_eq!(target.x, -92.0);
        assert_eq!(target.z, 92.0);
    }
}
