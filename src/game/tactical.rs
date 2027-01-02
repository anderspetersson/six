//! Single tactical snapshot per `FixedUpdate` tick (issue #19).
//!
//! `compute_tactical_state` runs first in the simulation chain and
//! gathers, once per tick, the sensor positions, jammer positions,
//! live enemies, HQ positions, and the comms ranges derived from
//! `ResearchState`. Movement, combat, the comms/SIGINT overlays, and
//! the HUD all read this snapshot instead of independently recomputing
//! those queries (and allocating `Vec`s) on every frame.
//!
//! Dead units are marked with the `Dead` component (see `world::Dead`)
//! when their `Health` reaches zero. Snapshot queries use `Without<Dead>`
//! so no system needs `hp > 0` filters; `despawn_dead` (in `Update`,
//! ungated) removes marked entities promptly, even while paused.
//!
//! `RosterState` is a persistent snapshot of the friendly force, kept
//! by `update_roster` in `Update`: it preserves entries for squads that
//! have been despawned after death, so the HUD roster can still show
//! `LOST` units after their entities are gone.

use super::enemy::{Enemy, JAM_RADIUS};
use super::research::ResearchState;
use super::world::{Dead, Faction, HQNode, Health, Sensor, Squad, UnitKind};
use bevy::prelude::*;

/// Snapshot of one live squad, taken once per tick.
#[derive(Debug, Clone)]
pub struct SquadSnapshot {
    pub entity: Entity,
    pub id: u32,
    pub name: &'static str,
    pub kind: UnitKind,
    pub hp: i32,
    pub max_hp: i32,
    pub position: Vec3,
    pub destination: Option<Vec3>,
}

/// Snapshot of one live enemy, taken once per tick.
#[derive(Debug, Clone)]
pub struct EnemySnapshot {
    pub entity: Entity,
    pub hp: i32,
    pub max_hp: i32,
    pub position: Vec3,
    pub ew: bool,
    pub wave: u32,
}

/// The per-tick tactical/comms snapshot. Only live (non-`Dead`) units
/// are included, so consumers never need `hp > 0` checks.
#[derive(Resource, Default)]
pub struct TacticalState {
    pub squads: Vec<SquadSnapshot>,
    pub enemies: Vec<EnemySnapshot>,
    /// Positions of live sensor-capable units (`With<Sensor>`).
    pub sensor_positions: Vec<(Entity, Vec3)>,
    pub hq_positions: Vec<Vec3>,
    pub link_range: f32,
    /// VHF, UHF, or HF frequency-hopping research reduces the effective
    /// jamming radius; fast frequency hopping (VHF/HF level 3) removes it.
    pub jam_resistant: bool,
    pub jam_immune: bool,
    pub sensor_range: f32,
    /// `max(squad_attack_range, sensor_range)` — the range a sensor
    /// needs to see a contact.
    pub sensor_contact_range: f32,
    /// Optical visibility radius for every friendly squad.
    pub optical_range: f32,
}

/// Apply the mission-wide optical range increase to the current spotting
/// range. This affects visual coverage only; combat and contact sharing keep
/// using `sensor_contact_range`.
pub fn optical_sensor_range(research: &ResearchState) -> f32 {
    research.squad_attack_range().max(research.sensor_range()) * 2.0
        + research.binoculars_visual_range_bonus()
}

/// Whether `position` lies within `radius` of `sensor` in the ground
/// (XZ) plane. The single sensing predicate used by every coverage check.
fn in_circle(position: Vec3, sensor: Vec3, radius: f32) -> bool {
    Vec2::new(position.x, position.z).distance_squared(Vec2::new(sensor.x, sensor.z))
        <= radius * radius
}

impl TacticalState {
    /// Whether a ground position is currently inside any friendly squad's
    /// optical coverage, measured in the map plane to match the range rings.
    pub fn is_sensed(&self, position: Vec3) -> bool {
        self.squads
            .iter()
            .any(|squad| in_circle(position, squad.position, self.optical_range))
    }

    /// Whether `pos` is inside an effective EW comms-disruption field.
    /// Jammer positions are derived from the enemy snapshot (`ew`).
    pub fn jammed(&self, pos: Vec3) -> bool {
        let radius = self.effective_jam_radius();
        if radius <= 0.0 {
            return false;
        }
        self.enemies
            .iter()
            .filter(|e| e.ew)
            .any(|e| pos.distance(e.position) <= radius)
    }

