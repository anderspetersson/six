//! Transient combat feedback: layered low-poly flat-shaded explosions,
//! muzzle flashes, and tapering tracer streaks matching the Nordic diorama
//! aesthetic.
//!
//! All meshes and material ramps are pre-built once at startup in
//! [`EffectAssets`] so combat events never allocate GPU assets per frame.
//! Every spawned entity carries [`Effect`] so mission restarts clean up
//! all transient visuals deterministically.
//!
//! [`update_effects`] runs in `Update` driven by `Time<Virtual>`, so
//! animations run smoothly at display frame rate while still freezing on
//! pause and scaling with simulation speed.

use std::sync::atomic::{AtomicU64, Ordering};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::terrain::TerrainData;
use super::terrain::noise::Rng;

/// Gravity applied to tumbling debris shards and ballistic sparks (m/s²).
const GRAVITY: f32 = 22.0;

/// Monotonic sequence mixed with world position so repeated impacts at
/// the same coordinate still vary organically.
static EFFECT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Scale and composition of an explosion, matched to the weapon or event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplosionKind {
    /// Small impact flash, sparks, and dust puff when a squad takes a hit.
    SmallHit,
    /// Medium fiery detonation when a direct-fire hit destroys a unit.
    UnitDestroyed,
    /// Heavy high-explosive mortar impact with snow/earth ejecta plume.
    MortarImpact,
    /// Massive field artillery detonation with dual shockwaves and tall plume.
    ArtilleryImpact,
}

/// Marker component placed on every transient combat-effect entity so
/// `restart_mission` despawns them all cleanly.
#[derive(Component)]
pub struct Effect {
    /// Elapsed wall-scaled time in seconds. Negative while waiting for `delay`.
    pub age: f32,
    pub lifetime: f32,
}

/// Animation behavior driving one transient combat-effect entity.
#[derive(Component)]
pub enum EffectAnim {
    /// Rapidly expanding white-hot core flash sphere cooling through the
    /// fireball ramp.
    Flash { start_scale: f32, peak_scale: f32 },
    /// Flat-shaded fireball cluster lobe: shoots outward with strong drag,
    /// expands, tumbles, and cools from white-hot through orange to soot.
    Fireball {
        velocity: Vec3,
        drag: f32,
        spin: Vec3,
        start_scale: f32,
        peak_scale: f32,
    },
    /// Buoyant billowing smoke puff (dark soot or bright snow mist) that
    /// rises, expands, tumbles lazily, and fades through an alpha ramp.
    Smoke {
        velocity: Vec3,
        buoyancy: f32,
        drag: f32,
        spin: Vec3,
        start_scale: f32,
        end_scale: f32,
        snow: bool,
    },
    /// Ground-hugging shockwave ring expanding radially and fading out.
    Shockwave {
        start_radius: f32,
        end_radius: f32,
        thickness_y: f32,
        hot: bool,
    },
    /// Vertical snow/earth blast ejecta cone erupting out of the terrain.
    Plume {
        base_pos: Vec3,
        start_radius: f32,
        end_radius: f32,
        peak_height: f32,
        snow: bool,
    },
    /// Low-poly charred crater disc hugging the terrain and fading slowly.
    Scorch { radius: f32 },
    /// Tumbling low-poly rock/soil/snow chunk following a ballistic arc
    /// with a single damped ground bounce.
    Debris {
        velocity: Vec3,
        spin: Vec3,
        ground_y: f32,
        bounced: bool,
        base_scale: Vec3,
    },
    /// Velocity-aligned glowing spark streak cooling from white-gold to ember.
    Spark {
        velocity: Vec3,
        ground_y: f32,
        length: f32,
        width: f32,
    },
    /// Short-lived unshadowed warm flash illuminating surrounding snow.
    FlashLight { peak_intensity: f32 },
    /// Brief shot tracer streak between shooter and target that tapers out.
    Tracer { base_scale: Vec3 },
}

/// Shared low-poly flat-shaded meshes and pre-built material ramps for
/// combat effects. Allocated once at startup.
#[derive(Resource)]
pub struct EffectAssets {
    pub unit_cuboid: Handle<Mesh>,
    pub puff_ico: Handle<Mesh>,
    pub shard_ico: Handle<Mesh>,
    pub shockwave_ring: Handle<Mesh>,
    pub plume_cone: Handle<Mesh>,
    pub scorch_disc: Handle<Mesh>,

    /// Thermal cooling ramp: white-yellow -> gold -> orange -> red -> crimson -> char -> soot.
    pub fireball_ramp: Vec<Handle<StandardMaterial>>,
    /// Lit matte soot smoke fading from dense to transparent.
    pub smoke_dark_ramp: Vec<Handle<StandardMaterial>>,
    /// Lit matte snow/dust mist fading from dense to transparent.
    pub smoke_snow_ramp: Vec<Handle<StandardMaterial>>,
    /// Warm translucent shockwave ring fading out.
    pub shockwave_hot_ramp: Vec<Handle<StandardMaterial>>,
    /// Cool white-blue air/snow condensation ring fading out.
    pub shockwave_dust_ramp: Vec<Handle<StandardMaterial>>,
    /// Dark charred crater disc fading slowly over the terrain.
    pub scorch_ramp: Vec<Handle<StandardMaterial>>,

    pub debris_dark: Handle<StandardMaterial>,
    pub debris_snow: Handle<StandardMaterial>,
    pub spark_hot: Handle<StandardMaterial>,
    pub spark_ember: Handle<StandardMaterial>,

    pub tracer_infantry: Handle<StandardMaterial>,
    pub tracer_mortar: Handle<StandardMaterial>,
    pub tracer_artillery: Handle<StandardMaterial>,
    pub tracer_enemy: Handle<StandardMaterial>,
}

fn flat_shaded(mesh: Mesh) -> Mesh {
    mesh.with_duplicated_vertices().with_computed_flat_normals()
}

fn emissive_material(
    materials: &mut Assets<StandardMaterial>,
    color: Color,
    emissive_scale: f32,
    unlit: bool,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: color,
        emissive: LinearRgba::from(color) * emissive_scale,
        perceptual_roughness: 0.45,
        unlit,
        ..default()
    })
}

