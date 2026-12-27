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

/// A friendly squad — an abstracted friendly unit shown as a flat
/// NATO-style map-symbol icon (issue #12, see `icons`).
/// Player-controlled: click a squad, then click the ground to move it.
/// Squads auto-fire at the nearest enemy in range (research sets range/damage).
#[derive(Component)]
pub struct Squad {
    pub id: u32,
    pub name: &'static str,
    pub hp: i32,
    /// Fixed squad HP. No research (communications or otherwise) raises it.
    pub max_hp: i32,
    /// Ground destination ordered by the player, if any.
    pub destination: Option<Vec3>,
    /// Seconds until the squad can fire again.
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
    // flat NATO star-in-circle icon (issue #12).
    commands.spawn((
        GroundAnchored { offset: 0.2 },
        HQNode,
        Name::new("HQ (west)"),
        Transform::from_translation(shift(&world, Vec3::new(HQ_POS.x, 0.0, HQ_POS.z)))
            .with_scale(Vec3::new(8.0, 1.0, 8.0)),
        Mesh3d(icons.plane.clone()),
        MeshMaterial3d(icons.hq.clone()),
    ));
}

/// Decorations riding the streamed terrain: hedgerows and trees, as
/// flat icons (issue #12) rather than 3D models. Fields, roads, the
/// Baltic Sea and the Vistula were flat-plane overlays on the old
/// ground; real terrain replaces them, so only the hedgerows and
/// trees remain. Deterministic layout, same every run.
pub fn spawn_decorations(
    mut commands: Commands,
    icons: Res<super::icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    // Hedgerows: flat dashed-strip icons between fields. The icon's
    // long axis is local +X; north-south hedgerows rotate Y by 90°.
    for (pos, along_z) in [
        (Vec3::new(-7.5, 0.0, -7.5), false),
        (Vec3::new(7.5, 0.0, 7.5), false),
        (Vec3::new(-7.5, 0.0, 22.5), true),
        (Vec3::new(22.5, 0.0, -7.5), true),
        (Vec3::new(-22.5, 0.0, 7.5), true),
    ] {
        let mut transform =
            Transform::from_translation(shift(&world, pos)).with_scale(Vec3::new(12.0, 1.0, 1.6));
        if along_z {
            transform.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        }
        commands.spawn((
            GroundAnchored { offset: 0.15 },
            Name::new("Hedgerow"),
            transform,
            Mesh3d(icons.plane.clone()),
            MeshMaterial3d(icons.hedgerow.clone()),
        ));
    }
    // Trees: flat canopy icons, anchored to the terrain.
    for (x, z) in [
        (-30.0, -25.0),
        (-24.0, 12.0),
        (-12.0, -28.0),
        (4.0, -30.0),
        (20.0, -25.0),
        (30.0, -12.0),
        (28.0, 14.0),
        (18.0, 28.0),
        (-4.0, 30.0),
        (-28.0, 28.0),
        (-32.0, 2.0),
        (32.0, 4.0),
    ] {
        commands.spawn((
            GroundAnchored { offset: 0.15 },
            Name::new("Tree"),
            Transform::from_translation(shift(&world, Vec3::new(x, 0.0, z)))
                .with_scale(Vec3::new(3.2, 1.0, 3.2)),
            Mesh3d(icons.plane.clone()),
            MeshMaterial3d(icons.tree.clone()),
        ));
    }
}

/// Starting positions of the three friendly squads, all west of the
/// front line (NATO side), facing the enemy entry from the east.
/// The color is the squad's icon tint (see `icons`).
pub const SQUAD_STARTS: [(u32, &str, Vec3, Color); 3] = [
    (
        1,
        "1st Squad",
        Vec3::new(-20.0, 0.0, 6.0),
        Color::srgb(0.42, 0.48, 0.32),
    ),
    (
        2,
        "2nd Squad",
        Vec3::new(-12.0, 0.0, -4.0),
        Color::srgb(0.47, 0.52, 0.35),
    ),
    (
        3,
        "3rd Squad",
        Vec3::new(12.0, 0.0, 8.0),
        Color::srgb(0.38, 0.44, 0.30),
    ),
];

/// Three friendly squads as flat map-symbol icons (GDD §6 M0: 2–3 squads).
pub fn spawn_squads(
    mut commands: Commands,
    icons: Res<super::icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    spawn_squads_inner(&mut commands, &icons, &world);
}

/// Reference-based version so `restart_mission` can respawn squads.
pub fn spawn_squads_inner(
    commands: &mut Commands,
    icons: &super::icons::IconSet,
    world: &bevytiles::config::WorldConfig,
) {
    for (id, name, pos, _) in SQUAD_STARTS {
        commands.spawn((
            GroundAnchored { offset: 0.2 },
            Squad {
                id,
                name,
                hp: 10,
                max_hp: 10,
                destination: None,
                attack_timer: 0.0,
            },
            Name::new(name),
            Transform::from_translation(shift(world, pos)).with_scale(Vec3::new(3.6, 1.0, 3.6)),
            Mesh3d(icons.plane.clone()),
            MeshMaterial3d(icons.squad_for(id)),
        ));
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
        for (_, _, pos, _) in SQUAD_STARTS {
            assert!(
                nato_side(pos.x),
                "squad start {pos:?} must be west of the front line"
            );
        }
    }
}
