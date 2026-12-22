//! Comms overlay (GDD §5): emissive rings mark squads (green) and enemies
//! (red), link lines connect friendly squads with quality-colored emissive
//! cylinders. Rebuilt each frame from live entities — cheap for M1's small scale.

use bevy::prelude::*;

use super::enemy::Enemy;
use super::research::ResearchState;
use super::world::Squad;

/// Marker component so the overlay can despawn old visuals each frame.
#[derive(Component)]
pub struct OverlayMarker;

const SQUAD_COLOR: Color = Color::srgb(0.55, 0.85, 0.55);
const ENEMY_COLOR: Color = Color::srgb(0.95, 0.45, 0.40);
const LINK_COLOR: Color = Color::srgb(0.70, 0.85, 0.55);

pub fn update_comms_overlay(
    mut commands: Commands,
    markers: Query<Entity, With<OverlayMarker>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    squads: Query<(&Squad, &Transform)>,
    enemies: Query<(&Enemy, &Transform)>,
    research: Res<ResearchState>,
) {
    // Clear old markers.
    for ent in &markers {
        commands.entity(ent).despawn();
    }

    let mut squad_positions = Vec::new();
    for (squad, transform) in squads.iter() {
        if squad.hp <= 0 {
            continue;
        }
        squad_positions.push(transform.translation);
        // Emissive ring above the squad.
        commands.spawn((
            OverlayMarker,
            Transform::from_translation(transform.translation + Vec3::Y * 1.4)
                .with_scale(Vec3::splat(1.0)),
            Mesh3d(meshes.add(Torus::new(1.6, 0.12))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: SQUAD_COLOR,
                emissive: SQUAD_COLOR.into(),
                perceptual_roughness: 0.4,
                ..default()
            })),
        ));
    }

    // Link lines between all friendly squads (straight emissive cylinders).
    for i in 0..squad_positions.len() {
        for j in (i + 1)..squad_positions.len() {
            let a = squad_positions[i];
            let b = squad_positions[j];
            let mid = (a + b) * 0.5 + Vec3::Y * 0.25;
            let dir = (b - a).normalize_or_zero();
            let len = a.distance(b);
            let thickness = 0.12 + 0.06 * f32::from(research.max_comms_level());
            commands.spawn((
                OverlayMarker,
                Transform::from_translation(mid)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Z, dir))
                    .with_scale(Vec3::new(thickness, thickness, len)),
                Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: LINK_COLOR,
                    emissive: LINK_COLOR.into(),
                    perceptual_roughness: 0.4,
                    ..default()
                })),
            ));
        }
    }

    for (enemy, transform) in enemies.iter() {
        if enemy.hp <= 0 {
            continue;
        }
        commands.spawn((
            OverlayMarker,
            Transform::from_translation(transform.translation + Vec3::Y * 1.15),
            Mesh3d(meshes.add(Cone::new(1.1, 1.4))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: ENEMY_COLOR,
                emissive: ENEMY_COLOR.into(),
                perceptual_roughness: 0.4,
                ..default()
            })),
        ));
    }
}