fn blended_material(
    materials: &mut Assets<StandardMaterial>,
    color: Color,
    roughness: f32,
    unlit: bool,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: color,
        perceptual_roughness: roughness,
        alpha_mode: AlphaMode::Blend,
        unlit,
        ..default()
    })
}

pub fn build_effect_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let puff_mesh = flat_shaded(
        Sphere::new(1.0)
            .mesh()
            .ico(1)
            .unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(8, 5)),
    );
    let shard_mesh = flat_shaded(
        Sphere::new(1.0)
            .mesh()
            .ico(0)
            .unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(6, 4)),
    );
    // Torus::new(inner_radius, outer_radius) lies flat in the XZ plane.
    // minor_resolution(4) keeps crisp beveled low-poly facets.
    let shockwave_mesh = flat_shaded(
        Torus::new(0.84, 1.0)
            .mesh()
            .major_resolution(18)
            .minor_resolution(4)
            .build(),
    );
    // Upward-flaring splash cone for mortar/artillery snow and earth plumes.
    let plume_mesh = flat_shaded(
        ConicalFrustum {
            radius_top: 1.15,
            radius_bottom: 0.36,
            height: 1.0,
        }
        .mesh()
        .resolution(7)
        .build(),
    );
    let scorch_mesh = flat_shaded(Cylinder::new(1.0, 0.04).mesh().resolution(10).build());

    let fireball_ramp = vec![
        emissive_material(&mut materials, Color::srgb(1.0, 0.99, 0.90), 3.6, true),
        emissive_material(&mut materials, Color::srgb(1.0, 0.88, 0.36), 2.7, true),
        emissive_material(&mut materials, Color::srgb(1.0, 0.58, 0.14), 2.0, false),
        emissive_material(&mut materials, Color::srgb(0.95, 0.32, 0.07), 1.4, false),
        emissive_material(&mut materials, Color::srgb(0.68, 0.15, 0.06), 0.75, false),
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.26, 0.14, 0.11),
            emissive: LinearRgba::rgb(0.22, 0.05, 0.01),
            perceptual_roughness: 0.95,
            ..default()
        }),
        blended_material(
            &mut materials,
            Color::srgba(0.14, 0.13, 0.14, 0.78),
            1.0,
            false,
        ),
    ];

    let smoke_dark_ramp = [
        (0.14, 0.13, 0.14, 0.86),
        (0.17, 0.16, 0.17, 0.74),
        (0.20, 0.20, 0.22, 0.58),
        (0.24, 0.24, 0.27, 0.42),
        (0.27, 0.28, 0.31, 0.24),
        (0.30, 0.31, 0.35, 0.10),
    ]
    .into_iter()
    .map(|(r, g, b, a)| blended_material(&mut materials, Color::srgba(r, g, b, a), 1.0, false))
    .collect();

    let smoke_snow_ramp = [
        (0.90, 0.93, 0.97, 0.86),
        (0.84, 0.88, 0.93, 0.68),
        (0.79, 0.83, 0.89, 0.48),
        (0.76, 0.80, 0.87, 0.28),
        (0.75, 0.80, 0.86, 0.10),
    ]
    .into_iter()
    .map(|(r, g, b, a)| blended_material(&mut materials, Color::srgba(r, g, b, a), 0.96, false))
    .collect();

    let shockwave_hot_ramp = [
        (1.0, 0.90, 0.62, 0.85),
        (1.0, 0.72, 0.34, 0.64),
        (0.95, 0.52, 0.24, 0.42),
        (0.82, 0.44, 0.26, 0.22),
        (0.70, 0.48, 0.36, 0.08),
    ]
    .into_iter()
    .map(|(r, g, b, a)| blended_material(&mut materials, Color::srgba(r, g, b, a), 0.5, true))
    .collect();

    let shockwave_dust_ramp = [
        (0.94, 0.97, 1.0, 0.68),
        (0.86, 0.90, 0.95, 0.48),
        (0.80, 0.85, 0.91, 0.30),
        (0.76, 0.82, 0.88, 0.16),
        (0.75, 0.80, 0.87, 0.06),
    ]
    .into_iter()
    .map(|(r, g, b, a)| blended_material(&mut materials, Color::srgba(r, g, b, a), 0.8, true))
    .collect();

    let scorch_ramp = [0.82, 0.64, 0.44, 0.24, 0.09]
        .into_iter()
        .map(|a| {
            blended_material(
                &mut materials,
                Color::srgba(0.09, 0.08, 0.08, a),
                1.0,
                false,
            )
        })
        .collect();

    commands.insert_resource(EffectAssets {
        unit_cuboid: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        puff_ico: meshes.add(puff_mesh),
        shard_ico: meshes.add(shard_mesh),
        shockwave_ring: meshes.add(shockwave_mesh),
        plume_cone: meshes.add(plume_mesh),
        scorch_disc: meshes.add(scorch_mesh),
        fireball_ramp,
        smoke_dark_ramp,
        smoke_snow_ramp,
        shockwave_hot_ramp,
        shockwave_dust_ramp,
        scorch_ramp,
        debris_dark: materials.add(StandardMaterial {
            base_color: Color::srgb(0.18, 0.16, 0.15),
            perceptual_roughness: 0.95,
            ..default()
        }),
        debris_snow: materials.add(StandardMaterial {
            base_color: Color::srgb(0.88, 0.92, 0.97),
            perceptual_roughness: 0.88,
            ..default()
        }),
        spark_hot: emissive_material(&mut materials, Color::srgb(1.0, 0.90, 0.45), 3.0, true),
        spark_ember: emissive_material(&mut materials, Color::srgb(1.0, 0.42, 0.08), 1.5, true),
        tracer_infantry: emissive_material(
            &mut materials,
            Color::srgb(0.98, 0.88, 0.48),
            2.0,
            true,
        ),
        tracer_mortar: emissive_material(&mut materials, Color::srgb(1.0, 0.68, 0.24), 2.2, true),
        tracer_artillery: emissive_material(
            &mut materials,
            Color::srgb(1.0, 0.95, 0.78),
            2.6,
            true,
        ),
        tracer_enemy: emissive_material(&mut materials, Color::srgb(1.0, 0.44, 0.24), 1.9, true),
    });
}

