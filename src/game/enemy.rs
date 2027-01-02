//! Enemy AI — M1 had a single wave. M3 (GDD §6): the enemy gets harder and
//! harder to beat. Waves scale in size, HP, damage and speed; from wave 2 on,
//! every third enemy is an EW unit that projects a jamming field. Jamming
//! disrupts comms links and sensor sharing, and paints affected links dark red.

use super::TICK_DELTA_SECONDS;
use super::research::ResearchState;
use super::terrain::{GroundAnchored, TerrainData};
use super::world::{Dead, Health, MAP_EXTENT, MapIcon, Squad, UnitKind, clamp_walkable};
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

/// Indirect-fire travel times in simulation seconds.
const MORTAR_FLIGHT_TIME: f32 = 2.4;
const ARTILLERY_FLIGHT_TIME: f32 = 3.2;

/// A hostile unit — a flat red X map-symbol icon (issue #12).
/// EW units project a jamming field and get the maroon/arcs variant.
/// `Health` (hp / max_hp) and the `Jammer` marker live on separate
/// capability components (see `world`), not on this struct.
#[derive(Component)]
pub struct Enemy {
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
    terrain: &TerrainData,
    pos: Vec3,
    wave: u32,
    idx: usize,
    ew: bool,
) {
    let hp = wave_hp(wave);
    let y = terrain.surface_y(pos.x, pos.z) + 1.15;
    let base = (
        GroundAnchored { offset: 1.15 },
        MapIcon,
        Enemy {
            attack_range: 5.0,
            attack_damage: wave_damage(wave),
            move_speed: wave_speed(wave),
            attack_cooldown: 1.6,
            attack_timer: 0.0,
            ew,
            wave,
        },
        super::world::Health { hp, max_hp: hp },
        super::world::Faction::Hostile,
        Name::new(format!("Enemy W{} {}", wave, idx + 1)),
        Transform::from_xyz(pos.x, y, pos.z).with_scale(if ew {
            Vec3::new(4.0, 1.0, 4.0)
        } else {
            Vec3::new(3.8, 1.0, 3.8)
        }),
        Mesh3d(icons.plane.clone()),
        MeshMaterial3d(if ew {
            icons.enemy_ew.material.clone()
        } else {
            icons.enemy.material.clone()
        }),
    );
    if ew {
        commands.spawn((base, super::world::Jammer));
    } else {
        commands.spawn(base);
    }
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
    terrain: &TerrainData,
    wave: u32,
) {
    let n = wave_size(wave);
    for i in 0..n {
        let ew = wave >= 2 && i % 3 == 2; // every third unit is EW from wave 2
        spawn_one(
            commands,
            icons,
            terrain,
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
    terrain: Res<TerrainData>,
) {
    spawn_wave(&mut commands, &icons, &terrain, 1);
}

/// Spawn the next wave after the cooldown, or do nothing. Runs once per
/// `FixedUpdate` step, so the cooldown is decremented by the fixed timestep
/// instead of wall-clock time.
#[allow(clippy::too_many_arguments)]
pub fn manage_waves(
    mut commands: Commands,
    mut log: ResMut<super::EventLog>,
    mut wave: ResMut<WaveState>,
    tactical: Res<super::tactical::TacticalState>,
    icons: Res<super::icons::IconSet>,
    terrain: Res<TerrainData>,
) {
    if wave.phase == WavePhase::Active {
        // Live enemies only: the snapshot already excludes `Dead` units.
        let alive = tactical.enemies.len();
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
    wave.cooldown -= TICK_DELTA_SECONDS;
    if wave.cooldown <= 0.0 {
        wave.wave += 1;
        wave.phase = WavePhase::Active;
        spawn_wave(&mut commands, &icons, &terrain, wave.wave);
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
/// don't stack). Dead enemies are marked `Dead` by `resolve_combat` and
/// removed by `despawn_dead`; targets come from the `TacticalState`
/// snapshot, which already excludes `Dead` squads.
#[allow(clippy::type_complexity)]
pub fn enemy_ai(
    mut enemies: Query<
        (Entity, &mut Enemy, &mut Transform),
        (Without<Squad>, Without<super::world::Dead>),
    >,
    tactical: Res<super::tactical::TacticalState>,
    terrain: Res<TerrainData>,
) {
    // Fixed timestep: one step of movement per `FixedUpdate` run.
    let dt = TICK_DELTA_SECONDS;
    let targets: Vec<Vec3> = tactical.squads.iter().map(|s| s.position).collect();
    if targets.is_empty() {
        return;
    }
    let positions: Vec<(Entity, Vec3)> =
        enemies.iter().map(|(e, _, t)| (e, t.translation)).collect();
    for (ent, enemy, mut transform) in enemies.iter_mut() {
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
        for (other_ent, p) in positions.iter() {
            if *other_ent == ent {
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
            let clamped = clamp_walkable(transform.translation, terrain.half_extent);
            transform.translation.x = clamped.x;
            transform.translation.z = clamped.z;
        }
    }
}

/// Whether a sensor detects an enemy within its contact range.
pub fn sensor_detects_enemy(sensor_pos: Vec3, enemy_pos: Vec3, sensor_range: f32) -> bool {
    sensor_pos.distance(enemy_pos) <= sensor_range
}

/// Whether two squads are within communication range of each other, so one
/// can share sensor information with the other. Based solely on comms
/// range (`ResearchState::link_range`, set by researched comms devices) — not on
/// BFT/services.
pub fn can_share_sensor(firing_pos: Vec3, sensor_pos: Vec3, link_range: f32) -> bool {
    link_range > 0.0 && firing_pos.distance(sensor_pos) <= link_range
}

/// Whether some *other* sensor detects `enemy_pos` and is within comms range
/// of `firing_pos`, so the firing unit can engage the shared contact.
pub fn has_shared_sensor(
    firing_pos: Vec3,
    enemy_pos: Vec3,
    other_sensor_positions: &[Vec3],
    sensor_range: f32,
    link_range: f32,
) -> bool {
    other_sensor_positions.iter().any(|sensor_pos| {
        sensor_detects_enemy(*sensor_pos, enemy_pos, sensor_range)
            && can_share_sensor(firing_pos, *sensor_pos, link_range)
    })
}

/// Whether a unit of `firing_kind` at `firing_pos` can engage `enemy_pos`,
/// given the positions of other live friendly sensors.
///
/// Returns `Some(shared)` when engageable (`shared == true` when firing on
/// a contact shared over comms), or `None` otherwise:
/// - Infantry may engage directly if the enemy is
///   within their own attack range or EW sensor range, or via a linked
///   sensor.
/// - Mortar and Artillery can engage within their own attack range when
///   they detect the enemy themselves or another live sensor within
///   `link_range` has sensor range to it.
pub fn can_engage_enemy(
    firing_kind: UnitKind,
    firing_pos: Vec3,
    enemy_pos: Vec3,
    firing_attack_range: f32,
    sensor_contact_range: f32,
    other_sensors: &[Vec3],
    link_range: f32,
) -> Option<bool> {
    let dist = firing_pos.distance(enemy_pos);
    let shared = has_shared_sensor(
        firing_pos,
        enemy_pos,
        other_sensors,
        sensor_contact_range,
        link_range,
    );
    if firing_kind == UnitKind::Infantry {
        let direct = sensor_detects_enemy(firing_pos, enemy_pos, firing_attack_range);
        let own_sensor = dist <= sensor_contact_range;
        if direct || own_sensor || shared {
            Some(shared)
        } else {
            None
        }
    } else if dist <= firing_attack_range && (dist <= sensor_contact_range || shared) {
        Some(shared)
    } else {
        None
    }
}

/// Resolve combat: friendly units fire at the nearest enemy they can
/// engage (per-unit range/damage/cooldown; jammed comms links cannot share
/// contacts), enemies hit the nearest unit on their
/// cooldown.
/// - Infantry engage directly if they detect the enemy within attack or
///   sensor range, or via a sensor contact shared within comms range.
/// - Mortar and Artillery fire within their own attack range when they
///   detect the enemy themselves or another friendly sensor within
///   `link_range` detects it.
///
/// Shared contacts deal +1 damage. Mortar/artillery damage resolves after
/// a short flight to the target's position at launch. Kills spawn feedback
/// bursts. When a unit's `Health` reaches zero it is marked `Dead`
/// (and `despawn_dead` removes it); this system never despawns directly.
/// All positions and ranges come from the `TacticalState` snapshot
/// built by `compute_tactical_state`, so no live-unit query is
/// recomputed here and `Without<Dead>` replaces `hp > 0` checks.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn resolve_combat(
    mut commands: Commands,
    mut mission: ResMut<super::MissionState>,
    mut log: ResMut<super::EventLog>,
    research: Res<ResearchState>,
    effect_assets: Res<super::effects::EffectAssets>,
    sounds: Res<super::audio::GameSounds>,
    terrain: Res<super::terrain::TerrainData>,
    tactical: Res<super::tactical::TacticalState>,
    mut enemies: Query<
        (Entity, &mut Enemy, &mut Health, &Transform),
        (Without<Squad>, Without<Dead>),
    >,
    mut squads: Query<
        (Entity, &mut Squad, &mut Health, &Transform),
        (Without<Enemy>, Without<Dead>),
    >,
) {
    // Fixed timestep: one damage/cooldown tick per `FixedUpdate` run.
    let dt = TICK_DELTA_SECONDS;
    let link_range = tactical.link_range;
    let sensor_contact_range = tactical.sensor_contact_range;

    // Friendly units fire (cooldown-gated).
    for (ent, mut squad, _health, squad_transform) in squads.iter_mut() {
        squad.attack_timer -= dt;
        if let Some(mut shot) = squad.pending_shot {
            shot.remaining -= dt;
            if shot.remaining > 0.0 {
                squad.pending_shot = Some(shot);
                continue;
            }

            squad.pending_shot = None;
            let explosion = match squad.kind {
                UnitKind::Artillery => super::effects::ExplosionKind::ArtilleryImpact,
                _ => super::effects::ExplosionKind::MortarImpact,
            };
            super::effects::spawn_explosion(
                &mut commands,
                &effect_assets,
                &terrain,
                shot.impact_position,
                explosion,
            );
            if let Ok((_, _enemy, mut enemy_health, _)) = enemies.get_mut(shot.target)
                && enemy_health.hp > 0
            {
                enemy_health.hp -= shot.damage;
                if enemy_health.hp <= 0 {
                    commands.entity(shot.target).insert(Dead);
                    mission.kills += 1;
                    log.push(format!("{} destroyed an enemy", squad.name));
                }
            }
            continue;
        }
        if squad.attack_timer > 0.0 {
            continue;
        }
        let sq_pos = squad_transform.translation;
        let range = squad.kind.attack_range(&research);
        let other_sensors = tactical.other_sensor_positions(ent, sq_pos);
        let mut best_dist = f32::MAX;
        let mut best_enemy: Option<Entity> = None;
        let mut best_shared = false;
        for esnap in &tactical.enemies {
            if let Some(shared) = can_engage_enemy(
                squad.kind,
                sq_pos,
                esnap.position,
                range,
                sensor_contact_range,
                &other_sensors,
                link_range,
            ) {
                let d = sq_pos.distance(esnap.position);
                if d < best_dist {
                    best_dist = d;
                    best_enemy = Some(esnap.entity);
                    best_shared = shared;
                }
            }
        }
        let Some(eent) = best_enemy else {
            continue;
        };
        let base_dmg = squad.kind.damage(&research);
        let mut dmg = base_dmg;
        if best_shared {
            dmg += 1;
        } // shared sensor contact: +1 damage
        let Ok((_, _enemy, mut enemy_health, et)) = enemies.get_mut(eent) else {
            continue;
        };
        squad.attack_timer = squad.kind.attack_cooldown(&research);
        let tracer_mat = match squad.kind {
            UnitKind::Infantry => effect_assets.tracer_infantry.clone(),
            UnitKind::Mortar => effect_assets.tracer_mortar.clone(),
            UnitKind::Artillery => effect_assets.tracer_artillery.clone(),
        };
        let fire_sfx = match squad.kind {
            UnitKind::Infantry => super::audio::Sfx::FireInfantry,
            UnitKind::Mortar => super::audio::Sfx::FireMortar,
            UnitKind::Artillery => super::audio::Sfx::FireArtillery,
        };
        super::audio::play(&mut commands, &sounds, fire_sfx);
        let heavy = !matches!(squad.kind, UnitKind::Infantry);
        super::effects::spawn_muzzle_flash(
            &mut commands,
            &effect_assets,
            sq_pos,
            et.translation,
            heavy,
        );
        super::effects::spawn_tracer(
            &mut commands,
            &effect_assets,
            sq_pos,
            et.translation,
            tracer_mat,
        );
        let flight_time = match squad.kind {
            UnitKind::Mortar => Some(MORTAR_FLIGHT_TIME),
            UnitKind::Artillery => Some(ARTILLERY_FLIGHT_TIME),
            UnitKind::Infantry => None,
        };
        if let Some(remaining) = flight_time {
            squad.pending_shot = Some(super::world::PendingShot {
                target: eent,
                impact_position: et.translation,
                remaining,
                damage: dmg,
            });
            continue;
        }

        enemy_health.hp -= dmg;
        if enemy_health.hp <= 0 {
            commands.entity(eent).insert(Dead);
            mission.kills += 1;
            super::effects::spawn_explosion(
                &mut commands,
                &effect_assets,
                &terrain,
                et.translation,
                super::effects::ExplosionKind::UnitDestroyed,
            );
            log.push(format!("{} destroyed an enemy", squad.name));
        } else {
            super::effects::spawn_explosion(
                &mut commands,
                &effect_assets,
                &terrain,
                et.translation,
                super::effects::ExplosionKind::SmallHit,
            );
        }
    }

    // Enemies attack nearest in-range squad (cooldown-gated).
    for (_ent, mut enemy, _enemy_health, enemy_transform) in enemies.iter_mut() {
        enemy.attack_timer -= dt;
        if enemy.attack_timer > 0.0 {
            continue;
        }
        let epos = enemy_transform.translation;
        let mut best_dist = f32::MAX;
        let mut best_entity: Option<Entity> = None;
        for (ent, _squad, _health, squad_transform) in squads.iter() {
            let d = epos.distance(squad_transform.translation);
            if d <= enemy.attack_range && d < best_dist {
                best_dist = d;
                best_entity = Some(ent);
            }
        }
        if let Some(ent) = best_entity {
            let Ok((_, squad, mut health, st)) = squads.get_mut(ent) else {
                continue;
            };
            health.hp = (health.hp - enemy.attack_damage).max(0);
            enemy.attack_timer = enemy.attack_cooldown;
            super::audio::play(&mut commands, &sounds, super::audio::Sfx::FireEnemy);
            super::effects::spawn_muzzle_flash(
                &mut commands,
                &effect_assets,
                epos,
                st.translation,
                false,
            );
            super::effects::spawn_tracer(
                &mut commands,
                &effect_assets,
                epos,
                st.translation,
                effect_assets.tracer_enemy.clone(),
            );
            let explosion = if health.hp == 0 {
                super::effects::ExplosionKind::UnitDestroyed
            } else {
                super::effects::ExplosionKind::SmallHit
            };
            super::effects::spawn_explosion(
                &mut commands,
                &effect_assets,
                &terrain,
                st.translation,
                explosion,
            );
            if health.hp == 0 {
                commands.entity(ent).insert(Dead);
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
    fn sensor_contacts_are_gated_by_comms_range() {
        let firing = Vec3::new(0.0, 0.0, 0.0);
        let enemy = Vec3::new(10.0, 0.0, 0.0);
        // Sensor at 5: detects the enemy (range 6) and is 5 away from the
        // firing squad — within base link range 18, so the contact is shared.
        let sensor = vec![Vec3::new(5.0, 0.0, 0.0)];
        assert!(has_shared_sensor(firing, enemy, &sensor, 6.0, 18.0));
        assert!(!sensor_detects_enemy(firing, enemy, 6.0)); // firing squad alone cannot detect it
        // Enemy at 25, sensor at 19: sensor detects it (6 away) but is
        // 19 from the firing squad — out of base link range 18, no sharing.
        let far_enemy = Vec3::new(25.0, 0.0, 0.0);
        let far_sensor = vec![Vec3::new(19.0, 0.0, 0.0)];
        assert!(!has_shared_sensor(
            firing,
            far_enemy,
            &far_sensor,
            6.0,
            18.0
        ));
        // Wider comms range (e.g. LTE) brings the far sensor into reach.
        assert!(has_shared_sensor(firing, far_enemy, &far_sensor, 6.0, 36.0));
        // A sensor that cannot detect the enemy shares nothing.
        assert!(!has_shared_sensor(
            firing,
            far_enemy,
            &[Vec3::new(12.0, 0.0, 0.0)],
            6.0,
            36.0
        ));
    }

    #[test]
    fn artillery_and_mortar_require_linked_sensor() {
        let enemy = Vec3::new(30.0, 0.0, 0.0);
        let artillery = Vec3::new(-10.0, 0.0, 0.0); // distance 40 <= 55
        let mortar = Vec3::new(5.0, 0.0, 0.0); // distance 25 <= 28

        // No other sensors: neither artillery nor mortar can fire even
        // though the enemy is well inside their weapon range.
        assert_eq!(
            can_engage_enemy(UnitKind::Artillery, artillery, enemy, 55.0, 12.0, &[], 18.0),
            None
        );
        assert_eq!(
            can_engage_enemy(UnitKind::Mortar, mortar, enemy, 28.0, 12.0, &[], 18.0),
            None
        );

        // Enemy is outside mortar's weapon range, even with a linked sensor.
        let near_sensor = vec![Vec3::new(22.0, 0.0, 0.0)]; // detects enemy (8 <= 12), 17 from mortar
        assert_eq!(
            can_engage_enemy(
                UnitKind::Mortar,
                Vec3::new(0.0, 0.0, 0.0), // distance 30 > 28
                enemy,
                28.0,
                12.0,
                &near_sensor,
                18.0
            ),
            None
        );

        // Sensor detects enemy (8 <= 12) and is within link_range (17 <= 18) of mortar: fires!
        assert_eq!(
            can_engage_enemy(
                UnitKind::Mortar,
                mortar,
                enemy,
                28.0,
                12.0,
                &near_sensor,
                18.0
            ),
            Some(true)
        );

        // Same sensor is 32 away from artillery (> link_range 18): blocked!
        assert_eq!(
            can_engage_enemy(
                UnitKind::Artillery,
                artillery,
                enemy,
                55.0,
                12.0,
                &near_sensor,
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
                &near_sensor,
                36.0
            ),
            Some(true)
        );

        // Enemy out of sensor range (14 > 12): even linked, artillery cannot fire.
        let blind_sensor = vec![Vec3::new(16.0, 0.0, 0.0)];
        assert_eq!(
            can_engage_enemy(
                UnitKind::Artillery,
                artillery,
                enemy,
                55.0,
                12.0,
                &blind_sensor,
                36.0
            ),
            None
        );
    }

    #[test]
    fn resolve_combat_system_has_no_query_conflicts() {
        let mut world = World::new();
        let mut schedule = Schedule::default();
        schedule.add_systems(resolve_combat);
        schedule
            .initialize(&mut world)
            .expect("resolve_combat must not have conflicting ECS queries (B0001)");
    }
}
