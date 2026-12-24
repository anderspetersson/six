//! Transient combat feedback: expanding rings on kills/hits and short
//! tracer lines when a squad fires. Effects freeze with the sim clock.

use super::SimClock;
use bevy::prelude::*;

#[derive(Component)]
pub struct Effect {
    pub age: f32,
    pub lifetime: f32,
    pub grow: bool,
    pub base_scale: Vec3,
}

pub fn spawn_burst(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    color: Color,
) {
    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: 0.6,
            grow: true,
            base_scale: Vec3::splat(1.0),
        },
        Transform::from_translation(pos + Vec3::Y * 0.6)
            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        Mesh3d(meshes.add(Torus::new(1.2, 0.18))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: color,
            emissive: color.into(),
            perceptual_roughness: 0.4,
            ..default()
        })),
    ));
}

/// A brief line from `a` to `b` (a shot tracer).
pub fn spawn_tracer(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    a: Vec3,
    b: Vec3,
    color: Color,
) {
    let mid = (a + b) * 0.5 + Vec3::Y * 0.5;
    let dir = (b - a).normalize_or_zero();
    let len = a.distance(b);
    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: 0.15,
            grow: false,
            base_scale: Vec3::new(0.08, 0.08, len),
        },
        Transform::from_translation(mid).with_rotation(Quat::from_rotation_arc(Vec3::Z, dir)),
        Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: color,
            emissive: color.into(),
            perceptual_roughness: 0.4,
            ..default()
        })),
    ));
}

pub fn update_effects(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<SimClock>,
    mut effects: Query<(Entity, &mut Effect, &mut Transform)>,
) {
    if !clock.running {
        return;
    }
    let dt = time.delta_secs() * clock.speed;
    for (ent, mut effect, mut transform) in effects.iter_mut() {
        effect.age += dt;
        if effect.age >= effect.lifetime {
            commands.entity(ent).despawn();
            continue;
        }
        if effect.grow {
            let s = 1.0 + effect.age * 2.2;
            transform.scale = effect.base_scale * s;
        }
    }
}