fn next_rng(pos: Vec3) -> Rng {
    let seq = EFFECT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let seed = (pos.x.to_bits() as u64)
        ^ ((pos.z.to_bits() as u64).rotate_left(21))
        ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    Rng::new(seed)
}

#[inline]
fn ramp_index(t: f32, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    ((t.clamp(0.0, 1.0) * (len - 1) as f32).round() as usize).min(len - 1)
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[inline]
fn swap_material(mat: &mut MeshMaterial3d<StandardMaterial>, next: &Handle<StandardMaterial>) {
    if mat.0 != *next {
        mat.0 = next.clone();
    }
}

struct ExplosionSpec {
    flash_radius: f32,
    flash_life: f32,
    light_intensity: f32,
    light_range: f32,
    light_life: f32,
    shockwave_radius: f32,
    shockwave_life: f32,
    has_dust_ring: bool,
    scorch_radius: f32,
    scorch_life: f32,
    plume_count: usize,
    plume_height: f32,
    plume_radius: f32,
    plume_life: f32,
    fireball_count: usize,
    fireball_scale: f32,
    fireball_speed: f32,
    fireball_life: (f32, f32),
    smoke_dark_count: usize,
    smoke_snow_count: usize,
    smoke_scale: f32,
    smoke_rise: f32,
    smoke_life: (f32, f32),
    debris_dark_count: usize,
    debris_snow_count: usize,
    debris_speed: f32,
    debris_scale: f32,
    spark_count: usize,
    spark_speed: f32,
    spark_length: f32,
}

fn spec_for(kind: ExplosionKind) -> ExplosionSpec {
    match kind {
        ExplosionKind::SmallHit => ExplosionSpec {
            flash_radius: 0.72,
            flash_life: 0.14,
            light_intensity: 0.0,
            light_range: 0.0,
            light_life: 0.0,
            shockwave_radius: 2.0,
            shockwave_life: 0.34,
            has_dust_ring: false,
            scorch_radius: 0.0,
            scorch_life: 0.0,
            plume_count: 0,
            plume_height: 0.0,
            plume_radius: 0.0,
            plume_life: 0.0,
            fireball_count: 3,
            fireball_scale: 0.55,
            fireball_speed: 3.4,
            fireball_life: (0.28, 0.42),
            smoke_dark_count: 2,
            smoke_snow_count: 2,
            smoke_scale: 0.72,
            smoke_rise: 1.5,
            smoke_life: (0.75, 1.15),
            debris_dark_count: 3,
            debris_snow_count: 1,
            debris_speed: 7.5,
            debris_scale: 0.16,
            spark_count: 5,
            spark_speed: 11.0,
            spark_length: 0.42,
        },
        ExplosionKind::UnitDestroyed => ExplosionSpec {
            flash_radius: 1.4,
            flash_life: 0.22,
            light_intensity: 110_000.0,
            light_range: 12.0,
            light_life: 0.28,
            shockwave_radius: 4.1,
            shockwave_life: 0.50,
            has_dust_ring: false,
            scorch_radius: 1.35,
            scorch_life: 4.5,
            plume_count: 0,
            plume_height: 0.0,
            plume_radius: 0.0,
            plume_life: 0.0,
            fireball_count: 6,
            fireball_scale: 0.92,
            fireball_speed: 5.2,
            fireball_life: (0.48, 0.78),
            smoke_dark_count: 6,
            smoke_snow_count: 2,
            smoke_scale: 1.05,
            smoke_rise: 2.1,
            smoke_life: (1.5, 2.3),
            debris_dark_count: 6,
            debris_snow_count: 2,
            debris_speed: 10.5,
            debris_scale: 0.22,
            spark_count: 8,
            spark_speed: 14.5,
            spark_length: 0.58,
        },
        ExplosionKind::MortarImpact => ExplosionSpec {
            flash_radius: 2.1,
            flash_life: 0.28,
            light_intensity: 220_000.0,
            light_range: 18.0,
            light_life: 0.36,
            shockwave_radius: 6.0,
            shockwave_life: 0.68,
            has_dust_ring: true,
            scorch_radius: 2.15,
            scorch_life: 7.0,
            plume_count: 1,
            plume_height: 4.6,
            plume_radius: 1.9,
            plume_life: 0.65,
            fireball_count: 9,
            fireball_scale: 1.22,
            fireball_speed: 6.8,
            fireball_life: (0.62, 1.02),
            smoke_dark_count: 9,
            smoke_snow_count: 5,
            smoke_scale: 1.4,
            smoke_rise: 2.6,
            smoke_life: (2.1, 3.2),
            debris_dark_count: 8,
            debris_snow_count: 4,
            debris_speed: 13.5,
            debris_scale: 0.28,
            spark_count: 12,
            spark_speed: 18.0,
            spark_length: 0.72,
        },
        ExplosionKind::ArtilleryImpact => ExplosionSpec {
            flash_radius: 3.1,
            flash_life: 0.36,
            light_intensity: 440_000.0,
            light_range: 28.0,
            light_life: 0.48,
            shockwave_radius: 9.2,
            shockwave_life: 0.92,
            has_dust_ring: true,
            scorch_radius: 3.25,
            scorch_life: 9.5,
            plume_count: 2,
            plume_height: 7.2,
            plume_radius: 2.8,
            plume_life: 0.85,
            fireball_count: 13,
            fireball_scale: 1.65,
            fireball_speed: 8.8,
            fireball_life: (0.78, 1.32),
            smoke_dark_count: 14,
            smoke_snow_count: 8,
            smoke_scale: 1.9,
            smoke_rise: 3.3,
            smoke_life: (2.6, 4.2),
            debris_dark_count: 12,
            debris_snow_count: 6,
            debris_speed: 16.5,
            debris_scale: 0.36,
            spark_count: 18,
            spark_speed: 22.0,
            spark_length: 0.92,
        },
    }
}

/// Spawn a terrain-anchored, multi-layered low-poly explosion at `pos`.
pub fn spawn_explosion(
    commands: &mut Commands,
    assets: &EffectAssets,
    terrain: &TerrainData,
    pos: Vec3,
    kind: ExplosionKind,
) {
    let spec = spec_for(kind);
    let mut rng = next_rng(pos);

    let ground_y = terrain.surface_y(pos.x, pos.z);
    let ground_pos = Vec3::new(pos.x, ground_y, pos.z);
    let normal = terrain.normal_at(pos.x, pos.z).normalize_or(Vec3::Y);
    let slope_rot = Quat::from_rotation_arc(Vec3::Y, normal);
    let core_pos = ground_pos + Vec3::Y * (spec.flash_radius * 0.42).max(0.35);

    // 1. Core white-hot flash sphere.
    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: spec.flash_life,
        },
        EffectAnim::Flash {
            start_scale: spec.flash_radius * 0.38,
            peak_scale: spec.flash_radius,
        },
        Transform::from_translation(core_pos).with_scale(Vec3::splat(spec.flash_radius * 0.38)),
        Mesh3d(assets.puff_ico.clone()),
        MeshMaterial3d(assets.fireball_ramp[0].clone()),
        NotShadowCaster,
    ));

    // 2. Warm bounce flash light over surrounding snow facets.
    if spec.light_intensity > 0.0 {
        commands.spawn((
            Effect {
                age: 0.0,
                lifetime: spec.light_life,
            },
            EffectAnim::FlashLight {
                peak_intensity: spec.light_intensity,
            },
            PointLight {
                color: Color::srgb(1.0, 0.68, 0.28),
                intensity: spec.light_intensity,
                range: spec.light_range,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(core_pos + Vec3::Y * 0.8),
        ));
    }

    // 3. Lingering charred ground scorch crater disc.
    if spec.scorch_radius > 0.0 {
        // Small vertical jitter prevents z-fighting on overlapping craters.
        let y_offset = 0.07 + rng.range(0.0, 0.04);
        let spin_y = Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU));
        commands.spawn((
            Effect {
                age: 0.0,
                lifetime: spec.scorch_life,
            },
            EffectAnim::Scorch {
                radius: spec.scorch_radius,
            },
            Transform::from_translation(ground_pos + normal * y_offset)
                .with_rotation(slope_rot * spin_y)
                .with_scale(Vec3::new(
                    spec.scorch_radius * 0.65,
                    1.0,
                    spec.scorch_radius * 0.65,
                )),
            Mesh3d(assets.scorch_disc.clone()),
            MeshMaterial3d(assets.scorch_ramp[0].clone()),
            NotShadowCaster,
        ));
    }

    // 4. Ground-hugging hot shockwave ring (+ outer snow condensation wave).
    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: spec.shockwave_life,
        },
        EffectAnim::Shockwave {
            start_radius: (spec.flash_radius * 0.35).max(0.4),
            end_radius: spec.shockwave_radius,
            thickness_y: 0.35,
            hot: true,
        },
        Transform::from_translation(ground_pos + normal * 0.22)
            .with_rotation(slope_rot)
            .with_scale(Vec3::new(0.4, 0.35, 0.4)),
        Mesh3d(assets.shockwave_ring.clone()),
        MeshMaterial3d(assets.shockwave_hot_ramp[0].clone()),
        NotShadowCaster,
    ));

    if spec.has_dust_ring {
        commands.spawn((
            Effect {
                age: -0.04,
                lifetime: spec.shockwave_life * 1.25,
            },
            EffectAnim::Shockwave {
                start_radius: spec.flash_radius * 0.45,
                end_radius: spec.shockwave_radius * 1.38,
                thickness_y: 0.52,
                hot: false,
            },
            Transform::from_translation(ground_pos + normal * 0.16)
                .with_rotation(slope_rot)
                .with_scale(Vec3::new(0.5, 0.52, 0.5)),
            Visibility::Hidden,
            Mesh3d(assets.shockwave_ring.clone()),
            MeshMaterial3d(assets.shockwave_dust_ramp[0].clone()),
            NotShadowCaster,
        ));
    }

    // 5. Snow/dirt ejecta plume cones for heavy indirect-fire strikes.
    for i in 0..spec.plume_count {
        let snow = i == 0;
        let radius = if snow {
            spec.plume_radius
        } else {
            spec.plume_radius * 0.62
        };
        let height = if snow {
            spec.plume_height
        } else {
            spec.plume_height * 0.78
        };
        let mat = if snow {
            assets.smoke_snow_ramp[0].clone()
        } else {
            assets.smoke_dark_ramp[0].clone()
        };
        commands.spawn((
            Effect {
                age: -(i as f32) * 0.04,
                lifetime: spec.plume_life * if snow { 1.0 } else { 1.15 },
            },
            EffectAnim::Plume {
                base_pos: ground_pos,
                start_radius: radius * 0.35,
                end_radius: radius,
                peak_height: height,
                snow,
            },
            Transform::from_translation(ground_pos)
                .with_rotation(Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU)))
                .with_scale(Vec3::new(radius * 0.35, 0.2, radius * 0.35)),
            if i == 0 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
            Mesh3d(assets.plume_cone.clone()),
            MeshMaterial3d(mat),
            NotShadowCaster,
        ));
    }

    // 6. Multi-lobe flat-shaded fireball cluster cooling from white-hot to soot.
    for i in 0..spec.fireball_count {
        let angle = (i as f32 / spec.fireball_count.max(1) as f32) * std::f32::consts::TAU
            + rng.range(-0.35, 0.35);
        let horiz = rng.range(0.25, 1.0) * spec.fireball_speed;
        let up = rng.range(0.45, 1.35) * spec.fireball_speed;
        let vel = Vec3::new(angle.cos() * horiz, up, angle.sin() * horiz);
        let offset = Vec3::new(angle.cos(), rng.range(0.0, 0.6), angle.sin())
            * (spec.fireball_scale * rng.range(0.1, 0.45));
        let start = spec.fireball_scale * rng.range(0.28, 0.48);
        let peak = spec.fireball_scale * rng.range(0.75, 1.25);
        let life = rng.range(spec.fireball_life.0, spec.fireball_life.1);
        let delay = rng.range(0.0, 0.09);

        commands.spawn((
            Effect {
                age: -delay,
                lifetime: life,
            },
            EffectAnim::Fireball {
                velocity: vel,
                drag: rng.range(2.6, 4.2),
                spin: Vec3::new(
                    rng.range(-2.4, 2.4),
                    rng.range(-2.4, 2.4),
                    rng.range(-2.4, 2.4),
                ),
                start_scale: start,
                peak_scale: peak,
            },
            Transform::from_translation(core_pos + offset)
                .with_rotation(Quat::from_euler(
                    EulerRot::XYZ,
                    rng.range(0.0, std::f32::consts::TAU),
                    rng.range(0.0, std::f32::consts::TAU),
                    0.0,
                ))
                .with_scale(Vec3::splat(start)),
            if delay > 0.0 {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
            Mesh3d(assets.puff_ico.clone()),
            MeshMaterial3d(assets.fireball_ramp[0].clone()),
            NotShadowCaster,
        ));
    }

    // 7. Billowing dark soot smoke column (upper artillery puffs flare outward).
    for i in 0..spec.smoke_dark_count {
        let frac = i as f32 / spec.smoke_dark_count.max(1) as f32;
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let is_cap = kind == ExplosionKind::ArtilleryImpact && frac > 0.55;
        let horiz = if is_cap {
            rng.range(1.6, 3.6)
        } else {
            rng.range(0.35, 1.9) * (spec.smoke_scale * 0.75)
        };
        let vy = spec.smoke_rise
            * if is_cap {
                rng.range(1.2, 1.65)
            } else {
                rng.range(0.65, 1.25)
            };
        let offset = Vec3::new(
            angle.cos() * rng.range(0.1, spec.flash_radius * 0.55),
            rng.range(0.25, spec.flash_radius * 0.8),
            angle.sin() * rng.range(0.1, spec.flash_radius * 0.55),
        );
        let start = spec.smoke_scale * rng.range(0.36, 0.58);
        let end = spec.smoke_scale
            * if is_cap {
                rng.range(1.45, 2.05)
            } else {
                rng.range(1.05, 1.65)
            };
        let delay = rng.range(0.05, 0.34);
        let life = rng.range(spec.smoke_life.0, spec.smoke_life.1);

        commands.spawn((
            Effect {
                age: -delay,
                lifetime: life,
            },
            EffectAnim::Smoke {
                velocity: Vec3::new(angle.cos() * horiz, vy, angle.sin() * horiz),
                buoyancy: rng.range(0.6, 1.3),
                drag: rng.range(1.0, 1.8),
                spin: Vec3::new(
                    rng.range(-0.9, 0.9),
                    rng.range(-0.9, 0.9),
                    rng.range(-0.9, 0.9),
                ),
                start_scale: start,
                end_scale: end,
                snow: false,
            },
            Transform::from_translation(core_pos + offset)
                .with_rotation(Quat::from_euler(
                    EulerRot::XYZ,
                    rng.range(0.0, std::f32::consts::TAU),
                    rng.range(0.0, std::f32::consts::TAU),
                    0.0,
                ))
                .with_scale(Vec3::splat(start)),
            Visibility::Hidden,
            Mesh3d(assets.puff_ico.clone()),
            MeshMaterial3d(assets.smoke_dark_ramp[0].clone()),
            NotShadowCaster,
        ));
    }

    // 8. Cool snow/dust mist billows around the base of the blast.
    for _ in 0..spec.smoke_snow_count {
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let horiz = rng.range(1.8, 4.8) * (spec.smoke_scale * 0.65);
        let offset = Vec3::new(
            angle.cos() * rng.range(0.2, spec.flash_radius * 0.7),
            rng.range(0.1, 0.65),
            angle.sin() * rng.range(0.2, spec.flash_radius * 0.7),
        );
        let start = spec.smoke_scale * rng.range(0.35, 0.55);
        let end = spec.smoke_scale * rng.range(0.95, 1.45);
        let delay = rng.range(0.0, 0.16);
        let life = rng.range(spec.smoke_life.0 * 0.7, spec.smoke_life.1 * 0.85);

        commands.spawn((
            Effect {
                age: -delay,
                lifetime: life,
            },
            EffectAnim::Smoke {
                velocity: Vec3::new(
                    angle.cos() * horiz,
                    rng.range(0.8, 2.2),
                    angle.sin() * horiz,
                ),
                buoyancy: rng.range(0.15, 0.45),
                drag: rng.range(1.9, 2.8),
                spin: Vec3::new(
                    rng.range(-1.1, 1.1),
                    rng.range(-1.1, 1.1),
                    rng.range(-1.1, 1.1),
                ),
                start_scale: start,
                end_scale: end,
                snow: true,
            },
            Transform::from_translation(ground_pos + offset)
                .with_rotation(Quat::from_euler(
                    EulerRot::XYZ,
                    rng.range(0.0, std::f32::consts::TAU),
                    rng.range(0.0, std::f32::consts::TAU),
                    0.0,
                ))
                .with_scale(Vec3::splat(start)),
            if delay > 0.0 {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            },
            Mesh3d(assets.puff_ico.clone()),
            MeshMaterial3d(assets.smoke_snow_ramp[0].clone()),
            NotShadowCaster,
        ));
    }

    // 9. Tumbling ballistic debris shards (rock/soil and Finland snow chunks).
    let total_debris = spec.debris_dark_count + spec.debris_snow_count;
    for i in 0..total_debris {
        let is_snow = i >= spec.debris_dark_count;
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let horiz = rng.range(0.28, 1.0) * spec.debris_speed * 0.65;
        let up = rng.range(0.55, 1.15) * spec.debris_speed;
        let scale = Vec3::new(
            spec.debris_scale * rng.range(0.65, 1.4),
            spec.debris_scale * rng.range(0.5, 1.1),
            spec.debris_scale * rng.range(0.65, 1.4),
        );
        let life = rng.range(0.55, 1.15)
            * match kind {
                ExplosionKind::SmallHit => 0.72,
                ExplosionKind::UnitDestroyed => 0.95,
                ExplosionKind::MortarImpact => 1.18,
                ExplosionKind::ArtilleryImpact => 1.42,
            };

        commands.spawn((
            Effect {
                age: 0.0,
                lifetime: life,
            },
            EffectAnim::Debris {
                velocity: Vec3::new(angle.cos() * horiz, up, angle.sin() * horiz),
                spin: Vec3::new(
                    rng.range(-10.0, 10.0),
                    rng.range(-10.0, 10.0),
                    rng.range(-10.0, 10.0),
                ),
                ground_y: ground_y + scale.y * 0.5,
                bounced: false,
                base_scale: scale,
            },
            Transform::from_translation(core_pos)
                .with_rotation(Quat::from_euler(
                    EulerRot::XYZ,
                    rng.range(0.0, std::f32::consts::TAU),
                    rng.range(0.0, std::f32::consts::TAU),
                    0.0,
                ))
                .with_scale(scale),
            Mesh3d(assets.shard_ico.clone()),
            MeshMaterial3d(if is_snow {
                assets.debris_snow.clone()
            } else {
                assets.debris_dark.clone()
            }),
        ));
    }

    // 10. Velocity-aligned hot sparks and embers.
    for _ in 0..spec.spark_count {
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let horiz = rng.range(0.4, 1.0) * spec.spark_speed * 0.78;
        let up = rng.range(0.35, 1.1) * spec.spark_speed * 0.75;
        let vel = Vec3::new(angle.cos() * horiz, up, angle.sin() * horiz);
        let len = spec.spark_length * rng.range(0.65, 1.35);
        let width = match kind {
            ExplosionKind::ArtilleryImpact => 0.11,
            ExplosionKind::MortarImpact => 0.09,
            _ => 0.07,
        };
        let life = rng.range(0.28, 0.62)
            * match kind {
                ExplosionKind::SmallHit => 0.78,
                ExplosionKind::UnitDestroyed => 1.0,
                ExplosionKind::MortarImpact => 1.25,
                ExplosionKind::ArtilleryImpact => 1.5,
            };
        let dir = vel.normalize_or(Vec3::Y);

        commands.spawn((
            Effect {
                age: 0.0,
                lifetime: life,
            },
            EffectAnim::Spark {
                velocity: vel,
                ground_y: ground_y + 0.05,
                length: len,
                width,
            },
            Transform::from_translation(core_pos)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, dir))
                .with_scale(Vec3::new(width, width, len)),
            Mesh3d(assets.unit_cuboid.clone()),
            MeshMaterial3d(assets.spark_hot.clone()),
            NotShadowCaster,
        ));
    }
}