    /// Whether a comms link crosses an effective EW jamming field.
    pub fn link_jammed(&self, a: Vec3, b: Vec3) -> bool {
        let radius = self.effective_jam_radius();
        if radius <= 0.0 {
            return false;
        }
        self.enemies.iter().filter(|e| e.ew).any(|jammer| {
            let segment = b - a;
            let length_squared = segment.length_squared();
            let t = if length_squared > 0.0 {
                ((jammer.position - a).dot(segment) / length_squared).clamp(0.0, 1.0)
            } else {
                0.0
            };
            a.lerp(b, t).distance_squared(jammer.position) <= radius * radius
        })
    }

    fn effective_jam_radius(&self) -> f32 {
        if self.jam_immune {
            0.0
        } else if self.jam_resistant {
            JAM_RADIUS * 0.5
        } else {
            JAM_RADIUS
        }
    }

    /// Sensor positions excluding `excluded` (the firing unit itself) and
    /// any sensor whose link to `receiver_pos` crosses a jammer field.
    /// Derived from the snapshot, not a fresh world query.
    pub fn other_sensor_positions(&self, excluded: Entity, receiver_pos: Vec3) -> Vec<Vec3> {
        self.sensor_positions
            .iter()
            .filter(|(e, pos)| *e != excluded && !self.link_jammed(receiver_pos, *pos))
            .map(|(_, p)| *p)
            .collect()
    }

    /// Whether `pos` is within link range of any sensor-capable unit.
    pub fn linked(&self, pos: Vec3) -> bool {
        self.link_range > 0.0
            && self
                .sensor_positions
                .iter()
                .any(|(_, sp)| pos.distance(*sp) <= self.link_range && !self.link_jammed(pos, *sp))
    }

    /// Whether a live sensor other than `excluded` is within link range of
    /// `pos`. The selected unit's own sensor does not count as a shared link.
    pub fn linked_sensor(&self, excluded: Entity, pos: Vec3) -> bool {
        self.link_range > 0.0
            && self.sensor_positions.iter().any(|(entity, sensor_pos)| {
                *entity != excluded
                    && pos.distance(*sensor_pos) <= self.link_range
                    && !self.link_jammed(pos, *sensor_pos)
            })
    }

    /// Number of live EW (jammer) enemies.
    pub fn ew_count(&self) -> usize {
        self.enemies.iter().filter(|e| e.ew).count()
    }
}


/// One roster entry: a squad, live or `LOST`. `dead` is true once the
/// squad's `Health` reached zero (whether or not its entity has been
/// despawned yet).
#[derive(Debug, Clone)]
pub struct RosterEntry {
    pub entity: Entity,
    pub id: u32,
    pub name: &'static str,
    pub kind: UnitKind,
    pub hp: i32,
    pub max_hp: i32,
    pub destination: Option<Vec3>,
    pub position: Vec3,
    /// Seconds until this unit can fire again.
    pub attack_timer: f32,
    /// True while a mortar/artillery round is travelling to its fixed aim point.
    pub firing: bool,
    pub dead: bool,
}

/// Persistent friendly-force roster snapshot, updated once per `Update`
/// frame by `update_roster`. Dead entries are retained by `id` after
/// their entities are despawned, so the HUD roster stays complete.
#[derive(Resource, Default)]
pub struct RosterState {
    pub entries: Vec<RosterEntry>,
}

/// Rebuild the tactical snapshot once per `FixedUpdate` tick. Runs
/// first in the simulation chain so `manage_waves`, `move_squads`,
/// `enemy_ai`, and `resolve_combat` all read the same snapshot.
/// `Without<Dead>` excludes dead units; capability markers
/// (`Sensor`, `Jammer`) select sensor/jammer units by capability.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn compute_tactical_state(
    mut state: ResMut<TacticalState>,
    research: Res<ResearchState>,
    squads: Query<(Entity, &Squad, &Health, &Transform), Without<Dead>>,
    sensors: Query<(Entity, &Transform), (With<Sensor>, Without<Dead>)>,
    enemies: Query<(Entity, &Enemy, &Health, &Transform), Without<Dead>>,
    hqs: Query<(&HQNode, &Transform)>,
) {
    *state = TacticalState {
        squads: squads
            .iter()
            .map(|(ent, s, h, t)| SquadSnapshot {
                entity: ent,
                id: s.id,
                name: s.name,
                kind: s.kind,
                hp: h.hp,
                max_hp: h.max_hp,
                position: t.translation,
                destination: s.destination,
            })
            .collect(),
        enemies: enemies
            .iter()
            .map(|(ent, e, h, t)| EnemySnapshot {
                entity: ent,
                hp: h.hp,
                max_hp: h.max_hp,
                position: t.translation,
                ew: e.ew,
                wave: e.wave,
            })
            .collect(),
        sensor_positions: sensors
            .iter()
            .map(|(ent, t)| (ent, t.translation))
            .collect(),
        hq_positions: hqs.iter().map(|(_, t)| t.translation).collect(),
        link_range: research.link_range(),
        jam_resistant: research.jam_resistant(),
        jam_immune: research.jam_immune(),
        sensor_range: research.sensor_range(),
        sensor_contact_range: research.squad_attack_range().max(research.sensor_range()),
        optical_range: optical_sensor_range(&research),
    };
}

