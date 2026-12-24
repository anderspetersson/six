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
        // ~55° pitch above the horizon (GDD §2).
        Self {
            target: Vec3::ZERO,
            distance: 48.0,
            target_distance: 48.0,
            pitch: 55.0f32.to_radians(),
            yaw: 0.0,
            last_cursor: None,
        }
    }
}

const MIN_DISTANCE: f32 = 15.0;
const MAX_DISTANCE: f32 = 90.0;
const PAN_SPEED: f32 = 24.0; // units/s at distance 1
const ZOOM_SPEED: f32 = 30.0;

pub fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("MainCamera"),
        Camera3d::default(),
        Transform::default(),
    ));
}

/// Pan with WASD/arrows, zoom with scroll wheel or Q/E. Pan direction is
/// camera-relative (projected onto the ground plane).
pub fn camera_control(
    mut rig: ResMut<CameraRig>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    mut scroll: MessageReader<bevy::input::mouse::MouseWheel>,
    time: Res<Time>,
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
        clamp_target(&mut rig.target);
    }

    // Drag pan with the middle button (cursor delta, scaled by zoom).
    if mouse.pressed(MouseButton::Middle) {
        if let Some(window) = windows.iter().next()
            && let Some(cursor) = window.cursor_position()
        {
            if let Some(prev) = rig.last_cursor {
                let delta = cursor - prev;
                // Screen up (cursor y increases) pans north (-Z).
                let world = Quat::from_rotation_y(rig.yaw)
                    * Vec3::new(-delta.x, 0.0, -delta.y)
                    * rig.distance
                    * 0.006;
                rig.target += world;
                clamp_target(&mut rig.target);
            }
            rig.last_cursor = Some(cursor);
        }
    } else {
        rig.last_cursor = None;
    }

    // Rotate view: Z / X turn the camera around the target.
    if keyboard.pressed(KeyCode::KeyZ) {
        rig.yaw += 0.9 * dt;
    }
    if keyboard.pressed(KeyCode::KeyX) {
        rig.yaw -= 0.9 * dt;
    }

    let mut zoom_delta = 0.0;
    for ev in scroll.read() {
        zoom_delta -= ev.y;
    }
    if keyboard.pressed(KeyCode::KeyQ) {
        zoom_delta += 1.0;
    }
    if keyboard.pressed(KeyCode::KeyE) {
        zoom_delta -= 1.0;
    }
    if zoom_delta != 0.0 {
        rig.target_distance = (rig.target_distance - zoom_delta * ZOOM_SPEED * dt * 0.1)
            .clamp(MIN_DISTANCE, MAX_DISTANCE);
    }
    // Smooth zoom toward the target distance.
    rig.distance += (rig.target_distance - rig.distance) * (8.0 * dt).min(1.0);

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

/// Keep the pan target on the map.
fn clamp_target(target: &mut Vec3) {
    let limit = super::world::MAP_EXTENT - 5.0;
    target.x = target.x.clamp(-limit, limit);
    target.z = target.z.clamp(-limit, limit);
    target.y = 0.0;
}
