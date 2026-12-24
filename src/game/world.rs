//! M0 world: flat map, a few blocky buildings, and the friendly squads.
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

/// Flat ground plus a handful of blocky buildings for spatial reference.
pub fn spawn_map(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Ground"),
        Transform::from_xyz(0.0, -0.25, 0.0),
        Mesh3d(meshes.add(Cuboid::new(MAP_EXTENT * 2.0, 0.5, MAP_EXTENT * 2.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: GROUND,
            perceptual_roughness: 1.0,
            ..default()
        })),
    ));

    // Shared unit cube; buildings scale it (GDD §5: extruded geometry, no textures).
    let unit = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let buildings: [(Vec3, Vec3, Color); 6] = [
        (Vec3::new(-6.0, 1.5, -12.0), Vec3::new(7.0, 3.0, 5.0), SAND),
        (Vec3::new(9.0, 1.25, -9.0), Vec3::new(5.0, 2.5, 4.0), KHAKI),
        (Vec3::new(-16.0, 2.0, 0.0), Vec3::new(4.0, 4.0, 4.0), SLATE),
        (Vec3::new(16.0, 1.0, 3.0), Vec3::new(6.0, 2.0, 3.0), SAND),
        (Vec3::new(-2.0, 1.25, 12.0), Vec3::new(8.0, 2.5, 3.0), KHAKI),
        (Vec3::new(6.0, 1.75, 14.0), Vec3::new(3.0, 3.5, 3.0), SLATE),
    ];
    for (pos, size, color) in buildings {
        commands.spawn((
            Name::new("Building"),
            Transform::from_translation(pos).with_scale(size),
            Mesh3d(unit.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 1.0,
                ..default()
            })),
        ));
    }

    // HQ at the north edge — the hub the overlay links to.
    commands.spawn((
        HQNode,
        Name::new("HQ"),
        Transform::from_xyz(0.0, 2.0, -22.0).with_scale(Vec3::new(10.0, 4.0, 6.0)),
        Mesh3d(unit.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: SLATE,
            perceptual_roughness: 1.0,
            ..default()
        })),
    ));
}

/// Decorative terrain: patchwork fields, ribbon roads, hedgerows and trees.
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
            if x.abs() < 3.0 && z.abs() < 3.0 {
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
    // Ribbon roads (north-south and east-west).
    let road = Color::srgb(0.75, 0.70, 0.55);
    for (pos, size) in [
        (Vec3::new(-18.0, 0.08, 0.0), Vec3::new(2.4, 0.16, 80.0)),
        (Vec3::new(0.0, 0.08, 18.0), Vec3::new(80.0, 0.16, 2.4)),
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
    let squads: [(u32, &str, Vec3, Color, Color); 3] = [
        (
            1,
            "1st Squad",
            Vec3::new(-10.0, 0.0, 6.0),
            Color::srgb(0.42, 0.48, 0.32),
            Color::srgb(0.33, 0.39, 0.25),
        ),
        (
            2,
            "2nd Squad",
            Vec3::new(2.0, 0.0, -4.0),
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
