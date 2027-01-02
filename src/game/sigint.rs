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

use super::research::{CommsBranch, ResearchState};
use super::tactical::EnemySnapshot;
use super::terrain::TerrainData;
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
/// squad, sorted by distance. Inputs are the `TacticalState` snapshot
/// slices, so callers need no per-frame `Vec` copies. An emitter beyond
/// every squad's sensor range is not reported.
pub fn detect_emitters(
    sensor_positions: &[(Entity, Vec3)],
    enemies: &[EnemySnapshot],
    sensor_range: f32,
) -> Vec<EmitterReport> {
    let mut reports = Vec::new();
    for enemy in enemies {
        let pos = enemy.position;
        let mut best: Option<(Vec3, f32)> = None;
        for (_, squad_pos) in sensor_positions {
            let d = squad_pos.distance(pos);
            if d <= sensor_range && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((*squad_pos, d));
            }
        }
        if let Some((squad_pos, distance)) = best {
            reports.push(EmitterReport {
                position: pos,
                distance,
                bearing_deg: bearing_deg(squad_pos, pos),
                signal_dbm: signal_dbm(distance, enemy.ew),
                frequency_mhz: frequency_mhz(pos, enemy.ew),
                is_jammer: enemy.ew,
                wave: enemy.wave,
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

pub fn toggle_sigint_view(
    keyboard: Res<ButtonInput<KeyCode>>,
    research: Res<ResearchState>,
    mut state: ResMut<SigintState>,
) {
    if keyboard.just_pressed(KeyCode::KeyV) {
        if research.level(CommsBranch::EwSensors) > 0 {
            state.open = !state.open;
        } else {
            state.open = false;
        }
    }
}

fn draw_fan_line(
    gizmos: &mut Gizmos,
    terrain: &TerrainData,
    a: Vec3,
    b: Vec3,
    color: Color,
    pulse: f32,
) {
    const SEGMENTS: usize = 8;
    let arc_height = (a.distance(b) * 0.14).clamp(1.2, 4.0);
    let mut prev = Vec3::ZERO;
    let mut mid_pt = Vec3::ZERO;
    for i in 0..=SEGMENTS {
        let t = i as f32 / SEGMENTS as f32;
        let p = a.lerp(b, t);
        let arc = 4.0 * t * (1.0 - t) * arc_height;
        let y = p.y.max(terrain.surface_y(p.x, p.z) + 0.55) + arc;
        let pt = Vec3::new(p.x, y, p.z);
        if i > 0 {
            gizmos.line(prev, pt, color);
        }
        if i == SEGMENTS / 2 {
            mid_pt = pt;
        }
        prev = pt;
    }
    gizmos.sphere(
        Isometry3d::from_translation(mid_pt),
        0.35 + 0.1 * pulse,
        color,
    );
}

fn emitter_color(is_jammer: bool) -> Color {
    if is_jammer {
        Color::srgb(0.85, 0.35, 0.95) // jammer emitter: bright purple
    } else {
        Color::srgb(0.55, 0.35, 0.90) // plain emitter: purple
    }
}

/// Purple fan lines from every live squad to every emitter within sensor
/// range, plus one purple ring per detected emitter. Drawn with `Gizmos`
/// (no entity or asset churn) only while the SIGINT view is open and
/// EW Sensors are researched.
#[allow(clippy::too_many_arguments)]
pub fn update_sigint_overlay(
    mut gizmos: Gizmos,
    time: Res<Time>,
    state: Res<SigintState>,
    tactical: Res<super::tactical::TacticalState>,
    terrain: Res<TerrainData>,
) {
    if !state.open {
        return;
    }
    let sensor_range = tactical.sensor_range;
    if sensor_range <= 0.0 {
        return;
    }
    let pulse = (time.elapsed_secs() * 4.0).sin() * 0.5 + 0.5;
    // Live sensor positions and enemies come from the snapshot,
    // which already excludes `Dead` units.
    for (_, squad_pos) in &tactical.sensor_positions {
        for enemy in &tactical.enemies {
            if squad_pos.distance(enemy.position) <= sensor_range {
                draw_fan_line(
                    &mut gizmos,
                    &terrain,
                    *squad_pos,
                    enemy.position,
                    emitter_color(enemy.ew),
                    pulse,
                );
            }
        }
    }
    for enemy in &tactical.enemies {
        if tactical
            .sensor_positions
            .iter()
            .any(|(_, sp)| sp.distance(enemy.position) <= sensor_range)
        {
            let ring_y = terrain.surface_y(enemy.position.x, enemy.position.z) + 0.25;
            let ring_iso = Isometry3d::new(
                Vec3::new(enemy.position.x, ring_y, enemy.position.z),
                Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            );
            gizmos.circle(ring_iso, 1.6, emitter_color(enemy.ew));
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
        let squads = vec![
            (Entity::from_raw_u32(1).expect("test entity"), Vec3::new(0.0, 0.0, 0.0)),
            (Entity::from_raw_u32(2).expect("test entity"), Vec3::new(15.0, 0.0, 0.0)),
        ];
        let enemy = |id: u32, position: Vec3, ew: bool, wave: u32| EnemySnapshot {
            entity: Entity::from_raw_u32(id).expect("test entity"),
            hp: 12,
            max_hp: 12,
            position,
            ew,
            wave,
        };
        let enemies = vec![
            enemy(3, Vec3::new(10.0, 0.0, 0.0), false, 1), // 10 from squad 1, 5 from squad 2
            enemy(4, Vec3::new(30.0, 0.0, 0.0), true, 2), // out of range 12 for both
            enemy(5, Vec3::new(-12.0, 0.0, 0.0), true, 1), // exactly at range from squad 1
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

    #[test]
    fn toggle_sigint_gated_on_ew_sensors() {
        let mut world = World::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyV);
        world.insert_resource(keys);
        world.init_resource::<ResearchState>();
        world.init_resource::<SigintState>();

        let mut schedule = Schedule::default();
        schedule.add_systems(toggle_sigint_view);

        // Without EW_SENSORS researched, pressing V keeps SIGINT closed.
        schedule.run(&mut world);
        assert!(!world.resource::<SigintState>().open);

        // Once researched, pressing V opens it.
        world.resource_mut::<ResearchState>().comms[CommsBranch::EwSensors.index()] = 1;
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyV);
        schedule.run(&mut world);
        assert!(world.resource::<SigintState>().open);
    }
}
