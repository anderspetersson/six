//! SIGINT / EW sensors (issue #1).
//!
//! The EW Sensors research branch (see `research.rs`) gives each squad a
//! sensor that detects enemy emitters beyond its weapon range. Once the
//! branch is researched, the player can pull up the SIGINT view with `V`
//! or the HUD button: an emitter list (bearing, range, signal strength,
//! frequency) plus a spectrum strip, and purple fan lines drawn from each
//! detecting squad to its emitters on the world (like the reference ELINT
//! picture). Detection is pure: an enemy is reported iff some live squad
//! is within `ResearchState::sensor_range` of it.

use super::enemy::Enemy;
use super::research::ResearchState;
use super::world::Squad;
use bevy::prelude::*;

/// Whether the SIGINT view is pulled up. Toggled by `V` or the HUD button.
#[derive(Resource, Default)]
pub struct SigintState {
    pub open: bool,
}

/// One detected emitter: an enemy seen by a squad's EW sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmitterReport {
    pub position: Vec3,
    pub distance: f32,
    pub bearing_deg: f32,
    pub signal_dbm: f32,
    pub frequency_mhz: f32,
    pub is_jammer: bool,
    pub wave: u32,
}

/// Bearing of `to` seen from `from`, clockwise from north (north is -Z,
/// east is +X): north = 0 deg, east = 90 deg, south = 180 deg, west = 270 deg.
pub fn bearing_deg(from: Vec3, to: Vec3) -> f32 {
    let deg = (to.x - from.x).atan2(-(to.z - from.z)).to_degrees();
    if deg < 0.0 { deg + 360.0 } else { deg }
}

/// Received signal strength (dBm) for an emitter at `distance`. Jammer
/// (EW) emitters radiate more strongly. Deterministic, clamped to -80..-20.
pub fn signal_dbm(distance: f32, is_jammer: bool) -> f32 {
    (-30.0 - 0.5 * distance + if is_jammer { 8.0 } else { 0.0 }).clamp(-80.0, -20.0)
}

/// Deterministic emitter frequency (MHz), derived from position so the
/// spectrum strip is stable between frames. Jammer emitters sit on a
/// higher band.
pub fn frequency_mhz(position: Vec3, is_jammer: bool) -> f32 {
    900.0
        + position.x.rem_euclid(20.0) * 12.0
        + position.z.rem_euclid(20.0) * 3.0
        + if is_jammer { 250.0 } else { 0.0 }
}

/// All emitters detected by at least one squad, reported from the nearest
/// squad, sorted by distance. `enemies` are (position, is_jammer, wave)
/// for live enemies only. An emitter beyond every squad's sensor range
/// is not reported.
pub fn detect_emitters(
    squad_positions: &[Vec3],
    enemies: &[(Vec3, bool, u32)],
    sensor_range: f32,
) -> Vec<EmitterReport> {
    let mut reports = Vec::new();
    for (pos, is_jammer, wave) in enemies {
        let mut best: Option<(Vec3, f32)> = None;
        for squad_pos in squad_positions {
            let d = squad_pos.distance(*pos);
            if d <= sensor_range && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((*squad_pos, d));
            }
        }
        if let Some((squad_pos, distance)) = best {
            reports.push(EmitterReport {
                position: *pos,
                distance,
                bearing_deg: bearing_deg(squad_pos, *pos),
                signal_dbm: signal_dbm(distance, *is_jammer),
                frequency_mhz: frequency_mhz(*pos, *is_jammer),
                is_jammer: *is_jammer,
                wave: *wave,
            });
        }
    }
    reports.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    reports
}

pub fn toggle_sigint_view(keyboard: Res<ButtonInput<KeyCode>>, mut state: ResMut<SigintState>) {
    if keyboard.just_pressed(KeyCode::KeyV) {
        state.open = !state.open;
    }
}

#[derive(Component)]
pub struct SigintMarker;

fn spawn_fan_line(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    a: Vec3,
    b: Vec3,
    color: Color,
    pulse: f32,
) {
    let mid = (a + b) * 0.5 + Vec3::Y * 0.25;
    let dir = (b - a).normalize_or_zero();
    let len = a.distance(b);
    let thickness = 0.10 + 0.03 * pulse;
    commands.spawn((
        SigintMarker,
        Transform::from_translation(mid)
            .with_rotation(Quat::from_rotation_arc(Vec3::Z, dir))
            .with_scale(Vec3::new(thickness, thickness, len)),
        Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: color,
            emissive: color.into(),
            perceptual_roughness: 0.4,
            ..default()
        })),
    ));
    commands.spawn((
        SigintMarker,
        Transform::from_translation(mid + Vec3::Y * 0.3)
            .with_scale(Vec3::splat(0.35 + 0.1 * pulse)),
        Mesh3d(meshes.add(Sphere::new(1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: color,
            emissive: color.into(),
            perceptual_roughness: 0.4,
            ..default()
        })),
    ));
}

