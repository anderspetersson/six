//! The NATO eastern-flank map (issue #3): a stylized eastern NATO frontier.
//! The ground itself is real terrain streamed by `bevytiles`, anchored
//! at Warsaw (issue #9, see `terrain`); this module places the front
//! line and HQ (as an icon, issue #12) on it. Named places come from
//! the streamed background map itself — there are no `MapFeature`
//! markers. Positions stay in metres relative to the anchor and are
//! shifted into user space at spawn.
//! NATO territory lies west of the front line, hostile forces east of it.
//! Orientation: east is +X, north is -Z (camera sits south, +Z, looking
//! north). The ground is split at the front line: sage NATO ground west,
//! darker hostile ground east, with the Baltic Sea in the north-west,
//! the Vistula river running north-south, and named Polish cities and
//! forward positions west of the line. Enemy waves enter from the east.
//! Palette per GDD §5: sage ground, sand/khaki/slate blocks, olive counters.

use super::terrain::{GroundAnchored, shift};
use bevy::prelude::*;

/// Friendly unit role (issue #13).
/// Only `Infantry` carries sensors; `Mortar` and `Artillery` are
/// indirect-fire units with no sensors and rely on communicating with
/// a sensor-capable unit that has sensor range to the enemy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Infantry,
    Mortar,
    Artillery,
}

impl UnitKind {
    /// Whether this unit has sensors (can spot enemies directly and
    /// detect emitters for SIGINT).
    pub fn has_sensors(self) -> bool {
        matches!(self, Self::Infantry)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Infantry => "Infantry",
            Self::Mortar => "Mortar",
            Self::Artillery => "Artillery",
        }
    }

    pub fn max_hp(self) -> i32 {
        match self {
            Self::Infantry => 10,
            Self::Mortar | Self::Artillery => 8,
        }
    }

    pub fn attack_range(self, research: &super::research::ResearchState) -> f32 {
        let bonus = research.squad_attack_range() - 6.0;
        match self {
            Self::Infantry => research.squad_attack_range(),
            Self::Mortar => 28.0 + bonus,
            Self::Artillery => 55.0 + bonus,
        }
    }

    pub fn damage(self, research: &super::research::ResearchState) -> i32 {
        match self {
            Self::Infantry => research.squad_damage(),
            Self::Mortar => research.squad_damage() + 3,
            Self::Artillery => research.squad_damage() + 6,
        }
    }

    pub fn attack_cooldown(self, research: &super::research::ResearchState) -> f32 {
        let base = research.attack_cooldown();
        match self {
            Self::Infantry => base,
            Self::Mortar => base * 1.5,
            Self::Artillery => base * 2.2,
        }
    }

    pub fn move_speed(self, research: &super::research::ResearchState) -> f32 {
        let base = 6.0 + research.squad_speed_bonus();
        match self {
            Self::Infantry => base,
            Self::Mortar => base * 0.75,
            Self::Artillery => base * 0.6,
        }
    }

    pub fn icon_scale(self) -> Vec3 {
        match self {
            Self::Infantry => Vec3::new(4.0, 1.0, 4.0),
            Self::Mortar => Vec3::new(4.2, 1.0, 4.2),
            Self::Artillery => Vec3::new(4.6, 1.0, 4.6),
        }
    }
}

/// Health — the shared capability component for any unit that can be
/// damaged. Kept separate from `Squad`/`Enemy` so systems query by
/// capability (e.g. `Without<Dead>` + `&Health`) instead of reading
/// `hp` fields scattered through the unit structs. Fixed HP: no research
/// (communications or otherwise) raises it.
#[derive(Component)]
pub struct Health {
    pub hp: i32,
    pub max_hp: i32,
}

/// Marker for a unit that has died. Inserted when its `Health` reaches
/// zero; gameplay queries use `Without<Dead>` instead of `hp > 0` checks,
/// and `despawn_dead` removes the entity promptly (even while paused).
#[derive(Component)]
pub struct Dead;

/// Marker for a unit with sensors (Infantry only). Systems that need
/// sensor-capable units query `With<Sensor>` rather than checking
/// `UnitKind::has_sensors()` on every squad.
#[derive(Component)]
pub struct Sensor;

