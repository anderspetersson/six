//! The NATO eastern-flank map (issue #3): a stylized eastern NATO frontier.
//! NATO territory lies west of the front line, hostile forces east of it.
//! Orientation: east is +X, north is -Z (camera sits south, +Z, looking
//! north). The ground is split at the front line: sage NATO ground west,
//! darker hostile ground east, with the Baltic Sea in the north-west,
//! the Vistula river running north-south, and named Polish cities and
//! forward positions west of the line. Enemy waves enter from the east.
//! Palette per GDD §5: sage ground, sand/khaki/slate blocks, olive counters.

use bevy::prelude::*;

/// A friendly squad — an abstracted blocky vehicle counter (GDD §5).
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

/// A named place on the real map: a city, a forward position, or an
/// enemy staging area. Rendered as a blocky cube; the HUD lists it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MapKind {
    City,
    ForwardPosition,
    EnemyStaging,
}

#[derive(Debug, Clone, Copy)]
pub struct MapFeature {
    pub name: &'static str,
    pub kind: MapKind,
    pub pos: Vec3,
    pub size: Vec3,
    pub color: Color,
}

/// The named places of the eastern-flank map. Cities and forward
/// positions are west of the front line (NATO side); enemy staging
/// areas are east of it. Positions are (x, y, z); north is -Z.
pub const MAP_FEATURES: [MapFeature; 8] = [
    MapFeature {
        name: "Warsaw",
        kind: MapKind::City,
        pos: Vec3::new(-16.0, 1.5, -10.0),
        size: Vec3::new(7.0, 3.0, 6.0),
        color: SAND,
    },
    MapFeature {
        name: "Gdansk",
        kind: MapKind::City,
        pos: Vec3::new(-23.0, 1.25, -16.0),
        size: Vec3::new(5.0, 2.5, 5.0),
        color: KHAKI,
    },
    MapFeature {
        name: "Poznan",
        kind: MapKind::City,
        pos: Vec3::new(-26.0, 1.25, 8.0),
        size: Vec3::new(6.0, 2.5, 5.0),
        color: SLATE,
    },
    MapFeature {
        name: "Wroclaw",
        kind: MapKind::City,
        pos: Vec3::new(-24.0, 1.25, 20.0),
        size: Vec3::new(6.0, 2.5, 5.0),
        color: SAND,
    },
    MapFeature {
        name: "Bialystok (forward position)",
        kind: MapKind::ForwardPosition,
        pos: Vec3::new(14.0, 1.25, -14.0),
        size: Vec3::new(5.0, 2.5, 4.0),
        color: Color::srgb(0.35, 0.55, 0.45),
    },
    MapFeature {
        name: "Lublin (forward position)",
        kind: MapKind::ForwardPosition,
        pos: Vec3::new(12.0, 1.25, 14.0),
        size: Vec3::new(5.0, 2.5, 4.0),
        color: Color::srgb(0.35, 0.55, 0.45),
    },
    MapFeature {
        name: "Enemy staging (north)",
        kind: MapKind::EnemyStaging,
        pos: Vec3::new(32.0, 1.25, -18.0),
        size: Vec3::new(6.0, 2.5, 5.0),
        color: Color::srgb(0.65, 0.35, 0.32),
    },
    MapFeature {
        name: "Enemy staging (south)",
        kind: MapKind::EnemyStaging,
        pos: Vec3::new(32.0, 1.25, 16.0),
        size: Vec3::new(6.0, 2.5, 5.0),
        color: Color::srgb(0.65, 0.35, 0.32),
    },
];

const SAND: Color = Color::srgb(0.82, 0.76, 0.60);
const KHAKI: Color = Color::srgb(0.66, 0.62, 0.46);
const SLATE: Color = Color::srgb(0.52, 0.56, 0.58);
const GROUND: Color = Color::srgb(0.60, 0.66, 0.52);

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