/// Refresh the roster snapshot from live squads, marking dead ones via
/// `Dead`/`Health`, and preserving previously recorded dead entries whose
/// entities have since been despawned. Runs in `Update` (ungated), before
/// `despawn_dead`, so a squad that dies this frame is captured before
/// removal.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_roster(
    mut roster: ResMut<RosterState>,
    squads: Query<(Entity, &Squad, &Health, &Transform, Option<&Dead>), With<Faction>>,
) {
    let mut entries: Vec<RosterEntry> = Vec::new();
    for (ent, s, h, t, dead) in squads.iter() {
        entries.push(RosterEntry {
            entity: ent,
            id: s.id,
            name: s.name,
            kind: s.kind,
            hp: h.hp,
            max_hp: h.max_hp,
            destination: s.destination,
            position: t.translation,
            attack_timer: s.attack_timer,
            firing: s.pending_shot.is_some(),
            dead: dead.is_some() || h.hp <= 0,
        });
    }
    // Preserve dead entries whose entities have been despawned.
    for prev in roster.entries.iter() {
        if prev.dead && !entries.iter().any(|e| e.id == prev.id) {
            entries.push(prev.clone());
        }
    }
    entries.sort_by_key(|e| e.id);
    roster.entries = entries;
}

/// Despawn every `Dead`-marked entity. Ungated `Update` system, so dead
/// units are removed promptly even while the mission is paused.
/// The roster snapshot (updated before this) keeps dead squads visible.
pub fn despawn_dead(mut commands: Commands, dead: Query<Entity, With<Dead>>) {
    for ent in dead.iter() {
        commands.entity(ent).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jammed_uses_ew_enemies() {
        let state = TacticalState {
            enemies: vec![EnemySnapshot {
                entity: Entity::from_raw_u32(1).expect("test entity"),
                hp: 12,
                max_hp: 12,
                position: Vec3::new(10.0, 0.0, 0.0),
                ew: true,
                wave: 1,
            }],
            ..Default::default()
        };
        assert!(state.jammed(Vec3::new(15.0, 0.0, 0.0))); // 5 <= JAM_RADIUS
        assert!(!state.jammed(Vec3::new(30.0, 0.0, 0.0))); // 20 > JAM_RADIUS
    }

    #[test]
    fn other_sensor_positions_excludes_firing_unit() {
        let state = TacticalState {
            sensor_positions: vec![
                (
                    Entity::from_raw_u32(1).expect("test entity"),
                    Vec3::new(0.0, 0.0, 0.0),
                ),
                (
                    Entity::from_raw_u32(2).expect("test entity"),
                    Vec3::new(5.0, 0.0, 0.0),
                ),
            ],
            ..Default::default()
        };
        let others =
            state.other_sensor_positions(Entity::from_raw_u32(1).expect("test entity"), Vec3::ZERO);
        assert_eq!(others.len(), 1);
        assert_eq!(others[0], Vec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn linked_uses_link_range() {
        let state = TacticalState {
            link_range: 18.0,
            sensor_positions: vec![(
                Entity::from_raw_u32(1).expect("test entity"),
                Vec3::new(0.0, 0.0, 0.0),
            )],
            ..Default::default()
        };
        assert!(state.linked(Vec3::new(10.0, 0.0, 0.0)));
        assert!(!state.linked(Vec3::new(30.0, 0.0, 0.0)));

        let unequipped = TacticalState {
            link_range: 0.0,
            sensor_positions: state.sensor_positions.clone(),
            ..Default::default()
        };
        assert!(!unequipped.linked(Vec3::ZERO));
        assert!(!unequipped.linked_sensor(Entity::from_raw_u32(2).expect("test entity"), Vec3::ZERO));
    }
}
