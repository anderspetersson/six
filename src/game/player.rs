//! Player control: click a squad to select it, click the ground to move it.
//! Selection uses a camera ray (viewport_to_world) against the y=0 plane,
//! so clicks land where the player points even at an angle.

use super::TICK_HZ;
use super::research::ResearchState;
use super::terrain::TerrainData;
use super::world::{Squad, clamp_walkable};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

#[derive(Resource, Default)]
pub struct PlayerState {
    pub selected: Option<Entity>,
}

/// Pure helper: one step toward `target`, capped by `step`. Returns the new pos.
/// Also used by tests.
pub fn step_toward(from: Vec3, target: Vec3, step: f32) -> Vec3 {
    let delta = target - from;
    let dist = delta.length();
    if dist <= step || dist == 0.0 {
        return target;
    }
    from + delta / dist * step
}

/// XZ-only version of `step_toward`: moves in the ground plane and
/// preserves `from.y` (terrain height is set by `anchor_to_terrain`).
pub fn step_toward_xz(from: Vec3, target: Vec3, step: f32) -> Vec3 {
    let dx = target.x - from.x;
    let dz = target.z - from.z;
    let dist = (dx * dx + dz * dz).sqrt();
    if dist <= step || dist == 0.0 {
        return Vec3::new(target.x, from.y, target.z);
    }
    from + Vec3::new(dx, 0.0, dz) / dist * step
}

/// Ground point under the cursor using raymarching + binary refinement
/// against the generated heightfield/water surface.
fn ground_point(
    camera: &Camera,
    global: &GlobalTransform,
    cursor: Vec2,
    terrain: &TerrainData,
) -> Option<Vec3> {
    let ray = camera.viewport_to_world(global, cursor).ok()?;
    let dir: Vec3 = ray.direction.into();
    terrain.raycast(ray.origin, dir, 900.0)
}

/// Left-click: nearest live squad within 3.5 units (XZ) gets selected; otherwise
/// the selected squad is ordered to the clicked ground point. Esc/right-click
/// deselects. Runs after transform propagation so the camera ray is current.
#[allow(clippy::too_many_arguments)]
pub fn handle_input(
    mut player: ResMut<PlayerState>,
    mut restart_writer: MessageWriter<super::RestartMission>,
    research: Res<ResearchState>,
    egui_wants: Option<Res<bevy_egui::input::EguiWantsInput>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    window: Single<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    terrain: Res<TerrainData>,
    // `Without<Dead>` excludes dead squads (no `hp > 0` checks);
    // `get_mut` on a dead entity simply returns `Err`, so selection
    // and move orders never apply to dead units.
    mut squads: Query<(Entity, &mut Squad, &Transform), Without<super::world::Dead>>,
) {
    if keyboard.just_pressed(KeyCode::Escape) || mouse.just_pressed(MouseButton::Right) {
        player.selected = None;
        return;
    }
    if keyboard.just_pressed(KeyCode::KeyR) {
        restart_writer.write(super::RestartMission);
        return;
    }
    // While the research-tree modal is open, or while the pointer is
    // over any HUD panel / control, ground clicks must not select or
    // order moves behind the UI (issues #2, #15).
    if research.modal_open
        || egui_wants
            .as_ref()
            .is_some_and(|w| w.wants_pointer_input() || w.is_pointer_over_area())
    {
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok((camera, global)) = cameras.single() else {
        return;
    };
    let Some(point) = ground_point(camera, global, cursor, &terrain) else {
        return;
    };
    let point = clamp_walkable(point, terrain.half_extent);
    let point = Vec3::new(point.x, terrain.surface_y(point.x, point.z), point.z);

    // Squad click wins over a move order (compare in XZ so elevated icons click cleanly).
    let click_xz = Vec2::new(point.x, point.z);
    let mut best: Option<(Entity, f32)> = None;
    for (ent, _squad, transform) in squads.iter() {
        let d = Vec2::new(transform.translation.x, transform.translation.z).distance(click_xz);
        if d <= 3.5 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((ent, d));
        }
    }
    if let Some((ent, _)) = best {
        player.selected = Some(ent);
        return;
    }
    if let Some(ent) = player.selected
        && let Ok((_, mut squad, _)) = squads.get_mut(ent)
    {
        squad.destination = Some(point);
    }
}

/// Move squads toward their ordered destinations, keeping APP-6(E)
/// symbols upright (north-up). Units halt when they can engage an
/// enemy so they fire instead of walking past it. Runs once per
/// `FixedUpdate` step, so movement uses the fixed timestep. Live
/// enemies and sensor positions come from the `TacticalState`
/// snapshot built by `compute_tactical_state`; `Without<Dead>`
/// replaces the old `hp > 0` filters.
pub fn move_squads(
    research: Res<ResearchState>,
    tactical: Res<super::tactical::TacticalState>,
    terrain: Res<TerrainData>,
    mut squads: Query<(Entity, &mut Squad, &mut Transform), Without<super::world::Dead>>,
) {
    let dt = 1.0 / TICK_HZ as f32;
    for (ent, mut squad, mut transform) in squads.iter_mut() {
        let Some(dest) = squad.destination else {
            continue;
        };
        let pos = transform.translation;
        // Movement is XZ-only: Y is set by `anchor_to_terrain`.
        let dx = dest.x - pos.x;
        let dz = dest.z - pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist <= 0.5 {
            squad.destination = None;
            continue;
        }
        let other_spotters = tactical.other_sensor_positions(ent);
        let range = squad.kind.attack_range(&research);
        // Hold position if this unit can actually engage a live enemy.
        let in_range = tactical.enemies.iter().any(|esnap| {
            super::enemy::can_engage_enemy(
                squad.kind,
                pos,
                esnap.position,
                range,
                tactical.spotter_range,
                &other_spotters,
                tactical.link_range,
            )
            .is_some()
        });
        if in_range {
            continue;
        }
        let speed = squad.kind.move_speed(&research);
        let new_pos = step_toward_xz(pos, dest, speed * dt);
        transform.translation = clamp_walkable(new_pos, terrain.half_extent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn step_toward_caps_and_arrives() {
        assert_eq!(
            step_toward(Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0), 1.0),
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            step_toward(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 5.0),
            Vec3::new(1.0, 0.0, 0.0)
        );
    }

    #[test]
    fn move_orders_cover_the_full_terrain_not_the_tactical_core() {
        use super::super::world::{MAP_EXTENT, walkable_limit};
        // The diorama is larger than the old 40 m tactical square. A click
        // near the edge must stay there instead of snapping back to the core.
        let half = 96.0;
        let limit = walkable_limit(half);
        assert!(limit > MAP_EXTENT);
        let edge = clamp_walkable(Vec3::new(90.0, 3.0, -80.0), half);
        assert_eq!(edge.x, 90.0);
        assert_eq!(edge.z, -80.0);
        assert_eq!(edge.y, 3.0);
        let past = clamp_walkable(Vec3::new(200.0, 1.0, -200.0), half);
        assert_eq!(past.x, limit);
        assert_eq!(past.z, -limit);
    }
}
