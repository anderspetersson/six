//! Enemy AI — M1 had a single wave. M3 (GDD §6): the enemy gets harder and
//! harder to beat. Waves scale in size, HP, damage and speed; from wave 2 on,
//! every third enemy is an EW unit that projects a jamming field. The jam
//! field halves the attack damage of any squad inside its radius and paints
//! overlapping links dark red on the comms overlay.

use super::research::ResearchState;
use super::terrain::{GroundAnchored, shift};
use super::world::{MAP_EXTENT, Squad, UnitKind};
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

/// A hostile unit — a flat red X map-symbol icon (issue #12).
/// EW units project a jamming field and get the maroon/arcs variant.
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
    icons: &super::icons::IconSet,
    world: &bevytiles::config::WorldConfig,
    pos: Vec3,
    wave: u32,
    idx: usize,
    ew: bool,
) {
    let hp = wave_hp(wave);
    commands.spawn((
        GroundAnchored { offset: 0.2 },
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
        Transform::from_translation(shift(world, pos)).with_scale(if ew {
            Vec3::new(4.0, 1.0, 4.0)
        } else {
            Vec3::new(3.8, 1.0, 3.8)
        }),
        Mesh3d(icons.plane.clone()),
        MeshMaterial3d(if ew {
            icons.enemy_ew.clone()
        } else {
            icons.enemy.clone()
        }),
    ));
}

/// Spawn position of the `i`-th enemy of a wave of `n` enemies: a
/// staggered column down the east edge (hostile side), so waves
/// enter from the east and move west toward the NATO squads.
pub fn enemy_spawn_position(i: usize, n: usize) -> Vec3 {
    let spread = 12.0;
    let z = if n == 1 {
        0.0
    } else {
        (i as f32 / (n - 1) as f32 - 0.5) * spread * 2.0
    };
    Vec3::new(MAP_EXTENT - 6.0, 0.0, z + (i % 2) as f32 * 3.0)
}

/// Spawn the given wave along the east edge (hostile side).
pub fn spawn_wave(
    commands: &mut Commands,
    icons: &super::icons::IconSet,
    world: &bevytiles::config::WorldConfig,
    wave: u32,
) {
    let n = wave_size(wave);
    for i in 0..n {
        let ew = wave >= 2 && i % 3 == 2; // every third unit is EW from wave 2
        spawn_one(
            commands,
            icons,
            world,
            enemy_spawn_position(i, n),
            wave,
            i,
            ew,
        );
    }
}

pub fn spawn_enemies(
    mut commands: Commands,
    icons: Res<super::icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    spawn_wave(&mut commands, &icons, &world, 1);
}

/// Spawn the next wave after the cooldown, or do nothing.
#[allow(clippy::too_many_arguments)]
pub fn manage_waves(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<super::SimClock>,
    mut log: ResMut<super::EventLog>,
    mut wave: ResMut<WaveState>,
    enemies: Query<&Enemy>,
    icons: Res<super::icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    if !clock.running {
        return;
    }
    if wave.phase == WavePhase::Active {
        let alive = enemies.iter().filter(|e| e.hp > 0).count();
        if alive == 0 && wave.wave < FINAL_WAVE {
            wave.phase = WavePhase::Cooldown;
            wave.cooldown = WAVE_COOLDOWN;
            log.push(format!(
                "Wave {} cleared — next wave in {:.0}s",
                wave.wave, WAVE_COOLDOWN
            ));
        }
        return;
    }
    if wave.cooldown == f32::MAX {
        return;
    } // final wave cleared
    wave.cooldown -= time.delta_secs() * clock.speed;
    if wave.cooldown <= 0.0 {
        wave.wave += 1;
        wave.phase = WavePhase::Active;
        spawn_wave(&mut commands, &icons, &world, wave.wave);
        log.push(format!(
            "⚠ Wave {} incoming from the east ({} enemies{})",
            wave.wave,
            wave_size(wave.wave),
            if wave.wave >= 2 {
                " — EW jammers active"
            } else {
                ""
            }
        ));
    }
}

