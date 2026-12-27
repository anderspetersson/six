//! Comms overlay (GDD §5): link lines connect friendly squads and HQ
//! with quality-colored emissive cylinders, health bars float above
//! every unit, EW jammers show their jam-radius ring, and the selected
//! unit shows a subtle flat cyan backing under its symbol plus a
//! destination marker. Rebuilt each frame.

use bevy::prelude::*;

use super::enemy::{Enemy, JAM_RADIUS};
use super::player::PlayerState;
use super::research::ResearchState;
use super::world::{HQNode, Squad};

#[derive(Component)]
pub struct OverlayMarker;

pub enum LinkQuality {
    Good,
    Degraded,
    OutOfRange,
    Jammed,
}

/// Link quality from distance vs link range, plus jamming.
pub fn link_quality(distance: f32, link_range: f32, jammed: bool) -> LinkQuality {
    if jammed {
        return LinkQuality::Jammed;
    }
    if distance > link_range {
        return LinkQuality::OutOfRange;
    }
    if distance < link_range * 0.6 {
        LinkQuality::Good
    } else {
        LinkQuality::Degraded
    }
}

fn color_for(q: &LinkQuality) -> Color {
    match q {
        // Palette aligned with the modern tactical HUD (theme.rs).
        LinkQuality::Good => Color::srgb(0.20, 0.83, 0.60),
        LinkQuality::Degraded => Color::srgb(0.98, 0.75, 0.14),
        LinkQuality::OutOfRange => Color::srgb(0.39, 0.45, 0.55),
        LinkQuality::Jammed => Color::srgb(0.75, 0.14, 0.18),
    }
}