/// Marker for an EW unit that projects a jamming field. Systems that
/// need jammer positions query `With<Jammer>` rather than checking
/// `Enemy::ew` on every enemy.
#[derive(Component)]
pub struct Jammer;

/// Which side a unit belongs to, as a capability component rather than
/// an implicit property of `Squad` vs `Enemy`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Faction {
    Friendly,
    Hostile,
}

/// A friendly unit — an abstracted friendly element shown as a flat
/// NATO APP-6(E) map symbol (issues #12, #13, #14, see `icons`).
/// Player-controlled: click a unit, then click the ground to move it.
/// Infantry auto-fire when spotting an enemy or receiving a shared
/// contact; Mortar and Artillery have no sensors and only fire when
/// communicating with a sensor-capable unit that spots the target.
#[derive(Component)]
pub struct Squad {
    pub id: u32,
    pub name: &'static str,
    pub kind: UnitKind,
    /// Ground destination ordered by the player, if any.
    pub destination: Option<Vec3>,
    /// Seconds until the unit can fire again.
    pub attack_timer: f32,
}

/// HQ node — the hub of the comms overlay. Links run HQ ↔ squads.
#[derive(Component)]
pub struct HQNode;

/// Half-extent of the flat map; the ground is a `2 * MAP_EXTENT` square.
pub const MAP_EXTENT: f32 = 40.0;

/// The front line: a north-south line at this X. NATO territory is west
/// of it (`x < FRONT_LINE_X`); hostile territory is east of it. Squads
/// defend west of the line and enemy waves enter from the east.
pub const FRONT_LINE_X: f32 = 18.0;

/// HQ position: on the west (NATO) side, south of the Baltic Sea.
pub const HQ_POS: Vec3 = Vec3::new(-30.0, 2.0, -6.0);

/// Whether `x` is on the NATO (west) side of the front line.
pub fn nato_side(x: f32) -> bool {
    x < FRONT_LINE_X
}

/// Whether `x` is on the hostile (east) side of the front line.
pub fn enemy_side(x: f32) -> bool {
    x > FRONT_LINE_X
}

pub fn setup_lighting(mut ambient: ResMut<bevy::light::GlobalAmbientLight>) {
    ambient.brightness = 120.0;
    ambient.color = Color::srgb(0.85, 0.88, 0.92);
}

pub fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            illuminance: 1_200.0,
            contact_shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(40.0, 60.0, 25.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// The front line and HQ on the west — the eastern-flank map
/// (issue #3). The ground itself is streamed real terrain (bevytiles,
/// anchored at Warsaw); the NATO/hostile split is read from the front
/// line, not from ground planes. Named places come from the streamed
/// background map, so there are no `MapFeature` markers (issue #12).
pub fn spawn_map(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    icons: Res<super::icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    // Shared unit cube; places scale it (GDD §5: extruded geometry, no textures).
    let unit = meshes.add(Cuboid::new(1.0, 1.0, 1.0));

    // The front line itself: an amber line running north-south, with posts.
    let front_color = Color::srgb(0.95, 0.75, 0.35);
    commands.spawn((
        GroundAnchored { offset: 0.1 },
        Name::new("Front line"),
        Transform::from_translation(shift(&world, Vec3::new(FRONT_LINE_X, 0.1, 0.0)))
            .with_scale(Vec3::new(0.8, 0.2, MAP_EXTENT * 2.0)),
        Mesh3d(unit.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: front_color,
            emissive: front_color.into(),
            perceptual_roughness: 0.4,
            ..default()
        })),
    ));
    for z in [-30.0, -10.0, 10.0, 30.0] {
        commands.spawn((
            GroundAnchored { offset: 0.6 },
            Name::new("Front-line post"),
            Transform::from_translation(shift(&world, Vec3::new(FRONT_LINE_X, 0.6, z)))
                .with_scale(Vec3::new(0.6, 1.2, 0.6)),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: front_color,
                emissive: front_color.into(),
                perceptual_roughness: 0.4,
                ..default()
            })),
        ));
    }

    // HQ on the west (NATO) side — the hub the overlay links to, as a
    // flat APP-6(E) Signal Battalion HQ symbol (issues #12, #14).
    commands.spawn((
        GroundAnchored { offset: 0.2 },
        HQNode,
        Name::new("HQ (west)"),
        Transform::from_translation(shift(&world, Vec3::new(HQ_POS.x, 0.0, HQ_POS.z)))
            .with_scale(Vec3::new(7.0, 1.0, 7.0)),
        Mesh3d(icons.plane.clone()),
        MeshMaterial3d(icons.hq.clone()),
    ));
}