/// Spawn a brief directional muzzle flash and propellant puff when a unit fires.
pub fn spawn_muzzle_flash(
    commands: &mut Commands,
    assets: &EffectAssets,
    from: Vec3,
    to: Vec3,
    heavy: bool,
) {
    let dir = (to - from).normalize_or(Vec3::X);
    let muzzle_pos = from + dir * 1.15 + Vec3::Y * 0.5;
    let flash_scale = if heavy { 0.85 } else { 0.38 };

    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: if heavy { 0.16 } else { 0.09 },
        },
        EffectAnim::Flash {
            start_scale: flash_scale * 0.5,
            peak_scale: flash_scale,
        },
        Transform::from_translation(muzzle_pos).with_scale(Vec3::splat(flash_scale * 0.5)),
        Mesh3d(assets.puff_ico.clone()),
        MeshMaterial3d(assets.fireball_ramp[0].clone()),
        NotShadowCaster,
    ));

    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: if heavy { 0.85 } else { 0.36 },
        },
        EffectAnim::Smoke {
            velocity: dir * if heavy { 4.2 } else { 2.2 } + Vec3::Y * if heavy { 1.6 } else { 0.7 },
            buoyancy: 0.8,
            drag: 2.8,
            spin: Vec3::new(0.6, 0.8, -0.4),
            start_scale: if heavy { 0.45 } else { 0.2 },
            end_scale: if heavy { 1.45 } else { 0.55 },
            snow: true,
        },
        Transform::from_translation(muzzle_pos).with_scale(Vec3::splat(if heavy {
            0.45
        } else {
            0.2
        })),
        Mesh3d(assets.puff_ico.clone()),
        MeshMaterial3d(assets.smoke_snow_ramp[0].clone()),
        NotShadowCaster,
    ));
}

