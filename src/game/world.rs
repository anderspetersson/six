//! M0 world: flat map, a few blocky buildings, and the friendly squads.
//! Palette per GDD §5: sage ground, sand/khaki/slate blocks, olive counters.

use bevy::prelude::*;

/// A friendly squad — an abstracted blocky vehicle counter (GDD §5).
/// M0: static, no AI, no comms yet.
#[derive(Component)]
pub struct Squad {
    pub id: u32,
    pub name: &'static str,
    pub hp: i32,
    pub max_hp: i32,
}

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
}

/// Three friendly squads as blocky vehicle counters (GDD §6 M0: 2–3 squads).
pub fn spawn_squads(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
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
