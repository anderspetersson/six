//! Comms overlay (GDD §5): link lines connect friendly squads and HQ
//! with quality-colored `Gizmos` lines and pulse spheres, EW jammers
//! show their jam-radius ring, and the selected unit shows a flat cyan
//! backing plus pulsing selection and destination rings. Floating unit
//! health bars and the selection backing reuse pooled entities and
//! cached `OverlayAssets` handles so zero GPU assets or entities churn
//! per frame.

use bevy::prelude::*;

use super::camera::CameraRig;
use super::enemy::{Enemy, JAM_RADIUS, can_engage_enemy};
use super::player::PlayerState;
use super::research::ResearchState;
use super::terrain::TerrainData;
use super::theme::HpBand;
use super::world::{HQNode, Squad};

/// Shared meshes and materials for pooled overlay quads/bars.
#[derive(Resource)]
pub struct OverlayAssets {
    pub unit_cuboid: Handle<Mesh>,
    pub unit_plane: Handle<Mesh>,
    pub hp_bg: Handle<StandardMaterial>,
    pub hp_green: Handle<StandardMaterial>,
    pub hp_amber: Handle<StandardMaterial>,
    pub hp_red: Handle<StandardMaterial>,
    pub selection_bg: Handle<StandardMaterial>,
}

/// Persistent entities reused each frame for health bars and the selection
/// backing quad, avoiding per-frame spawn/despawn churn.
#[derive(Resource, Default)]
pub struct OverlayPool {
    selection_bg: Option<Entity>,
    health_bars: Vec<(Entity, Entity)>,
}

