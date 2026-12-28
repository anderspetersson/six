//! Player control: click a squad to select it, click the ground to move it.
//! Selection uses a camera ray (viewport_to_world) against the y=0 plane,
//! so clicks land where the player points even at an angle.

use super::research::ResearchState;
use super::TICK_HZ;
use super::terrain::{FALLBACK_GROUND_Y, ground_y};
use super::world::{MAP_EXTENT, Squad};
use bevy::prelude::*;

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

/// Ground point under the cursor, or None if the ray misses the terrain.
/// Two passes: intersect the fallback plane, then re-intersect at the
/// terrain height at that XZ (height varies with XZ, so one pass would
/// be off). The returned point is in user space.
fn ground_point(
    camera: &Camera,
    global: &GlobalTransform,
    cursor: Vec2,
    grids: &bevytiles::height::HeightGrids,
    world: &bevytiles::config::WorldConfig,
    anchor: &bevytiles::config::TerrainAnchor,
) -> Option<Vec3> {
    let mut plane_y = FALLBACK_GROUND_Y;
    for _ in 0..2 {
        let ray = camera.viewport_to_world(global, cursor).ok()?;
        let dir: Vec3 = ray.direction.into();
        if dir.y.abs() < 1e-6 {
            return None;
        }
        let t = (plane_y - ray.origin.y) / dir.y;
        if t < 0.0 {
            return None;
        }
        let point = ray.origin + dir * t;
        plane_y = ground_y(grids, world, anchor, point);
    }
    // Final pass at the terrain height.
    let ray = camera.viewport_to_world(global, cursor).ok()?;
    let dir: Vec3 = ray.direction.into();
    if dir.y.abs() < 1e-6 {
        return None;
    }
    let t = (plane_y - ray.origin.y) / dir.y;
    if t < 0.0 {
        return None;
    }
    Some(ray.origin + dir * t)
}

/// Left-click: nearest live squad within 3 units gets selected; otherwise
/// the selected squad is ordered to the clicked ground point. Esc/right-click
/// deselects. Runs after transform propagation so the camera ray is current.
#[allow(clippy::too_many_arguments)] // Bevy system: many system parameters.
pub fn handle_input(
    mut player: ResMut<PlayerState>,
    mut restart_writer: MessageWriter<super::RestartMission>,
    research: Res<ResearchState>,
    egui_wants: Option<Res<bevy_egui::input::EguiWantsInput>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    grids: Res<bevytiles::height::HeightGrids>,
    world: Res<bevytiles::config::WorldConfig>,
    anchor: Res<bevytiles::config::TerrainAnchor>,
    mut squads: Query<(Entity, &mut Squad, &Transform)>,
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
    let Some(window) = windows.iter().next() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok((camera, global)) = cameras.single() else {
        return;
    };
    let Some(point) = ground_point(camera, global, cursor, &grids, &world, &anchor) else {
        return;
    };
    // Clamp relative to the anchor (user space), keeping the terrain y.
    let point = Vec3::new(
        (point.x - world.origin_offset.x).clamp(-MAP_EXTENT + 2.0, MAP_EXTENT - 2.0)
            + world.origin_offset.x,
        point.y,
        (point.z - world.origin_offset.z).clamp(-MAP_EXTENT + 2.0, MAP_EXTENT - 2.0)
            + world.origin_offset.z,
    );

    // Squad click wins over a move order.
    let mut best: Option<(Entity, f32)> = None;
    for (ent, squad, transform) in squads.iter() {
        if squad.hp <= 0 {
            continue;
        }
        let d = transform.translation.distance(point);
        if d <= 3.0 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((ent, d));
        }
    }
    if let Some((ent, _)) = best {
        player.selected = Some(ent);
        return;
    }
    if let Some(ent) = player.selected
        && let Ok((_, mut squad, _)) = squads.get_mut(ent)
        && squad.hp > 0
    {
        squad.destination = Some(point);
    }
}

/// Move squads toward their ordered destinations, keeping APP-6(E)
/// symbols upright (north-up). Units halt when they can engage an
/// enemy so they fire instead of walking past it. Runs once per
/// `FixedUpdate` step, so movement uses the fixed timestep.
pub fn move_squads(
    research: Res<ResearchState>,
    // Without<> makes the two queries archetype-disjoint (Enemy vs Squad),
    // so reading Transform for enemies and writing Transform for squads
    // in one system no longer conflicts (B0001).
    mut squads: Query<(Entity, &mut Squad, &mut Transform), Without<super::enemy::Enemy>>,
    enemies: Query<(&super::enemy::Enemy, &Transform), Without<Squad>>,
) {
    let dt = 1.0 / TICK_HZ as f32;
    let link_range = research.link_range();
    let spotter_range = research.squad_attack_range().max(research.sensor_range());
    let live_enemies: Vec<Vec3> = enemies
        .iter()
        .filter(|(e, _)| e.hp > 0)
        .map(|(_, t)| t.translation)
        .collect();
    let sensor_positions: Vec<(Entity, Vec3)> = squads
        .iter()
        .filter(|(_, s, _)| s.hp > 0 && s.kind.has_sensors())
        .map(|(ent, _, t)| (ent, t.translation))
        .collect();
    for (ent, mut squad, mut transform) in squads.iter_mut() {
        if squad.hp <= 0 {
            continue;
        }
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
        let other_spotters: Vec<Vec3> = sensor_positions
            .iter()
            .filter(|(e, _)| *e != ent)
            .map(|(_, p)| *p)
            .collect();
        let range = squad.kind.attack_range(&research);
        // Hold position if this unit can actually engage a live enemy.
        let in_range = live_enemies.iter().any(|epos| {
            super::enemy::can_engage_enemy(
                squad.kind,
                pos,
                *epos,
                range,
                spotter_range,
                &other_spotters,
                link_range,
            )
            .is_some()
        });
        if in_range {
            continue;
        }
        let speed = squad.kind.move_speed(&research);
        let new_pos = step_toward_xz(pos, dest, speed * dt);
        transform.translation = new_pos;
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
}