/// Split ground (NATO west / hostile east), the front line, named
/// places, and HQ on the west — the eastern-flank map (issue #3).
pub fn spawn_map(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Ground split at the front line: sage NATO ground west, darker
    // hostile ground east, so the flank reads at a glance.
    let west_width = FRONT_LINE_X + MAP_EXTENT; // -40..FRONT_LINE_X
    let east_width = MAP_EXTENT - FRONT_LINE_X; // FRONT_LINE_X..40
    commands.spawn((
        Name::new("NATO ground (west)"),
        Transform::from_xyz(-MAP_EXTENT + west_width / 2.0, -0.25, 0.0),
        Mesh3d(meshes.add(Cuboid::new(west_width, 0.5, MAP_EXTENT * 2.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: GROUND,
            perceptual_roughness: 1.0,
            ..default()
        })),
    ));
    commands.spawn((
        Name::new("Hostile ground (east)"),
        Transform::from_xyz(FRONT_LINE_X + east_width / 2.0, -0.25, 0.0),
        Mesh3d(meshes.add(Cuboid::new(east_width, 0.5, MAP_EXTENT * 2.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.48, 0.42),
            perceptual_roughness: 1.0,
            ..default()
        })),
    ));

    // Shared unit cube; places scale it (GDD §5: extruded geometry, no textures).
    let unit = meshes.add(Cuboid::new(1.0, 1.0, 1.0));

    // The front line itself: an amber line running north-south, with posts.
    let front_color = Color::srgb(0.95, 0.75, 0.35);
    commands.spawn((
        Name::new("Front line"),
        Transform::from_xyz(FRONT_LINE_X, 0.1, 0.0).with_scale(Vec3::new(
            0.8,
            0.2,
            MAP_EXTENT * 2.0,
        )),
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
            Name::new("Front-line post"),
            Transform::from_xyz(FRONT_LINE_X, 0.6, z).with_scale(Vec3::new(0.6, 1.2, 0.6)),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: front_color,
                emissive: front_color.into(),
                perceptual_roughness: 0.4,
                ..default()
            })),
        ));
    }

    // Named places: cities and forward positions west of the line,
    // enemy staging areas east of it.
    for feature in MAP_FEATURES {
        commands.spawn((
            Name::new(feature.name),
            Transform::from_translation(feature.pos).with_scale(feature.size),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: feature.color,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    }

    // HQ on the west (NATO) side — the hub the overlay links to.
    let hq = commands
        .spawn((
            HQNode,
            Name::new("HQ (west)"),
            Transform::from_translation(HQ_POS).with_scale(Vec3::new(10.0, 4.0, 6.0)),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: SLATE,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ))
        .id();
    commands.entity(hq).with_children(|parent| {
        parent.spawn((
            Name::new("HQ marker"),
            Transform::from_xyz(0.0, 2.2, 0.0).with_scale(Vec3::new(6.0, 0.5, 3.0)),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(0.3, 0.5, 0.8), // NATO blue
                emissive: Color::srgb(0.3, 0.5, 0.8).into(),
                perceptual_roughness: 0.4,
                ..default()
            })),
        ));
    });
}