fn emitter_color(is_jammer: bool) -> Color {
    if is_jammer {
        Color::srgb(0.85, 0.35, 0.95) // jammer emitter: bright purple
    } else {
        Color::srgb(0.55, 0.35, 0.90) // plain emitter: purple
    }
}

/// Purple fan lines from every live squad to every emitter within sensor
/// range, plus one purple ring per detected emitter. Only while the
/// SIGINT view is open and EW Sensors are researched. Rebuilt each frame,
/// like the comms overlay.
#[allow(clippy::too_many_arguments)]
pub fn update_sigint_overlay(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<SigintState>,
    research: Res<ResearchState>,
    markers: Query<Entity, With<SigintMarker>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    squads: Query<(&Squad, &Transform)>,
    enemies: Query<(&Enemy, &Transform)>,
) {
    for ent in &markers {
        commands.entity(ent).despawn();
    }
    if !state.open {
        return;
    }
    let sensor_range = research.sensor_range();
    if sensor_range <= 0.0 {
        return;
    }
    let pulse = (time.elapsed_secs() * 4.0).sin() * 0.5 + 0.5;
    let squad_positions: Vec<Vec3> = squads
        .iter()
        .filter(|(s, _)| s.hp > 0 && s.kind.has_sensors())
        .map(|(_, t)| t.translation)
        .collect();
    let live_enemies: Vec<(Vec3, bool)> = enemies
        .iter()
        .filter(|(e, _)| e.hp > 0)
        .map(|(e, t)| (t.translation, e.ew))
        .collect();
    for squad_pos in &squad_positions {
        for (enemy_pos, is_jammer) in &live_enemies {
            if squad_pos.distance(*enemy_pos) <= sensor_range {
                spawn_fan_line(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    *squad_pos,
                    *enemy_pos,
                    emitter_color(*is_jammer),
                    pulse,
                );
            }
        }
    }
    for (enemy_pos, is_jammer) in &live_enemies {
        if squad_positions
            .iter()
            .any(|sp| sp.distance(*enemy_pos) <= sensor_range)
        {
            let ring_col = emitter_color(*is_jammer);
            commands.spawn((
                SigintMarker,
                Transform::from_translation(*enemy_pos + Vec3::Y * 1.15),
                Mesh3d(meshes.add(Torus::new(1.6, 0.12))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: ring_col,
                    emissive: ring_col.into(),
                    perceptual_roughness: 0.4,
                    ..default()
                })),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearings_use_north_as_zero() {
        let origin = Vec3::new(0.0, 0.0, 0.0);
        assert!((bearing_deg(origin, Vec3::new(10.0, 0.0, 0.0)) - 90.0).abs() < 1e-4);
        assert!(bearing_deg(origin, Vec3::new(0.0, 0.0, -10.0)).abs() < 1e-4);
        assert!((bearing_deg(origin, Vec3::new(0.0, 0.0, 10.0)) - 180.0).abs() < 1e-4);
        assert!((bearing_deg(origin, Vec3::new(-10.0, 0.0, 0.0)) - 270.0).abs() < 1e-4);
    }

    #[test]
    fn signal_and_frequency_are_deterministic() {
        assert_eq!(signal_dbm(0.0, false), -30.0);
        assert_eq!(signal_dbm(0.0, true), -22.0);
        assert_eq!(signal_dbm(24.0, false), -42.0);
        assert_eq!(signal_dbm(24.0, true), -34.0);
        assert_eq!(frequency_mhz(Vec3::ZERO, false), 900.0);
        assert_eq!(frequency_mhz(Vec3::ZERO, true), 1150.0);
        assert_eq!(frequency_mhz(Vec3::new(10.0, 0.0, 10.0), false), 1050.0);
    }

    #[test]
    fn detect_emitters_uses_nearest_squad_and_sensor_range() {
        let squads = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(15.0, 0.0, 0.0)];
        let enemies = vec![
            (Vec3::new(10.0, 0.0, 0.0), false, 1), // 10 from squad 1, 5 from squad 2
            (Vec3::new(30.0, 0.0, 0.0), true, 2),  // out of range 12 for both
            (Vec3::new(-12.0, 0.0, 0.0), true, 1), // exactly at range from squad 1
        ];
        let reports = detect_emitters(&squads, &enemies, 12.0);
        assert_eq!(reports.len(), 2);
        // Nearest squad (15) reports the first emitter at distance 5, bearing west.
        assert_eq!(reports[0].distance, 5.0);
        assert!((reports[0].bearing_deg - 270.0).abs() < 1e-4);
        assert!(!reports[0].is_jammer);
        assert_eq!(reports[0].wave, 1);
        // The jammer at exactly sensor range is reported.
        assert_eq!(reports[1].distance, 12.0);
        assert!(reports[1].is_jammer);
        assert_eq!(reports[1].signal_dbm, signal_dbm(12.0, true));
        // Nothing detected with no sensor range.
        assert!(detect_emitters(&squads, &enemies, 0.0).is_empty());
    }
}