fn spawn_link(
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
    let thickness = (0.10 + 0.03 * pulse)
        * if color == Color::srgb(0.39, 0.45, 0.55) {
            0.65
        } else {
            1.0
        };
    commands.spawn((
        OverlayMarker,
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
    // Midpoint pulse node.
    commands.spawn((
        OverlayMarker,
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

fn spawn_health_bar(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    hp: i32,
    max_hp: i32,
    good: bool,
) {
    let frac = (hp as f32 / max_hp.max(1) as f32).clamp(0.0, 1.0);
    let y = pos.y + 1.9;
    commands.spawn((
        OverlayMarker,
        Transform::from_xyz(pos.x, y, pos.z).with_scale(Vec3::new(2.5, 0.10, 0.34)),
        Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.06, 0.08, 0.12),
            perceptual_roughness: 0.7,
            ..default()
        })),
    ));
    if frac > 0.0 {
        let col = if !good || frac < 0.35 {
            Color::srgb(0.97, 0.44, 0.44)
        } else if frac < 0.7 {
            Color::srgb(0.98, 0.75, 0.14)
        } else {
            Color::srgb(0.20, 0.83, 0.60)
        };
        commands.spawn((
            OverlayMarker,
            Transform::from_xyz(pos.x - 1.2 + 1.2 * frac, y + 0.02, pos.z).with_scale(Vec3::new(
                2.4 * frac,
                0.10,
                0.24,
            )),
            Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: col,
                emissive: col.into(),
                perceptual_roughness: 0.3,
                ..default()
            })),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_comms_overlay(
    mut commands: Commands,
    time: Res<Time>,
    player: Res<PlayerState>,
    markers: Query<Entity, With<OverlayMarker>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    squads: Query<(Entity, &Squad, &Transform)>,
    enemies: Query<(&Enemy, &Transform)>,
    hqs: Query<(&HQNode, &Transform)>,
    research: Res<ResearchState>,
) {
    for ent in &markers {
        commands.entity(ent).despawn();
    }
    let pulse = (time.elapsed_secs() * 4.0).sin() * 0.5 + 0.5;
    let link_range = research.link_range();
    let jammer_positions: Vec<Vec3> = enemies
        .iter()
        .filter(|(e, _)| e.hp > 0 && e.ew)
        .map(|(_, t)| t.translation)
        .collect();
    let jammed_at = |p: Vec3| {
        jammer_positions
            .iter()
            .any(|jp| p.distance(*jp) < JAM_RADIUS)
    };

    let mut squad_positions: Vec<(Entity, Vec3)> = Vec::new();
    for (ent, squad, transform) in squads.iter() {
        if squad.hp <= 0 {
            continue;
        }
        squad_positions.push((ent, transform.translation));
        spawn_health_bar(
            &mut commands,
            &mut meshes,
            &mut materials,
            transform.translation,
            squad.hp,
            squad.max_hp,
            true,
        );
        if player.selected == Some(ent) {
            // Soft cyan backing + crisp pulsing selection ring.
            commands.spawn((
                OverlayMarker,
                Transform::from_translation(transform.translation - Vec3::Y * 0.02)
                    .with_scale(squad.kind.icon_scale() * 1.14),
                Mesh3d(meshes.add(Plane3d::default())),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgba(0.22, 0.74, 0.97, 0.24),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    ..default()
                })),
            ));
            let ring_radius = squad.kind.icon_scale().x * 0.62 * (1.0 + 0.05 * pulse);
            commands.spawn((
                OverlayMarker,
                Transform::from_translation(transform.translation + Vec3::Y * 0.04)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                    .with_scale(Vec3::new(ring_radius, ring_radius, 1.0)),
                Mesh3d(meshes.add(Torus::new(1.0, 0.055))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb(0.22, 0.74, 0.97),
                    emissive: Color::srgb(0.22, 0.74, 0.97).into(),
                    unlit: true,
                    ..default()
                })),
            ));
        }
        if player.selected == Some(ent)
            && let Some(dest) = squad.destination
        {
            commands.spawn((
                OverlayMarker,
                // `dest` already carries the terrain height (see player::handle_input).
                Transform::from_translation(dest + Vec3::Y * 0.2)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                    .with_scale(Vec3::splat(0.8 + 0.2 * pulse)),
                Mesh3d(meshes.add(Torus::new(1.0, 0.14))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb(0.35, 0.9, 0.95),
                    emissive: Color::srgb(0.35, 0.9, 0.95).into(),
                    perceptual_roughness: 0.4,
                    ..default()
                })),
            ));
        }
    }

    // Links: HQ <-> squads and squad <-> squad, colored by quality.
    let mut endpoints: Vec<Vec3> = Vec::new();
    for (_, t) in hqs.iter() {
        endpoints.push(t.translation);
    }
    let hq_count = endpoints.len();
    for (_, p) in &squad_positions {
        endpoints.push(*p);
    }
    for i in 0..endpoints.len() {
        for j in (i + 1)..endpoints.len() {
            if i < hq_count && j < hq_count {
                continue;
            } // no HQ-HQ links
            let a = endpoints[i];
            let b = endpoints[j];
            let q = link_quality(
                a.distance(b),
                link_range,
                jammed_at((a + b) * 0.5) || jammed_at(a) || jammed_at(b),
            );
            spawn_link(
                &mut commands,
                &mut meshes,
                &mut materials,
                a,
                b,
                color_for(&q),
                pulse,
            );
        }
    }

    for (enemy, transform) in enemies.iter() {
        if enemy.hp <= 0 {
            continue;
        }
        spawn_health_bar(
            &mut commands,
            &mut meshes,
            &mut materials,
            transform.translation,
            enemy.hp,
            enemy.max_hp,
            false,
        );
        if enemy.ew {
            let s = (JAM_RADIUS / 1.6) * (1.0 + 0.05 * pulse);
            commands.spawn((
                OverlayMarker,
                Transform::from_translation(transform.translation + Vec3::Y * 0.15)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                    .with_scale(Vec3::splat(s)),
                Mesh3d(meshes.add(Torus::new(1.6, 0.12))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb(0.55, 0.12, 0.14),
                    emissive: Color::srgb(0.55, 0.12, 0.14).into(),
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
    fn quality_thresholds() {
        assert!(matches!(link_quality(5.0, 18.0, false), LinkQuality::Good));
        assert!(matches!(
            link_quality(15.0, 18.0, false),
            LinkQuality::Degraded
        ));
        assert!(matches!(
            link_quality(20.0, 18.0, false),
            LinkQuality::OutOfRange
        ));
        assert!(matches!(link_quality(5.0, 18.0, true), LinkQuality::Jammed));
    }
}