/// Decorative terrain: the Baltic Sea (north-west), the Vistula river
/// (north-south), patchwork fields, supply roads, hedgerows and trees.
/// Deterministic layout so the map reads the same every run.
pub fn spawn_decorations(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let unit = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let field_colors = [
        Color::srgb(0.58, 0.64, 0.48),
        Color::srgb(0.72, 0.68, 0.52),
        Color::srgb(0.50, 0.60, 0.44),
        Color::srgb(0.80, 0.74, 0.58),
    ];
    // Checkerboard fields, 14-unit patches.
    for ix in -2i32..=2i32 {
        for iz in -2i32..=2i32 {
            let (x, z) = (ix as f32 * 15.0, iz as f32 * 15.0);
            // Skip the Baltic Sea (north-west) and the Vistula river.
            if (x < -22.0 && z < -12.0) || (x + 10.0).abs() < 3.0 {
                continue;
            }
            commands.spawn((
                Name::new("Field"),
                Transform::from_xyz(x, 0.06, z).with_scale(Vec3::new(13.0, 0.12, 13.0)),
                Mesh3d(unit.clone()),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: field_colors[((ix + iz).rem_euclid(4i32)) as usize],
                    perceptual_roughness: 1.0,
                    ..default()
                })),
            ));
        }
    }
    // Supply roads: west north-south, and an east-west road from HQ
    // (west) toward the front line, where the forward positions sit.
    let road = Color::srgb(0.75, 0.70, 0.55);
    for (pos, size) in [
        (Vec3::new(-26.0, 0.08, 0.0), Vec3::new(2.4, 0.16, 80.0)),
        (Vec3::new(-6.0, 0.08, -8.0), Vec3::new(50.0, 0.16, 2.4)),
    ] {
        commands.spawn((
            Name::new("Road"),
            Transform::from_translation(pos).with_scale(size),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: road,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    }
    // Baltic Sea (north-west) and the Vistula river (north-south).
    // Raised above the fields so they read as water, not ground.
    let sea = Color::srgb(0.30, 0.50, 0.68);
    for (name, pos, size, color) in [
        (
            "Baltic Sea",
            Vec3::new(-31.0, 0.12, -26.0),
            Vec3::new(18.0, 0.12, 28.0),
            sea,
        ),
        (
            "Vistula",
            Vec3::new(-10.0, 0.12, 0.0),
            Vec3::new(2.4, 0.12, 80.0),
            Color::srgb(0.35, 0.55, 0.70),
        ),
    ] {
        commands.spawn((
            Name::new(name),
            Transform::from_translation(pos).with_scale(size),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    }
    // Hedgerows: low green walls between fields.
    let hedge = Color::srgb(0.35, 0.50, 0.32);
    for (pos, size) in [
        (Vec3::new(-7.5, 0.3, -7.5), Vec3::new(12.0, 0.6, 1.2)),
        (Vec3::new(7.5, 0.3, 7.5), Vec3::new(12.0, 0.6, 1.2)),
        (Vec3::new(-7.5, 0.3, 22.5), Vec3::new(1.2, 0.6, 12.0)),
        (Vec3::new(22.5, 0.3, -7.5), Vec3::new(1.2, 0.6, 12.0)),
        (Vec3::new(-22.5, 0.3, 7.5), Vec3::new(1.2, 0.6, 12.0)),
    ] {
        commands.spawn((
            Name::new("Hedgerow"),
            Transform::from_translation(pos).with_scale(size),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: hedge,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    }
    // Trees: trunk + cone canopy.
    let trunk = Color::srgb(0.45, 0.35, 0.25);
    let canopy = Color::srgb(0.32, 0.48, 0.30);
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
            Name::new("Tree"),
            Transform::from_xyz(x, 0.8, z),
            Mesh3d(meshes.add(Cuboid::new(0.8, 1.6, 0.8))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: trunk,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
        commands.spawn((
            Name::new("Canopy"),
            Transform::from_xyz(x, 2.6, z),
            Mesh3d(meshes.add(Cone::new(2.2, 3.4))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: canopy,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    }
}

/// Starting positions of the three friendly squads, all west of the
/// front line (NATO side), facing the enemy entry from the east.
pub const SQUAD_STARTS: [(u32, &str, Vec3, Color, Color); 3] = [
    (
        1,
        "1st Squad",
        Vec3::new(-20.0, 0.0, 6.0),
        Color::srgb(0.42, 0.48, 0.32),
        Color::srgb(0.33, 0.39, 0.25),
    ),
    (
        2,
        "2nd Squad",
        Vec3::new(-12.0, 0.0, -4.0),
        Color::srgb(0.47, 0.52, 0.35),
        Color::srgb(0.37, 0.42, 0.28),
    ),
    (
        3,
        "3rd Squad",
        Vec3::new(12.0, 0.0, 8.0),
        Color::srgb(0.38, 0.44, 0.30),
        Color::srgb(0.30, 0.35, 0.23),
    ),
];

/// Three friendly squads as blocky vehicle counters (GDD §6 M0: 2–3 squads).
pub fn spawn_squads(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    spawn_squads_inner(&mut commands, &mut meshes, &mut materials);
}

/// Reference-based version so `restart_mission` can respawn squads.
pub fn spawn_squads_inner(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let squads = SQUAD_STARTS;

    for (id, name, pos, body_color, top_color) in squads {
        let body = commands
            .spawn((
                Squad {
                    id,
                    name,
                    hp: 10,
                    max_hp: 10,
                    destination: None,
                    attack_timer: 0.0,
                },
                Name::new(name),
                Transform::from_translation(pos + Vec3::Y * 0.4),
                Mesh3d(meshes.add(Cuboid::new(1.6, 0.8, 2.6))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: body_color,
                    perceptual_roughness: 1.0,
                    ..default()
                })),
            ))
            .id();

        commands.entity(body).with_children(|parent| {
            parent.spawn((
                Name::new("top"),
                Transform::from_xyz(0.0, 0.65, -0.2),
                Mesh3d(meshes.add(Cuboid::new(1.0, 0.5, 1.2))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: top_color,
                    perceptual_roughness: 1.0,
                    ..default()
                })),
            ));
        });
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
        for (_, _, pos, _, _) in SQUAD_STARTS {
            assert!(
                nato_side(pos.x),
                "squad start {pos:?} must be west of the front line"
            );
        }
    }

    #[test]
    fn named_places_are_on_the_expected_side() {
        for feature in MAP_FEATURES {
            match feature.kind {
                MapKind::City | MapKind::ForwardPosition => {
                    assert!(
                        nato_side(feature.pos.x),
                        "{} must be west of the front line",
                        feature.name
                    );
                }
                MapKind::EnemyStaging => {
                    assert!(
                        enemy_side(feature.pos.x),
                        "{} must be east of the front line",
                        feature.name
                    );
                }
            }
        }
        // The coastal city sits by the Baltic Sea (north-west).
        let gdansk = MAP_FEATURES.iter().find(|f| f.name == "Gdansk").unwrap();
        assert!(gdansk.pos.x < -22.0 && gdansk.pos.z < -12.0);
    }
}
