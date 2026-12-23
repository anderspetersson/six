//! Enemy AI — M1 had a single wave. M3 (GDD §6): the enemy gets harder and
//! harder to beat. Waves scale in size, HP, damage and speed; from wave 2 on,
//! every third enemy is an EW unit that projects a jamming field. The jam
//! field halves the attack damage of any squad inside its radius and paints
//! overlapping links dark red on the comms overlay.

use super::research::ResearchState;
use super::world::{MAP_EXTENT, Squad};
use bevy::prelude::*;

/// Enemies per wave: wave 1 = 3, grows by 1 each wave.
pub fn wave_size(wave: u32) -> usize {
    2 + wave as usize
}

/// HP of an enemy in `wave` (1-indexed).
fn wave_hp(wave: u32) -> i32 {
    12 + (wave - 1) as i32 * 6
}

/// Attack damage of an enemy in `wave`.
fn wave_damage(wave: u32) -> i32 {
    2 + ((wave - 1) / 2) as i32
}

/// Move speed of an enemy in `wave`.
fn wave_speed(wave: u32) -> f32 {
    2.2 + (wave - 1) as f32 * 0.25
}

/// Number of waves in a mission. Survive this many and the mission succeeds.
pub const FINAL_WAVE: u32 = 3;

/// Radius of an EW unit's jamming field.
pub const JAM_RADIUS: f32 = 9.0;

/// A hostile unit — blocky red counter. EW units project a jamming field.
#[derive(Component)]
pub struct Enemy {
    pub hp: i32,
    pub max_hp: i32,
    pub attack_range: f32,
    pub attack_damage: i32,
    pub move_speed: f32,
    pub attack_cooldown: f32,
    pub attack_timer: f32,
    /// True if this unit projects a jamming field (EW ability).
    pub ew: bool,
    /// Wave this unit was spawned in.
    pub wave: u32,
}

/// Mission-wide enemy wave state.
#[derive(Resource)]
pub struct WaveState {
    pub wave: u32,
    pub phase: WavePhase,
    pub cooldown: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WavePhase {
    /// An active wave is in the field.
    Active,
    /// Enemies cleared; waiting for the next wave to spawn.
    Cooldown,
}

impl Default for WaveState {
    fn default() -> Self {
        Self {
            wave: 1,
            phase: WavePhase::Active,
            cooldown: 0.0,
        }
    }
}

pub const WAVE_COOLDOWN: f32 = 8.0;

fn spawn_one(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    pos: Vec3,
    wave: u32,
    idx: usize,
    ew: bool,
) {
    let enemy_color = if ew {
        Color::srgb(0.42, 0.25, 0.38) // dark maroon for EW units
    } else {
        Color::srgb(0.65, 0.35, 0.32) // rust red
    };
    let top_color = if ew {
        Color::srgb(0.34, 0.20, 0.30)
    } else {
        Color::srgb(0.55, 0.28, 0.25)
    };
    let hp = wave_hp(wave);

    let body = commands
        .spawn((
            Enemy {
                hp,
                max_hp: hp,
                attack_range: 5.0,
                attack_damage: wave_damage(wave),
                move_speed: wave_speed(wave),
                attack_cooldown: 1.6,
                attack_timer: 0.0,
                ew,
                wave,
            },
            Name::new(format!("Enemy W{} {}", wave, idx + 1)),
            Transform::from_translation(pos + Vec3::Y * 0.35),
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
                base_color: top_color,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    });
}

/// Spawn the given wave at a staggered row across the south edge.
pub fn spawn_wave(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    wave: u32,
) {
    let n = wave_size(wave);
    let spread = 12.0;
    for i in 0..n {
        let x = if n == 1 {
            0.0
        } else {
            (i as f32 / (n - 1) as f32 - 0.5) * spread * 2.0
        };
        let z = -MAP_EXTENT + 6.0 + (i % 2) as f32 * 3.0;
        let ew = wave >= 2 && i % 3 == 2; // every third unit is EW from wave 2
        spawn_one(
            commands,
            meshes,
            materials,
            Vec3::new(x, 0.0, z),
            wave,
            i,
            ew,
        );
    }
}

pub fn spawn_enemies(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    spawn_wave(&mut commands, &mut meshes, &mut materials, 1);
}

/// Spawn the next wave after the cooldown, or do nothing.
pub fn manage_waves(
    mut commands: Commands,
    time: Res<Time>,
    mut wave: ResMut<WaveState>,
    enemies: Query<&Enemy>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if wave.phase == WavePhase::Active {
        let alive = enemies.iter().filter(|e| e.hp > 0).count();
        if alive == 0 {
            if wave.wave >= FINAL_WAVE {
                // Final wave cleared; mission success handled by check_mission_status.
                wave.phase = WavePhase::Cooldown;
                wave.cooldown = f32::MAX;
            } else {
                wave.phase = WavePhase::Cooldown;
                wave.cooldown = WAVE_COOLDOWN;
            }
        }
        return;
    }

    // Cooldown phase.
    if wave.cooldown == f32::MAX {
        return; // mission complete (final wave cleared)
    }
    wave.cooldown -= time.delta_secs();
    if wave.cooldown <= 0.0 {
        wave.wave += 1;
        wave.phase = WavePhase::Active;
        spawn_wave(&mut commands, &mut meshes, &mut materials, wave.wave);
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

/// Whether a squad at `pos` is inside any EW jamming field.
pub fn jammed(pos: Vec3, enemies: &[(Vec3, bool)]) -> bool {
    enemies
        .iter()
        .any(|(epos, ew)| *ew && pos.distance(*epos) <= JAM_RADIUS)
}

/// Resolve combat: squads damage nearest in-range enemy; enemies damage squads
/// (cooldown-gated). Jammed squads deal half damage. Dead enemies are despawned
/// by `enemy_ai`.
pub fn resolve_combat(
    time: Res<Time>,
    mut research: ResMut<ResearchState>,
    mut enemies: Query<(Entity, &mut Enemy, &Transform)>,
    mut squads: Query<(Entity, &mut Squad, &Transform)>,
) {
    let dt = time.delta_secs();

    let enemy_info: Vec<(Vec3, bool)> = enemies
        .iter()
        .filter(|(_, e, _)| e.hp > 0)
        .map(|(_, e, t)| (t.translation, e.ew))
        .collect();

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
            let mut dmg = 2;
            if jammed(sq_pos, &enemy_info) {
                dmg = 1; // jam field halves output
            }
            enemy.hp -= dmg;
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