/// Enemies move toward their nearest living squad (with separation so they
/// don't stack), face their target, and are despawned when dead.
pub fn enemy_ai(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<super::SimClock>,
    // Without<> makes the two queries archetype-disjoint (Enemy vs Squad),
    // so reading Transform for squads and writing Transform for enemies
    // in one system no longer conflicts (B0001).
    mut enemies: Query<(Entity, &mut Enemy, &mut Transform), Without<Squad>>,
    squads: Query<(&Squad, &Transform), Without<Enemy>>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    if !clock.running {
        return;
    }
    let dt = time.delta_secs() * clock.speed;
    let targets: Vec<Vec3> = squads
        .iter()
        .filter(|(s, _)| s.hp > 0)
        .map(|(_, t)| t.translation)
        .collect();
    if targets.is_empty() {
        return;
    }
    let positions: Vec<Vec3> = enemies.iter().map(|(_, _, t)| t.translation).collect();
    let mut to_remove = Vec::new();
    for (ent, enemy, mut transform) in enemies.iter_mut() {
        if enemy.hp <= 0 {
            to_remove.push(ent);
            continue;
        }
        // Movement is XZ-only: Y is set by `anchor_to_terrain`.
        let mut best_dist = f32::MAX;
        let mut best_pos = None;
        for pos in targets.iter() {
            let dx = pos.x - transform.translation.x;
            let dz = pos.z - transform.translation.z;
            let d = (dx * dx + dz * dz).sqrt();
            if d < best_dist {
                best_dist = d;
                best_pos = Some(*pos);
            }
        }
        let Some(target_pos) = best_pos else { continue };
        let dir = Vec3::new(
            target_pos.x - transform.translation.x,
            0.0,
            target_pos.z - transform.translation.z,
        )
        .normalize_or_zero();
        // Separation: push away from neighbouring enemies within 3 units.
        let mut sep = Vec3::ZERO;
        for p in positions.iter() {
            if *p == transform.translation {
                continue;
            }
            let dx = transform.translation.x - p.x;
            let dz = transform.translation.z - p.z;
            let d = (dx * dx + dz * dz).sqrt();
            if d > 0.01 && d < 3.0 {
                sep += Vec3::new(dx, 0.0, dz) / d * (3.0 - d) * 0.5;
            }
        }
        if best_dist > enemy.attack_range {
            transform.translation.x += dir.x * enemy.move_speed * dt + sep.x * dt;
            transform.translation.z += dir.z * enemy.move_speed * dt + sep.z * dt;
            transform.translation.x = (transform.translation.x - world.origin_offset.x)
                .clamp(-MAP_EXTENT, MAP_EXTENT)
                + world.origin_offset.x;
            transform.translation.z = (transform.translation.z - world.origin_offset.z)
                .clamp(-MAP_EXTENT, MAP_EXTENT)
                + world.origin_offset.z;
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

/// Whether a squad directly spots an enemy: the enemy is within the squad's
/// own attack/sensor range.
pub fn spots_enemy(squad_pos: Vec3, enemy_pos: Vec3, attack_range: f32) -> bool {
    squad_pos.distance(enemy_pos) <= attack_range
}

/// Whether two squads are within communication range of each other, so one
/// can share sensor information with the other. Based solely on comms
/// range (`ResearchState::link_range`, widened by VHF and LTE) — not on
/// BFT/services.
pub fn can_share_sensor(firing_pos: Vec3, spotter_pos: Vec3, link_range: f32) -> bool {
    firing_pos.distance(spotter_pos) <= link_range
}

/// Whether some *other* squad spots `enemy_pos` and is within comms range
/// of `firing_pos`, so the firing squad can engage a contact it cannot
/// itself spot (shared sensor information).
pub fn has_shared_spotter(
    firing_pos: Vec3,
    enemy_pos: Vec3,
    other_squad_positions: &[Vec3],
    attack_range: f32,
    link_range: f32,
) -> bool {
    other_squad_positions.iter().any(|spotter_pos| {
        spots_enemy(*spotter_pos, enemy_pos, attack_range)
            && can_share_sensor(firing_pos, *spotter_pos, link_range)
    })
}

/// Whether a unit of `firing_kind` at `firing_pos` can engage `enemy_pos`,
/// given the positions of other live sensor-capable units (`sensor_spotters`).
///
/// Returns `Some(shared)` when engageable (`shared == true` when firing on
/// a contact shared over comms), or `None` otherwise:
/// - Units with sensors (Infantry) may engage directly if the enemy is
///   within their own attack range or EW sensor range, or via a linked
///   sensor spotter.
/// - Units without sensors (Mortar, Artillery) can ONLY engage if the
///   enemy is within their own attack range AND at least one live
///   sensor-capable unit within `link_range` has sensor range to it.
pub fn can_engage_enemy(
    firing_kind: UnitKind,
    firing_pos: Vec3,
    enemy_pos: Vec3,
    firing_attack_range: f32,
    sensor_spotter_range: f32,
    sensor_spotters: &[Vec3],
    link_range: f32,
) -> Option<bool> {
    let dist = firing_pos.distance(enemy_pos);
    let shared = has_shared_spotter(
        firing_pos,
        enemy_pos,
        sensor_spotters,
        sensor_spotter_range,
        link_range,
    );
    if firing_kind.has_sensors() {
        let direct = spots_enemy(firing_pos, enemy_pos, firing_attack_range);
        let own_sensor = dist <= sensor_spotter_range;
        if direct || own_sensor || shared {
            Some(shared)
        } else {
            None
        }
    } else if dist <= firing_attack_range && shared {
        Some(true)
    } else {
        None
    }
}

/// Resolve combat: friendly units fire at the nearest enemy they can
/// engage (per-unit range/damage/cooldown; jam fields reduce damage
/// unless HF is researched), enemies hit the nearest unit on their
/// cooldown.
/// - Infantry (with sensors) engage directly if they spot the enemy
///   (within attack or sensor range), or via sensor sharing from another
///   sensor-capable unit within comms range (`link_range`).
/// - Mortar and Artillery (no sensors) can ONLY fire at enemies within
///   their own attack range when communicating with a sensor-capable unit
///   within `link_range` that has sensor range to the enemy.
///
/// Shared contacts deal +1 damage. Kills grant XP and spawn feedback
/// bursts; dead enemies are despawned by `enemy_ai`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_combat(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<super::SimClock>,
    mut mission: ResMut<super::MissionState>,
    mut log: ResMut<super::EventLog>,
    mut research: ResMut<ResearchState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut enemies: Query<(Entity, &mut Enemy, &Transform)>,
    mut squads: Query<(Entity, &mut Squad, &Transform)>,
) {
    if !clock.running {
        return;
    }
    let dt = time.delta_secs() * clock.speed;
    let link_range = research.link_range();
    let spotter_range = research.squad_attack_range().max(research.sensor_range());
    let enemy_info: Vec<(Vec3, bool)> = enemies
        .iter()
        .filter(|(_, e, _)| e.hp > 0)
        .map(|(_, e, t)| (t.translation, e.ew))
        .collect();
    let enemy_positions: Vec<(Entity, Vec3)> = enemies
        .iter()
        .filter(|(_, e, _)| e.hp > 0)
        .map(|(ent, _, t)| (ent, t.translation))
        .collect();
    // Only live units that carry sensors can spot targets and share contacts.
    let sensor_positions: Vec<(Entity, Vec3)> = squads
        .iter()
        .filter(|(_, s, _)| s.hp > 0 && s.kind.has_sensors())
        .map(|(ent, _, t)| (ent, t.translation))
        .collect();

    // Friendly units fire (cooldown-gated).
    for (ent, mut squad, squad_transform) in squads.iter_mut() {
        if squad.hp <= 0 {
            continue;
        }
        squad.attack_timer -= dt;
        if squad.attack_timer > 0.0 {
            continue;
        }
        let sq_pos = squad_transform.translation;
        let range = squad.kind.attack_range(&research);
        // Other live sensor-capable units whose spotted contacts can be shared.
        let other_spotters: Vec<Vec3> = sensor_positions
            .iter()
            .filter(|(e, _)| *e != ent)
            .map(|(_, p)| *p)
            .collect();
        let mut best_dist = f32::MAX;
        let mut best_enemy: Option<Entity> = None;
        let mut best_shared = false;
        for (eent, epos) in &enemy_positions {
            if let Some(shared) = can_engage_enemy(
                squad.kind,
                sq_pos,
                *epos,
                range,
                spotter_range,
                &other_spotters,
                link_range,
            ) {
                let d = sq_pos.distance(*epos);
                if d < best_dist {
                    best_dist = d;
                    best_enemy = Some(*eent);
                    best_shared = shared;
                }
            }
        }
        let Some(eent) = best_enemy else {
            continue;
        };
        let base_dmg = squad.kind.damage(&research);
        let mut dmg = research.jammed_damage(base_dmg, jammed(sq_pos, &enemy_info));
        if best_shared {
            dmg += 1;
        } // shared sensor contact: +1 damage
        let Ok((_, mut enemy, et)) = enemies.get_mut(eent) else {
            continue;
        };
        enemy.hp -= dmg;
        squad.attack_timer = squad.kind.attack_cooldown(&research);
        let tracer_color = match squad.kind {
            UnitKind::Infantry => Color::srgb(0.95, 0.85, 0.45),
            UnitKind::Mortar => Color::srgb(0.95, 0.65, 0.25),
            UnitKind::Artillery => Color::srgb(1.0, 0.92, 0.72),
        };
        super::effects::spawn_tracer(
            &mut commands,
            &mut meshes,
            &mut materials,
            sq_pos,
            et.translation,
            tracer_color,
        );
        if enemy.hp <= 0 {
            research.grant_xp(super::research::XP_PER_KILL);
            mission.kills += 1;
            super::effects::spawn_burst(
                &mut commands,
                &mut meshes,
                &mut materials,
                et.translation,
                Color::srgb(0.95, 0.45, 0.35),
            );
            log.push(format!(
                "{} destroyed an enemy (+{} XP)",
                squad.name,
                super::research::XP_PER_KILL
            ));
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
            let Ok((_, mut squad, st)) = squads.get_mut(ent) else {
                continue;
            };
            let was_alive = squad.hp > 0;
            squad.hp = (squad.hp - enemy.attack_damage).max(0);
            enemy.attack_timer = enemy.attack_cooldown;
            super::effects::spawn_burst(
                &mut commands,
                &mut meshes,
                &mut materials,
                st.translation,
                Color::srgb(0.95, 0.65, 0.35),
            );
            if was_alive && squad.hp == 0 {
                log.push(format!("✖ {} lost", squad.name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::world::{FRONT_LINE_X, enemy_side};
    use super::*;

    #[test]
    fn waves_enter_from_the_east() {
        // Every spawn position is east of the front line, in a column
        // down the east edge (z spread, x fixed at MAP_EXTENT - 6).
        for n in [1usize, 3, 4, 5] {
            for i in 0..n {
                let pos = enemy_spawn_position(i, n);
                assert!(
                    enemy_side(pos.x),
                    "spawn {pos:?} must be east of the front line"
                );
                assert!(pos.x > FRONT_LINE_X);
                assert!(pos.x <= MAP_EXTENT);
            }
        }
        assert_eq!(enemy_spawn_position(0, 1).x, MAP_EXTENT - 6.0);
        assert!(enemy_spawn_position(0, 3).z < enemy_spawn_position(2, 3).z);
    }

    #[test]
    fn sensor_sharing_is_gated_by_comms_range() {
        let firing = Vec3::new(0.0, 0.0, 0.0);
        let enemy = Vec3::new(10.0, 0.0, 0.0);
        // Spotter at 5: sees the enemy (range 6) and is 5 away from the
        // firing squad — within base link range 18, so the contact is shared.
        let spotter = vec![Vec3::new(5.0, 0.0, 0.0)];
        assert!(has_shared_spotter(firing, enemy, &spotter, 6.0, 18.0));
        assert!(!spots_enemy(firing, enemy, 6.0)); // firing squad alone cannot engage
        // Enemy at 25, spotter at 19: spotter sees it (6 away) but is
        // 19 from the firing squad — out of base link range 18, no sharing.
        let far_enemy = Vec3::new(25.0, 0.0, 0.0);
        let far_spotter = vec![Vec3::new(19.0, 0.0, 0.0)];
        assert!(!has_shared_spotter(
            firing,
            far_enemy,
            &far_spotter,
            6.0,
            18.0
        ));
        // Wider comms range (e.g. LTE max) brings the far spotter into reach.
        assert!(has_shared_spotter(
            firing,
            far_enemy,
            &far_spotter,
            6.0,
            36.0
        ));
        // A spotter that cannot itself see the enemy shares nothing.
        assert!(!has_shared_spotter(
            firing,
            far_enemy,
            &[Vec3::new(12.0, 0.0, 0.0)],
            6.0,
            36.0
        ));
    }

    #[test]
    fn artillery_and_mortar_require_linked_sensor_spotter() {
        let enemy = Vec3::new(30.0, 0.0, 0.0);
        let artillery = Vec3::new(-10.0, 0.0, 0.0); // distance 40 <= 55
        let mortar = Vec3::new(5.0, 0.0, 0.0); // distance 25 <= 28

        // No sensor spotters: neither artillery nor mortar can fire even
        // though the enemy is well inside their weapon range.
        assert_eq!(
            can_engage_enemy(UnitKind::Artillery, artillery, enemy, 55.0, 12.0, &[], 18.0),
            None
        );
        assert_eq!(
            can_engage_enemy(UnitKind::Mortar, mortar, enemy, 28.0, 12.0, &[], 18.0),
            None
        );

        // Enemy is outside mortar's weapon range, even with a linked spotter.
        let near_spotter = vec![Vec3::new(22.0, 0.0, 0.0)]; // sees enemy (8 <= 12), 17 from mortar
        assert_eq!(
            can_engage_enemy(
                UnitKind::Mortar,
                Vec3::new(0.0, 0.0, 0.0), // distance 30 > 28
                enemy,
                28.0,
                12.0,
                &near_spotter,
                18.0
            ),
            None
        );

        // Spotter sees enemy (8 <= 12) and is within link_range (17 <= 18) of mortar: fires!
        assert_eq!(
            can_engage_enemy(
                UnitKind::Mortar,
                mortar,
                enemy,
                28.0,
                12.0,
                &near_spotter,
                18.0
            ),
            Some(true)
        );

        // Same spotter is 32 away from artillery (> link_range 18): blocked!
        assert_eq!(
            can_engage_enemy(
                UnitKind::Artillery,
                artillery,
                enemy,
                55.0,
                12.0,
                &near_spotter,
                18.0
            ),
            None
        );

        // With wider comms range (36 >= 32), artillery can now fire!
        assert_eq!(
            can_engage_enemy(
                UnitKind::Artillery,
                artillery,
                enemy,
                55.0,
                12.0,
                &near_spotter,
                36.0
            ),
            Some(true)
        );

        // Enemy out of sensor range (14 > 12): even linked, artillery cannot fire.
        let blind_spotter = vec![Vec3::new(16.0, 0.0, 0.0)];
        assert_eq!(
            can_engage_enemy(
                UnitKind::Artillery,
                artillery,
                enemy,
                55.0,
                12.0,
                &blind_spotter,
                36.0
            ),
            None
        );
    }
}