/// Starting positions of friendly units, all west of the front line
/// (NATO side): three mechanized infantry squads (with sensors), one
/// mortar section (no sensors, long range, high damage), and one
/// field artillery platoon (no sensors, very long range, very high damage).
pub const SQUAD_STARTS: [(u32, &str, UnitKind, Vec3); 5] = [
    (
        1,
        "1st Squad",
        UnitKind::Infantry,
        Vec3::new(-20.0, 0.0, 6.0),
    ),
    (
        2,
        "2nd Squad",
        UnitKind::Infantry,
        Vec3::new(-12.0, 0.0, -4.0),
    ),
    (
        3,
        "3rd Squad",
        UnitKind::Infantry,
        Vec3::new(12.0, 0.0, 8.0),
    ),
    (
        4,
        "1st Mortar",
        UnitKind::Mortar,
        Vec3::new(0.0, 0.0, -10.0),
    ),
    (
        5,
        "1st Artillery",
        UnitKind::Artillery,
        Vec3::new(-18.0, 0.0, -14.0),
    ),
];

/// Friendly units as flat APP-6(E) map symbols (infantry, mortar, artillery).
pub fn spawn_squads(
    mut commands: Commands,
    icons: Res<super::icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    spawn_squads_inner(&mut commands, &icons, &world);
}

/// Reference-based version so `restart_mission` can respawn friendly units.
pub fn spawn_squads_inner(
    commands: &mut Commands,
    icons: &super::icons::IconSet,
    world: &bevytiles::config::WorldConfig,
) {
    for (id, name, kind, pos) in SQUAD_STARTS {
        let hp = kind.max_hp();
        let base = (
            GroundAnchored { offset: 0.2 },
            Squad {
                id,
                name,
                kind,
                destination: None,
                attack_timer: 0.0,
            },
            Health { hp, max_hp: hp },
            Faction::Friendly,
            Name::new(name),
            Transform::from_translation(shift(world, pos)).with_scale(kind.icon_scale()),
            Mesh3d(icons.plane.clone()),
            MeshMaterial3d(icons.unit_for(kind, id)),
        );
        if kind.has_sensors() {
            commands.spawn((base, Sensor));
        } else {
            commands.spawn(base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_line_splits_nato_from_hostile() {
        assert_eq!(FRONT_LINE_X, 18.0);
        assert!(nato_side(-40.0));
        assert!(nato_side(17.0));
        assert!(!nato_side(18.0));
        assert!(!nato_side(40.0));
        assert!(enemy_side(19.0));
        assert!(enemy_side(40.0));
        assert!(!enemy_side(17.0));
        assert!(!enemy_side(18.0));
    }

    #[test]
    fn hq_and_squads_start_west_of_the_front_line() {
        assert!(nato_side(HQ_POS.x));
        for (_, _, _, pos) in SQUAD_STARTS {
            assert!(
                nato_side(pos.x),
                "squad start {pos:?} must be west of the front line"
            );
        }
    }

    #[test]
    fn artillery_and_mortar_have_no_sensors_and_longer_heavier_fire() {
        let r = super::super::research::ResearchState::default();
        assert!(UnitKind::Infantry.has_sensors());
        assert!(!UnitKind::Mortar.has_sensors());
        assert!(!UnitKind::Artillery.has_sensors());

        assert!(UnitKind::Artillery.attack_range(&r) > UnitKind::Mortar.attack_range(&r));
        assert!(UnitKind::Mortar.attack_range(&r) > UnitKind::Infantry.attack_range(&r));

        assert!(UnitKind::Artillery.damage(&r) > UnitKind::Mortar.damage(&r));
        assert!(UnitKind::Mortar.damage(&r) > UnitKind::Infantry.damage(&r));
    }
}
