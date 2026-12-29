//! Transient combat feedback: expanding rings on kills/hits and short
//! tracer lines when a squad fires. Effects age in `FixedUpdate`, so
//! they freeze when `Time<Virtual>` is paused.

use super::TICK_DELTA_SECONDS;
use bevy::prelude::*;

#[derive(Component)]
pub struct Effect {
    pub age: f32,
    pub lifetime: f32,
    pub grow: bool,
    pub base_scale: Vec3,
}

/// Shared meshes and materials for combat effects, built once at startup
/// so shots and kills never allocate GPU assets per event.
#[derive(Resource)]
pub struct EffectAssets {
    pub unit_cuboid: Handle<Mesh>,
    pub burst_torus: Handle<Mesh>,
    pub tracer_infantry: Handle<StandardMaterial>,
    pub tracer_mortar: Handle<StandardMaterial>,
    pub tracer_artillery: Handle<StandardMaterial>,
    pub burst_enemy: Handle<StandardMaterial>,
    pub burst_squad: Handle<StandardMaterial>,
    pub burst_indirect: Handle<StandardMaterial>,
}

fn emissive_material(
    materials: &mut Assets<StandardMaterial>,
    color: Color,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: color,
        emissive: color.into(),
        perceptual_roughness: 0.4,
        ..default()
    })
}

pub fn build_effect_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(EffectAssets {
        unit_cuboid: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        burst_torus: meshes.add(Torus::new(1.2, 0.18)),
        tracer_infantry: emissive_material(&mut materials, Color::srgb(0.95, 0.85, 0.45)),
        tracer_mortar: emissive_material(&mut materials, Color::srgb(0.95, 0.65, 0.25)),
        tracer_artillery: emissive_material(&mut materials, Color::srgb(1.0, 0.92, 0.72)),
        burst_enemy: emissive_material(&mut materials, Color::srgb(0.95, 0.45, 0.35)),
        burst_squad: emissive_material(&mut materials, Color::srgb(0.95, 0.65, 0.35)),
        burst_indirect: emissive_material(&mut materials, Color::srgb(1.0, 0.42, 0.08)),
    });
}

pub fn spawn_burst(
    commands: &mut Commands,
    assets: &EffectAssets,
    pos: Vec3,
    material: Handle<StandardMaterial>,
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
        Mesh3d(assets.burst_torus.clone()),
        MeshMaterial3d(material),
    ));
}

/// A brief line from `a` to `b` (a shot tracer).
pub fn spawn_tracer(
    commands: &mut Commands,
    assets: &EffectAssets,
    a: Vec3,
    b: Vec3,
    material: Handle<StandardMaterial>,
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
        Mesh3d(assets.unit_cuboid.clone()),
        MeshMaterial3d(material),
    ));
}

pub fn update_effects(
    mut commands: Commands,
    mut effects: Query<(Entity, &mut Effect, &mut Transform)>,
) {
    // Fixed timestep: one age step per `FixedUpdate` run.
    let dt = TICK_DELTA_SECONDS;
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