/// Spawn a brief tapering shot tracer line from `a` to `b`.
pub fn spawn_tracer(
    commands: &mut Commands,
    assets: &EffectAssets,
    a: Vec3,
    b: Vec3,
    material: Handle<StandardMaterial>,
) {
    let mid = (a + b) * 0.5 + Vec3::Y * 0.5;
    let dir = (b - a).normalize_or(Vec3::Z);
    let len = a.distance(b).max(0.1);
    let base_scale = Vec3::new(0.09, 0.09, len);
    commands.spawn((
        Effect {
            age: 0.0,
            lifetime: 0.16,
        },
        EffectAnim::Tracer { base_scale },
        Transform::from_translation(mid)
            .with_rotation(Quat::from_rotation_arc(Vec3::Z, dir))
            .with_scale(base_scale),
        Mesh3d(assets.unit_cuboid.clone()),
        MeshMaterial3d(material),
        NotShadowCaster,
    ));
}

/// Advance all active combat effects using `Time<Virtual>` so animations
/// run smoothly every rendered frame, freeze when paused, and scale with
/// simulation speed.
#[allow(clippy::type_complexity)]
pub fn update_effects(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<EffectAssets>,
    mut effects: Query<(
        Entity,
        &mut Effect,
        &mut EffectAnim,
        &mut Transform,
        Option<&mut Visibility>,
        Option<&mut MeshMaterial3d<StandardMaterial>>,
        Option<&mut PointLight>,
    )>,
) {
    let dt = time.delta_secs().min(0.1);
    if dt <= 0.0 {
        return;
    }

    for (ent, mut effect, mut anim, mut transform, visibility, material, light) in
        effects.iter_mut()
    {
        let prev_age = effect.age;
        effect.age += dt;
        if effect.age < 0.0 {
            continue;
        }
        if prev_age < 0.0
            && let Some(mut vis) = visibility
        {
            *vis = Visibility::Inherited;
        }
        if effect.age >= effect.lifetime {
            commands.entity(ent).despawn();
            continue;
        }

        let t = (effect.age / effect.lifetime).clamp(0.0, 1.0);
        let ease = ease_out_cubic(t);

        match *anim {
            EffectAnim::Flash {
                start_scale,
                peak_scale,
            } => {
                // Fast expansion to peak, slight contraction at end.
                let s = if t < 0.45 {
                    let k = ease_out_cubic(t / 0.45);
                    start_scale + (peak_scale - start_scale) * k
                } else {
                    let k = (t - 0.45) / 0.55;
                    peak_scale * (1.0 - 0.35 * k)
                };
                transform.scale = Vec3::splat(s.max(0.01));
                if let Some(mut mat) = material {
                    let max_idx = assets.fireball_ramp.len().min(3);
                    swap_material(&mut mat, &assets.fireball_ramp[ramp_index(t, max_idx)]);
                }
            }
            EffectAnim::Fireball {
                ref mut velocity,
                drag,
                spin,
                start_scale,
                peak_scale,
            } => {
                *velocity *= (-drag * dt).exp();
                velocity.y += 1.4 * dt;
                transform.translation += *velocity * dt;
                transform.rotate(Quat::from_euler(
                    EulerRot::XYZ,
                    spin.x * dt,
                    spin.y * dt,
                    spin.z * dt,
                ));
                let s = if t < 0.35 {
                    start_scale + (peak_scale - start_scale) * ease_out_cubic(t / 0.35)
                } else {
                    let k = (t - 0.35) / 0.65;
                    peak_scale * (1.0 - 0.55 * k * k)
                };
                transform.scale = Vec3::splat(s.max(0.01));
                if let Some(mut mat) = material {
                    let idx = ramp_index(t, assets.fireball_ramp.len());
                    swap_material(&mut mat, &assets.fireball_ramp[idx]);
                }
            }
            EffectAnim::Smoke {
                ref mut velocity,
                buoyancy,
                drag,
                spin,
                start_scale,
                end_scale,
                snow,
            } => {
                *velocity *= (-drag * dt).exp();
                velocity.y += buoyancy * dt;
                transform.translation += *velocity * dt;
                transform.rotate(Quat::from_euler(
                    EulerRot::XYZ,
                    spin.x * dt,
                    spin.y * dt,
                    spin.z * dt,
                ));
                // Taper gently in the last 20% so puffs dissolve seamlessly.
                let tail = if t > 0.8 {
                    1.0 - ((t - 0.8) / 0.2) * 0.28
                } else {
                    1.0
                };
                let s = (start_scale + (end_scale - start_scale) * ease) * tail;
                transform.scale = Vec3::splat(s.max(0.01));
                if let Some(mut mat) = material {
                    let ramp = if snow {
                        &assets.smoke_snow_ramp
                    } else {
                        &assets.smoke_dark_ramp
                    };
                    swap_material(&mut mat, &ramp[ramp_index(t, ramp.len())]);
                }
            }
            EffectAnim::Shockwave {
                start_radius,
                end_radius,
                thickness_y,
                hot,
            } => {
                let r = start_radius + (end_radius - start_radius) * ease;
                let y = thickness_y * (1.0 - 0.65 * t);
                transform.scale = Vec3::new(r, y.max(0.05), r);
                if let Some(mut mat) = material {
                    let ramp = if hot {
                        &assets.shockwave_hot_ramp
                    } else {
                        &assets.shockwave_dust_ramp
                    };
                    swap_material(&mut mat, &ramp[ramp_index(t, ramp.len())]);
                }
            }
            EffectAnim::Plume {
                base_pos,
                start_radius,
                end_radius,
                peak_height,
                snow,
            } => {
                let h = if t < 0.35 {
                    peak_height * ease_out_cubic(t / 0.35)
                } else {
                    peak_height * (1.0 - 0.25 * ((t - 0.35) / 0.65))
                };
                let r = start_radius + (end_radius - start_radius) * ease;
                transform.translation = base_pos + Vec3::Y * (h * 0.5);
                transform.scale = Vec3::new(r, h.max(0.05), r);
                if let Some(mut mat) = material {
                    let ramp = if snow {
                        &assets.smoke_snow_ramp
                    } else {
                        &assets.smoke_dark_ramp
                    };
                    swap_material(&mut mat, &ramp[ramp_index(t, ramp.len())]);
                }
            }
            EffectAnim::Scorch { radius } => {
                let grow = (t / 0.06).min(1.0);
                let r = radius * (0.65 + 0.35 * ease_out_cubic(grow));
                transform.scale = Vec3::new(r, 1.0, r);
                if let Some(mut mat) = material {
                    swap_material(
                        &mut mat,
                        &assets.scorch_ramp[ramp_index(t, assets.scorch_ramp.len())],
                    );
                }
            }
            EffectAnim::Debris {
                ref mut velocity,
                spin,
                ground_y,
                ref mut bounced,
                base_scale,
            } => {
                velocity.y -= GRAVITY * dt;
                transform.translation += *velocity * dt;
                if transform.translation.y < ground_y {
                    transform.translation.y = ground_y;
                    if !*bounced && velocity.y < -1.5 {
                        *bounced = true;
                        velocity.y = -velocity.y * 0.28;
                        velocity.x *= 0.48;
                        velocity.z *= 0.48;
                    } else {
                        *velocity = Vec3::ZERO;
                    }
                }
                if velocity.length_squared() > 0.04 {
                    transform.rotate(Quat::from_euler(
                        EulerRot::XYZ,
                        spin.x * dt,
                        spin.y * dt,
                        spin.z * dt,
                    ));
                }
                let shrink = if t > 0.72 {
                    1.0 - (t - 0.72) / 0.28
                } else {
                    1.0
                };
                transform.scale = (base_scale * shrink).max(Vec3::splat(0.01));
            }
            EffectAnim::Spark {
                ref mut velocity,
                ground_y,
                length,
                width,
            } => {
                velocity.y -= GRAVITY * 0.65 * dt;
                *velocity *= (-1.8 * dt).exp();
                transform.translation += *velocity * dt;
                if transform.translation.y < ground_y {
                    transform.translation.y = ground_y;
                    velocity.y = velocity.y.abs() * 0.35;
                    velocity.x *= 0.6;
                    velocity.z *= 0.6;
                }
                let speed = velocity.length();
                if speed > 0.1 {
                    let dir = *velocity / speed;
                    transform.rotation = Quat::from_rotation_arc(Vec3::Z, dir);
                }
                let fade = (1.0 - t).max(0.0);
                transform.scale = Vec3::new(
                    (width * fade).max(0.01),
                    (width * fade).max(0.01),
                    (length * (0.4 + 0.6 * fade)).max(0.05),
                );
                if t > 0.38
                    && let Some(mut mat) = material
                {
                    swap_material(&mut mat, &assets.spark_ember);
                }
            }
            EffectAnim::FlashLight { peak_intensity } => {
                if let Some(mut pl) = light {
                    let inv = 1.0 - t;
                    pl.intensity = peak_intensity * inv * inv * inv;
                }
            }
            EffectAnim::Tracer { base_scale } => {
                let taper = (1.0 - t * t).max(0.05);
                transform.scale =
                    Vec3::new(base_scale.x * taper, base_scale.y * taper, base_scale.z);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::terrain::TerrainConfig;

    fn test_assets() -> EffectAssets {
        EffectAssets {
            unit_cuboid: Handle::default(),
            puff_ico: Handle::default(),
            shard_ico: Handle::default(),
            shockwave_ring: Handle::default(),
            plume_cone: Handle::default(),
            scorch_disc: Handle::default(),
            fireball_ramp: vec![Handle::default(); 7],
            smoke_dark_ramp: vec![Handle::default(); 6],
            smoke_snow_ramp: vec![Handle::default(); 5],
            shockwave_hot_ramp: vec![Handle::default(); 5],
            shockwave_dust_ramp: vec![Handle::default(); 5],
            scorch_ramp: vec![Handle::default(); 5],
            debris_dark: Handle::default(),
            debris_snow: Handle::default(),
            spark_hot: Handle::default(),
            spark_ember: Handle::default(),
            tracer_infantry: Handle::default(),
            tracer_mortar: Handle::default(),
            tracer_artillery: Handle::default(),
            tracer_enemy: Handle::default(),
        }
    }

    #[test]
    fn ramp_index_clamps_to_valid_range() {
        assert_eq!(ramp_index(-0.5, 6), 0);
        assert_eq!(ramp_index(0.0, 6), 0);
        assert_eq!(ramp_index(0.5, 6), 3);
        assert_eq!(ramp_index(1.0, 6), 5);
        assert_eq!(ramp_index(2.0, 6), 5);
        assert_eq!(ramp_index(0.7, 1), 0);
        assert_eq!(ramp_index(0.7, 0), 0);
    }

    #[test]
    fn ease_out_cubic_is_bounded_and_monotonic() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        let a = ease_out_cubic(0.25);
        let b = ease_out_cubic(0.5);
        let c = ease_out_cubic(0.75);
        assert!(a < b && b < c);
        assert!(a > 0.25);
    }

    #[test]
    fn explosion_spawns_layered_effects_scaled_by_kind() {
        let mut world = World::new();
        let terrain = TerrainData::generate(&TerrainConfig::default());
        world.insert_resource(terrain);
        world.insert_resource(test_assets());

        let count_for = |world: &mut World, kind: ExplosionKind| -> usize {
            let system = move |mut commands: Commands,
                               assets: Res<EffectAssets>,
                               terrain: Res<TerrainData>| {
                spawn_explosion(&mut commands, &assets, &terrain, Vec3::ZERO, kind);
            };
            let mut schedule = Schedule::default();
            schedule.add_systems(system);
            schedule.run(world);

            let mut q = world.query::<(Entity, &Effect)>();
            let ents: Vec<Entity> = q.iter(world).map(|(e, _)| e).collect();
            let count = ents.len();
            for e in ents {
                world.despawn(e);
            }
            count
        };

        let small = count_for(&mut world, ExplosionKind::SmallHit);
        let destroyed = count_for(&mut world, ExplosionKind::UnitDestroyed);
        let mortar = count_for(&mut world, ExplosionKind::MortarImpact);
        let artillery = count_for(&mut world, ExplosionKind::ArtilleryImpact);

        assert!(small > 5);
        assert!(destroyed > small);
        assert!(mortar > destroyed);
        assert!(artillery > mortar);
    }

    #[test]
    fn update_effects_freezes_when_paused_and_despawns_when_expired() {
        let mut world = World::new();
        let terrain = TerrainData::generate(&TerrainConfig::default());
        world.insert_resource(terrain);
        world.insert_resource(test_assets());
        world.insert_resource(Time::<()>::default());

        let mut spawn_sched = Schedule::default();
        spawn_sched.add_systems(
            |mut commands: Commands, assets: Res<EffectAssets>, terrain: Res<TerrainData>| {
                spawn_explosion(
                    &mut commands,
                    &assets,
                    &terrain,
                    Vec3::ZERO,
                    ExplosionKind::MortarImpact,
                );
            },
        );
        spawn_sched.run(&mut world);

        let initial_count = world.query::<&Effect>().iter(&world).count();
        assert!(initial_count > 20);

        let mut update_sched = Schedule::default();
        update_sched.add_systems(update_effects);

        // Zero delta (paused): nothing ages or despawns.
        update_sched.run(&mut world);
        assert_eq!(world.query::<&Effect>().iter(&world).count(), initial_count);
        assert!(world.query::<&Effect>().iter(&world).all(|e| e.age <= 0.0));

        // Advance past the longest mortar effect lifetime (scorch = 7.0s).
        for _ in 0..100 {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(90));
            update_sched.run(&mut world);
        }
        assert_eq!(world.query::<&Effect>().iter(&world).count(), 0);
    }

    #[test]
    fn effect_meshes_build_flat_shaded_without_nans() {
        let meshes = [
            flat_shaded(Sphere::new(1.0).mesh().ico(1).unwrap()),
            flat_shaded(Sphere::new(1.0).mesh().ico(0).unwrap()),
            flat_shaded(
                Torus::new(0.84, 1.0)
                    .mesh()
                    .major_resolution(18)
                    .minor_resolution(4)
                    .build(),
            ),
            flat_shaded(
                ConicalFrustum {
                    radius_top: 1.15,
                    radius_bottom: 0.36,
                    height: 1.0,
                }
                .mesh()
                .resolution(7)
                .build(),
            ),
            flat_shaded(Cylinder::new(1.0, 0.04).mesh().resolution(10).build()),
        ];

        for mesh in meshes {
            let positions = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            let normals = mesh
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .unwrap()
                .as_float3()
                .unwrap();
            assert_eq!(positions.len(), normals.len());
            assert!(!positions.is_empty());
            for p in positions {
                assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite());
            }
            for n in normals {
                assert!(n[0].is_finite() && n[1].is_finite() && n[2].is_finite());
            }
        }
    }
}