pub fn build_overlay_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let emissive = |mats: &mut Assets<StandardMaterial>, color: Color| {
        mats.add(StandardMaterial {
            base_color: color,
            emissive: color.into(),
            perceptual_roughness: 0.3,
            ..default()
        })
    };
    commands.insert_resource(OverlayAssets {
        unit_cuboid: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        unit_plane: meshes.add(Plane3d::default()),
        hp_bg: materials.add(StandardMaterial {
            base_color: Color::srgb(0.06, 0.08, 0.12),
            perceptual_roughness: 0.7,
            ..default()
        }),
        hp_green: emissive(&mut materials, Color::srgb(0.20, 0.83, 0.60)),
        hp_amber: emissive(&mut materials, Color::srgb(0.98, 0.75, 0.14)),
        hp_red: emissive(&mut materials, Color::srgb(0.97, 0.44, 0.44)),
        selection_bg: materials.add(StandardMaterial {
            base_color: Color::srgba(0.22, 0.74, 0.97, 0.24),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkQuality {
    Good,
    Degraded,
}

/// Quality of an available link, or `None` when it is out of range or jammed.
pub fn link_quality(distance: f32, link_range: f32, jammed: bool) -> Option<LinkQuality> {
    if jammed || link_range <= 0.0 || distance > link_range {
        return None;
    }
    Some(if distance < link_range * 0.6 {
        LinkQuality::Good
    } else {
        LinkQuality::Degraded
    })
}

fn color_for(q: LinkQuality) -> Color {
    match q {
        // Palette aligned with the modern tactical HUD (theme.rs).
        LinkQuality::Good => Color::srgb(0.20, 0.83, 0.60),
        LinkQuality::Degraded => Color::srgb(0.98, 0.75, 0.14),
    }
}

fn terrain_ring(
    gizmos: &mut Gizmos,
    terrain: &TerrainData,
    center: Vec3,
    radius: f32,
    color: Color,
    lift: f32,
) {
    const SEGMENTS: usize = 36;
    let mut prev = Vec3::ZERO;
    for i in 0..=SEGMENTS {
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let x = center.x + a.cos() * radius;
        let z = center.z + a.sin() * radius;
        let pt = Vec3::new(x, terrain.surface_y(x, z) + lift, z);
        if i > 0 {
            gizmos.line(prev, pt, color);
        }
        prev = pt;
    }
}

/// 0..=1 pulse value for gizmo animations, shared by the comms and
/// SIGINT overlays.
pub fn pulse(time: &Time) -> f32 {
    (time.elapsed_secs() * 4.0).sin() * 0.5 + 0.5
}

/// Segmented ground-following arc from `a` to `b`, lifted above the
/// terrain and bulging by `arc_factor * distance` (clamped to
/// `[1.2, arc_max]`). A pulsing sphere marks the midpoint. Shared by
/// comms links and SIGINT fan lines.
#[allow(clippy::too_many_arguments)]
pub fn draw_arc(
    gizmos: &mut Gizmos,
    terrain: &TerrainData,
    a: Vec3,
    b: Vec3,
    color: Color,
    segments: usize,
    arc_factor: f32,
    arc_max: f32,
    pulse: f32,
) {
    let lift = 0.55;
    let arc_height = (a.distance(b) * arc_factor).clamp(1.2, arc_max);
    let mut prev = Vec3::ZERO;
    let mut mid_pt = Vec3::ZERO;
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let p = a.lerp(b, t);
        let arc = 4.0 * t * (1.0 - t) * arc_height;
        let y = p.y.max(terrain.surface_y(p.x, p.z) + lift) + arc;
        let pt = Vec3::new(p.x, y, p.z);
        if i > 0 {
            gizmos.line(prev, pt, color);
        }
        if i == segments / 2 {
            mid_pt = pt;
        }
        prev = pt;
    }
    gizmos.sphere(Isometry3d::from_translation(mid_pt), 0.35 + 0.1 * pulse, color);
}

fn draw_link(
    gizmos: &mut Gizmos,
    terrain: &TerrainData,
    a: Vec3,
    b: Vec3,
    quality: LinkQuality,
    pulse: f32,
) {
    draw_arc(gizmos, terrain, a, b, color_for(quality), 10, 0.12, 4.5, pulse);
}

/// Draw the selected unit's current attack target as a ground-following
/// line and a pulsing ring around the enemy.
fn draw_engagement(
    gizmos: &mut Gizmos,
    terrain: &TerrainData,
    from: Vec3,
    target: Vec3,
    pulse: f32,
) {
    const SEGMENTS: usize = 18;
    let color = Color::srgb(1.0, 0.43, 0.16);
    let mut previous = Vec3::ZERO;
    for i in 0..=SEGMENTS {
        let t = i as f32 / SEGMENTS as f32;
        let point = from.lerp(target, t);
        let point = Vec3::new(point.x, terrain.surface_y(point.x, point.z) + 0.58, point.z);
        if i > 0 {
            gizmos.line(previous, point, color);
        }
        previous = point;
    }
    terrain_ring(gizmos, terrain, target, 2.1 + 0.25 * pulse, color, 0.64);
}

/// Mark the far end of a selected unit's comms link. HQ nodes use a
/// diamond and squads use a circle, so the link target is identifiable
/// without relying on color alone.
fn draw_link_target(
    gizmos: &mut Gizmos,
    terrain: &TerrainData,
    position: Vec3,
    is_hq: bool,
    color: Color,
) {
    const SEGMENTS: usize = 8;
    let center = Vec3::new(
        position.x,
        terrain.surface_y(position.x, position.z) + 0.72,
        position.z,
    );
    let radius = 0.52;
    let mut previous = Vec3::ZERO;
    for i in 0..=SEGMENTS {
        let angle = if is_hq {
            std::f32::consts::FRAC_PI_4 + i as f32 * std::f32::consts::FRAC_PI_2
        } else {
            i as f32 * std::f32::consts::TAU / SEGMENTS as f32
        };
        let point = center + Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius);
        if i > 0 {
            gizmos.line(previous, point, color);
        }
        previous = point;
    }
}

type PooledOverlayQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut MeshMaterial3d<StandardMaterial>,
    ),
    (Without<Squad>, Without<Enemy>, Without<HQNode>),
>;

#[allow(clippy::too_many_arguments)]
fn sync_health_bar(
    commands: &mut Commands,
    assets: &OverlayAssets,
    pool: &mut OverlayPool,
    bars: &mut PooledOverlayQuery,
    index: usize,
    pos: Vec3,
    yaw: f32,
    hp: i32,
    max_hp: i32,
    good: bool,
) {
    let frac = (hp as f32 / max_hp.max(1) as f32).clamp(0.0, 1.0);
    let y = pos.y + 2.55;
    let rot = Quat::from_rotation_y(yaw);
    let right = rot * Vec3::X;
    let bg_tf = Transform::from_xyz(pos.x, y, pos.z)
        .with_rotation(rot)
        .with_scale(Vec3::new(2.5, 0.18, 0.24));
    let fill_offset = right * (-1.2 + 1.2 * frac);
    let fill_tf = Transform::from_translation(Vec3::new(pos.x, y + 0.02, pos.z) + fill_offset)
        .with_rotation(rot)
        .with_scale(Vec3::new(2.4 * frac, 0.18, 0.26));
    // Enemies are always red; friendly bars follow the shared HpBand
    // thresholds.
    let fill_mat = if !good || matches!(HpBand::from_frac(frac), HpBand::Depleted | HpBand::Critical) {
        assets.hp_red.clone()
    } else if HpBand::from_frac(frac) == HpBand::Damaged {
        assets.hp_amber.clone()
    } else {
        assets.hp_green.clone()
    };

    if let Some(&(bg_ent, fill_ent)) = pool.health_bars.get(index) {
        if let Ok((mut tf, mut vis, _)) = bars.get_mut(bg_ent) {
            *tf = bg_tf;
            *vis = Visibility::Visible;
        }
        if let Ok((mut tf, mut vis, mut mat)) = bars.get_mut(fill_ent) {
            *tf = fill_tf;
            *vis = if frac > 0.0 {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
            mat.0 = fill_mat;
        }
    } else {
        let bg_ent = commands
            .spawn((
                bg_tf,
                Visibility::Visible,
                Mesh3d(assets.unit_cuboid.clone()),
                MeshMaterial3d(assets.hp_bg.clone()),
            ))
            .id();
        let fill_ent = commands
            .spawn((
                fill_tf,
                if frac > 0.0 {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                },
                Mesh3d(assets.unit_cuboid.clone()),
                MeshMaterial3d(fill_mat),
            ))
            .id();
        pool.health_bars.push((bg_ent, fill_ent));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_comms_overlay(
    mut commands: Commands,
    mut gizmos: Gizmos,
    time: Res<Time>,
    player: Res<PlayerState>,
    research: Res<ResearchState>,
    rig: Res<CameraRig>,
    terrain: Res<TerrainData>,
    assets: Res<OverlayAssets>,
    mut pool: ResMut<OverlayPool>,
    mut pooled: PooledOverlayQuery,
    tactical: Res<super::tactical::TacticalState>,
) {
    let pulse = pulse(&time);
    let link_range = tactical.link_range;

    let mut bar_idx = 0usize;
    let mut selected_bg_tf: Option<Transform> = None;
    for snap in &tactical.squads {
        sync_health_bar(
            &mut commands,
            &assets,
            &mut pool,
            &mut pooled,
            bar_idx,
            snap.position,
            rig.yaw,
            snap.hp,
            snap.max_hp,
            true,
        );
        bar_idx += 1;

        if player.selected == Some(snap.entity) {
            let icon_rot = Quat::from_rotation_y(rig.yaw)
                * Quat::from_rotation_x(
                    std::f32::consts::FRAC_PI_2 - super::camera::ISOMETRIC_PITCH_RAD,
                );
            selected_bg_tf = Some(
                Transform::from_translation(snap.position)
                    .with_rotation(icon_rot)
                    .with_scale(snap.kind.icon_scale() * 1.16),
            );
            let ring_radius = snap.kind.icon_scale().x * 0.56 * (1.0 + 0.05 * pulse);
            terrain_ring(
                &mut gizmos,
                &terrain,
                snap.position,
                ring_radius,
                Color::srgb(0.22, 0.74, 0.97),
                0.22,
            );
            terrain_ring(
                &mut gizmos,
                &terrain,
                snap.position,
                tactical.optical_range,
                Color::srgba(0.18, 0.78, 0.96, 0.82),
                0.30,
            );
            if let Some(dest) = snap.destination {
                terrain_ring(
                    &mut gizmos,
                    &terrain,
                    dest,
                    0.85 + 0.2 * pulse,
                    Color::srgb(0.35, 0.9, 0.95),
                    0.26,
                );
            }
        }
    }

    // Draw only the selected squad's links. This makes every visible line
    // read as a connection from that unit; target shapes distinguish HQs
    // (diamonds) from other squads (circles).
    if let Some(selected) = player.selected
        && let Some(selected_snap) = tactical.squads.iter().find(|snap| snap.entity == selected)
    {
        let a = selected_snap.position;
        for &b in &tactical.hq_positions {
            if let Some(q) = link_quality(a.distance(b), link_range, tactical.link_jammed(a, b)) {
                draw_link(&mut gizmos, &terrain, a, b, q, pulse);
                draw_link_target(&mut gizmos, &terrain, b, true, color_for(q));
            }
        }
        for snap in &tactical.squads {
            if snap.entity == selected {
                continue;
            }
            let b = snap.position;
            if let Some(q) = link_quality(a.distance(b), link_range, tactical.link_jammed(a, b)) {
                draw_link(&mut gizmos, &terrain, a, b, q, pulse);
                draw_link_target(&mut gizmos, &terrain, b, false, color_for(q));
            }
        }

        if let Some(squad) = tactical
            .squads
            .iter()
            .find(|squad| squad.entity == selected)
        {
            let other_sensors = tactical.other_sensor_positions(selected, squad.position);
            let attack_range = squad.kind.attack_range(&research);
            let target = tactical
                .enemies
                .iter()
                .filter(|enemy| {
                    can_engage_enemy(
                        squad.kind,
                        squad.position,
                        enemy.position,
                        attack_range,
                        tactical.sensor_contact_range,
                        &other_sensors,
                        tactical.link_range,
                    )
                    .is_some()
                })
                .min_by(|a, b| {
                    squad
                        .position
                        .distance(a.position)
                        .total_cmp(&squad.position.distance(b.position))
                });
            if let Some(target) = target {
                draw_engagement(
                    &mut gizmos,
                    &terrain,
                    squad.position,
                    target.position,
                    pulse,
                );
            }
        }
    }

    for snap in &tactical.enemies {
        if !tactical.is_sensed(snap.position) {
            continue;
        }
        sync_health_bar(
            &mut commands,
            &assets,
            &mut pool,
            &mut pooled,
            bar_idx,
            snap.position,
            rig.yaw,
            snap.hp,
            snap.max_hp,
            false,
        );
        bar_idx += 1;

        if snap.ew {
            terrain_ring(
                &mut gizmos,
                &terrain,
                snap.position,
                JAM_RADIUS * (1.0 + 0.05 * pulse),
                Color::srgb(0.65, 0.16, 0.18),
                0.28,
            );
        }
    }

    // Hide any surplus pooled health bars from previous frames.
    for &(bg_ent, fill_ent) in pool.health_bars.iter().skip(bar_idx) {
        if let Ok((_, mut vis, _)) = pooled.get_mut(bg_ent) {
            *vis = Visibility::Hidden;
        }
        if let Ok((_, mut vis, _)) = pooled.get_mut(fill_ent) {
            *vis = Visibility::Hidden;
        }
    }

    // Sync the single pooled selection backing quad.
    match (pool.selection_bg, selected_bg_tf) {
        (Some(ent), Some(tf)) => {
            if let Ok((mut t, mut vis, _)) = pooled.get_mut(ent) {
                *t = tf;
                *vis = Visibility::Visible;
            }
        }
        (Some(ent), None) => {
            if let Ok((_, mut vis, _)) = pooled.get_mut(ent) {
                *vis = Visibility::Hidden;
            }
        }
        (None, Some(tf)) => {
            let ent = commands
                .spawn((
                    tf,
                    Visibility::Visible,
                    Mesh3d(assets.unit_plane.clone()),
                    MeshMaterial3d(assets.selection_bg.clone()),
                ))
                .id();
            pool.selection_bg = Some(ent);
        }
        (None, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hp_band_thresholds() {
        assert_eq!(HpBand::from_frac(0.0), HpBand::Depleted);
        assert_eq!(HpBand::from_frac(0.34), HpBand::Critical);
        assert_eq!(HpBand::from_frac(0.35), HpBand::Damaged);
        assert_eq!(HpBand::from_frac(0.69), HpBand::Damaged);
        assert_eq!(HpBand::from_frac(0.7), HpBand::Healthy);
        assert_eq!(HpBand::from_frac(1.0), HpBand::Healthy);
    }

    #[test]
    fn quality_thresholds() {
        assert_eq!(link_quality(5.0, 18.0, false), Some(LinkQuality::Good));
        assert!(matches!(
            link_quality(15.0, 18.0, false),
            Some(LinkQuality::Degraded)
        ));
        assert_eq!(link_quality(20.0, 18.0, false), None);
        assert_eq!(link_quality(5.0, 18.0, true), None);
        assert_eq!(link_quality(0.0, 0.0, false), None);
    }
}
