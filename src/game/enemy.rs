//! Enemy AI for M1: hostile units advance toward friendly squads and attack;
//! squads respond when in range. One enemy wave per mission.

use super::research::ResearchState;
use super::world::{MAP_EXTENT, Squad};
use bevy::prelude::*;

/// A hostile unit — blocky red counter.
#[derive(Component)]
pub struct Enemy {
    pub hp: i32,
    pub max_hp: i32,
    pub attack_range: f32,
    pub attack_damage: i32,
    pub move_speed: f32,
    pub attack_cooldown: f32,
    pub attack_timer: f32,
}

pub fn spawn_enemies(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let enemy_color = Color::srgb(0.65, 0.35, 0.32); // rust red
    let positions = [
        Vec3::new(-8.0, 0.0, -MAP_EXTENT + 8.0),
        Vec3::new(0.0, 0.0, -MAP_EXTENT + 6.0),
        Vec3::new(8.0, 0.0, -MAP_EXTENT + 9.0),
    ];

    for (idx, pos) in positions.iter().enumerate() {
        let body = commands
            .spawn((
                Enemy {
                    hp: 12,
                    max_hp: 12,
                    attack_range: 5.0,
                    attack_damage: 2,
                    move_speed: 2.2,
                    attack_cooldown: 1.6,
                    attack_timer: 0.0,
                },
                Name::new(format!("Enemy {}", idx + 1)),
                Transform::from_translation(*pos + Vec3::Y * 0.35),
                Mesh3d(meshes.add(Cuboid::new(1.4, 0.7, 2.2))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: enemy_color,
                    perceptual_roughness: 1.0,
                    ..default()
                })),
            ))
            .id();

        commands.entity(body).with_children(|parent| {
            parent.spawn((
                Name::new("enemy_top"),
                Transform::from_xyz(0.0, 0.55, -0.15),
                Mesh3d(meshes.add(Cuboid::new(0.9, 0.4, 1.0))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb(0.55, 0.28, 0.25),
                    perceptual_roughness: 1.0,
                    ..default()
                })),
            ));
        });
    }
}

/// Enemies move toward their nearest living squad and are despawned when dead.
pub fn enemy_ai(
    mut commands: Commands,
    time: Res<Time>,
    mut enemies: Query<(Entity, &mut Enemy, &Transform)>,
    squads: Query<(&Squad, &Transform)>,
) {
    let dt = time.delta_secs();

    let targets: Vec<Vec3> = squads
        .iter()
        .filter(|(s, _)| s.hp > 0)
        .map(|(_, t)| t.translation)
        .collect();

    let mut to_remove = Vec::new();

    for (ent, enemy, transform) in enemies.iter_mut() {
        if enemy.hp <= 0 {
            to_remove.push(ent);
            continue;
        }
        let mut best_dist = f32::MAX;
        let mut best_pos = None;
        for pos in targets.iter() {
            let d = transform.translation.distance(*pos);
            if d < best_dist {
                best_dist = d;
                best_pos = Some(*pos);
            }
        }
        let Some(target_pos) = best_pos else { continue };

        if best_dist > enemy.attack_range {
            let dir = (target_pos - transform.translation).normalize_or_zero();
            let mut new_transform = transform.clone();
            new_transform.translation += dir * enemy.move_speed * dt;
            new_transform.translation.x =
                new_transform.translation.x.clamp(-MAP_EXTENT, MAP_EXTENT);
            new_transform.translation.z =
                new_transform.translation.z.clamp(-MAP_EXTENT, MAP_EXTENT);
            commands.entity(ent).insert(new_transform);
        }
    }

    for ent in to_remove {
        commands.entity(ent).despawn();
    }
}

/// Resolve combat: squads damage nearest in-range enemy; enemies damage squads
/// (cooldown-gated). Dead enemies are despawned by `enemy_ai`.
pub fn resolve_combat(
    time: Res<Time>,
    mut research: ResMut<ResearchState>,
    mut enemies: Query<(Entity, &mut Enemy, &Transform)>,
    mut squads: Query<(Entity, &mut Squad, &Transform)>,
) {
    let dt = time.delta_secs();

    // Squads attack nearest in-range enemy (2 dmg per engagement window).
    for (_ent, squad, squad_transform) in squads.iter_mut() {
        if squad.hp <= 0 {
            continue;
        }
        let sq_pos = squad_transform.translation;
        let mut best_dist = f32::MAX;
        let mut best_enemy: Option<Entity> = None;
        for (ent, enemy, enemy_transform) in enemies.iter() {
            if enemy.hp <= 0 {
                continue;
            }
            let d = sq_pos.distance(enemy_transform.translation);
            if d <= 5.0 && d < best_dist {
                best_dist = d;
                best_enemy = Some(ent);
            }
        }
        if let Some(ent) = best_enemy {
            let Ok((_, mut enemy, _)) = enemies.get_mut(ent) else {
                continue;
            };
            enemy.hp -= 2;
            if enemy.hp <= 0 {
                research.grant_xp(super::research::XP_PER_KILL);
            }
        }
    }

    // Enemies attack nearest in-range squad (cooldown-gated).
    for (_ent, mut enemy, enemy_transform) in enemies.iter_mut() {
        if enemy.hp <= 0 {
            continue;
        }
        enemy.attack_timer -= dt;
        if enemy.attack_timer > 0.0 {
            continue;
        }
        let epos = enemy_transform.translation;
        let mut best_dist = f32::MAX;
        let mut best_entity: Option<Entity> = None;
        for (ent, squad, squad_transform) in squads.iter() {
            if squad.hp <= 0 {
                continue;
            }
            let d = epos.distance(squad_transform.translation);
            if d <= enemy.attack_range && d < best_dist {
                best_dist = d;
                best_entity = Some(ent);
            }
        }
        if let Some(ent) = best_entity {
            let Ok((_, mut squad, _)) = squads.get_mut(ent) else {
                continue;
            };
            squad.hp -= enemy.attack_damage;
            if squad.hp < 0 {
                squad.hp = 0;
            }
            enemy.attack_timer = enemy.attack_cooldown;
        }
    }
}
