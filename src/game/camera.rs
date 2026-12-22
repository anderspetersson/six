//! Angled top-down camera rig (GDD §2): perspective camera at ~55° with
//! keyboard pan and scroll zoom, so the M0 map is actually navigable.

use bevy::prelude::*;

/// Camera state. `target` is the point the camera looks at on the ground;
/// the camera sits at a fixed offset from it, keeping the ~55° angle.
#[derive(Resource)]
pub struct CameraRig {
    pub target: Vec3,
    pub distance: f32,
    pitch: f32,
    yaw: f32,
}

impl Default for CameraRig {
    fn default() -> Self {
        // ~55° pitch above the horizon (GDD §2).
        Self {
            target: Vec3::ZERO,
            distance: 48.0,
            pitch: 55.0f32.to_radians(),
            yaw: 0.0,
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
    mut scroll: MessageReader<bevy::input::mouse::MouseWheel>,
    time: Res<Time>,
    mut cameras: Query<(&mut Transform, &Camera)>,
) {
    let dt = time.delta_secs();

    let mut move_dir = Vec3::ZERO;
    if keyboard.pressed(KeyCode::KeyW) || keyboard.pressed(KeyCode::ArrowUp) {
        move_dir += Vec3::Z; // forward on screen = -Z in world, so +Z moves view "up"
    }
    if keyboard.pressed(KeyCode::KeyS) || keyboard.pressed(KeyCode::ArrowDown) {
        move_dir -= Vec3::Z;
    }
    if keyboard.pressed(KeyCode::KeyA) || keyboard.pressed(KeyCode::ArrowLeft) {
        move_dir += Vec3::X;
    }
    if keyboard.pressed(KeyCode::KeyD) || keyboard.pressed(KeyCode::ArrowRight) {
        move_dir -= Vec3::X;
    }

    if move_dir != Vec3::ZERO {
        // Rotate input by yaw so panning follows the camera's facing.
        let dir = Quat::from_rotation_y(rig.yaw) * move_dir.normalize_or_zero();
        // Scale pan speed with zoom distance so panning feels uniform.
        let speed = PAN_SPEED * rig.distance * 0.02;
        rig.target += dir * speed * dt;
        clamp_target(&mut rig.target);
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
    if zoom_delta != 0.0 || mouse.pressed(MouseButton::Middle) {
        rig.distance =
            (rig.distance - zoom_delta * ZOOM_SPEED * dt * 0.1).clamp(MIN_DISTANCE, MAX_DISTANCE);

    }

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
