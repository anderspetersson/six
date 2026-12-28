//! Comms overlay (GDD §5): link lines connect friendly squads and HQ
//! with quality-colored `Gizmos` lines and pulse spheres, EW jammers
//! show their jam-radius ring, and the selected unit shows a flat cyan
//! backing plus pulsing selection and destination rings. Floating unit
//! health bars and the selection backing reuse pooled entities and
//! cached `OverlayAssets` handles so zero GPU assets or entities churn
//! per frame.

use bevy::prelude::*;

use super::enemy::{Enemy, JAM_RADIUS};
use super::player::PlayerState;
use super::research::ResearchState;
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
    OutOfRange,
    Jammed,
}

/// Link quality from distance vs link range, plus jamming.
pub fn link_quality(distance: f32, link_range: f32, jammed: bool) -> LinkQuality {
    if jammed {
        return LinkQuality::Jammed;
    }
    if distance > link_range {
        return LinkQuality::OutOfRange;
    }
    if distance < link_range * 0.6 {
        LinkQuality::Good
    } else {
        LinkQuality::Degraded
    }
}

fn color_for(q: LinkQuality) -> Color {
    match q {
        // Palette aligned with the modern tactical HUD (theme.rs).
        LinkQuality::Good => Color::srgb(0.20, 0.83, 0.60),
        LinkQuality::Degraded => Color::srgb(0.98, 0.75, 0.14),
        LinkQuality::OutOfRange => Color::srgb(0.39, 0.45, 0.55),
        LinkQuality::Jammed => Color::srgb(0.75, 0.14, 0.18),
    }
}

fn flat_ring_isometry(pos: Vec3) -> Isometry3d {
    Isometry3d::new(pos, Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
}

fn draw_link(gizmos: &mut Gizmos, a: Vec3, b: Vec3, quality: LinkQuality, pulse: f32) {
    let color = color_for(quality);
    let lift = Vec3::Y * 0.25;
    let start = a + lift;
    let end = b + lift;
    let mid = (start + end) * 0.5;
    gizmos.line(start, end, color);
    let node_radius = if quality == LinkQuality::OutOfRange {
        0.22 + 0.06 * pulse
    } else {
        0.35 + 0.1 * pulse
    };
    gizmos.sphere(Isometry3d::from_translation(mid + Vec3::Y * 0.3), node_radius, color);
}

#[allow(clippy::too_many_arguments)]
fn sync_health_bar(
    commands: &mut Commands,
    assets: &OverlayAssets,
    pool: &mut OverlayPool,
    bars: &mut Query<
        (&mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>),
        (Without<Squad>, Without<Enemy>, Without<HQNode>),
    >,
    index: usize,
    pos: Vec3,
    hp: i32,
    max_hp: i32,
    good: bool,
) {
    let frac = (hp as f32 / max_hp.max(1) as f32).clamp(0.0, 1.0);
    let y = pos.y + 1.9;
    let bg_tf = Transform::from_xyz(pos.x, y, pos.z).with_scale(Vec3::new(2.5, 0.10, 0.34));
    let fill_tf = Transform::from_xyz(pos.x - 1.2 + 1.2 * frac, y + 0.02, pos.z)
        .with_scale(Vec3::new(2.4 * frac, 0.10, 0.24));
    let fill_mat = if !good || frac < 0.35 {
        assets.hp_red.clone()
    } else if frac < 0.7 {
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

#[allow(clippy::too_many_arguments)]
pub fn update_comms_overlay(
    mut commands: Commands,
    mut gizmos: Gizmos,
    time: Res<Time>,
    player: Res<PlayerState>,
    assets: Res<OverlayAssets>,
    mut pool: ResMut<OverlayPool>,
    mut pooled: Query<
        (&mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>),
        (Without<Squad>, Without<Enemy>, Without<HQNode>),
    >,
    squads: Query<(Entity, &Squad, &Transform)>,
    enemies: Query<(&Enemy, &Transform)>,
    hqs: Query<(&HQNode, &Transform)>,
    research: Res<ResearchState>,
) {
    let pulse = (time.elapsed_secs() * 4.0).sin() * 0.5 + 0.5;
    let link_range = research.link_range();
    let jammer_positions: Vec<Vec3> = enemies
        .iter()
        .filter(|(e, _)| e.hp > 0 && e.ew)
        .map(|(_, t)| t.translation)
        .collect();
    let jammed_at = |p: Vec3| {
        jammer_positions
            .iter()
            .any(|jp| p.distance(*jp) <= JAM_RADIUS)
    };

    let mut bar_idx = 0usize;
    let mut selected_bg_tf: Option<Transform> = None;
    let mut squad_positions: Vec<(Entity, Vec3)> = Vec::new();
    for (ent, squad, transform) in squads.iter() {
        if squad.hp <= 0 {
            continue;
        }
        squad_positions.push((ent, transform.translation));
        sync_health_bar(
            &mut commands,
            &assets,
            &mut pool,
            &mut pooled,
            bar_idx,
            transform.translation,
            squad.hp,
            squad.max_hp,
            true,
        );
        bar_idx += 1;

        if player.selected == Some(ent) {
            selected_bg_tf = Some(
                Transform::from_translation(transform.translation - Vec3::Y * 0.02)
                    .with_scale(squad.kind.icon_scale() * 1.14),
            );
            let ring_radius = squad.kind.icon_scale().x * 0.62 * (1.0 + 0.05 * pulse);
            gizmos.circle(
                flat_ring_isometry(transform.translation + Vec3::Y * 0.04),
                ring_radius,
                Color::srgb(0.22, 0.74, 0.97),
            );
            if let Some(dest) = squad.destination {
                // `dest` already carries the terrain height (see player::handle_input).
                gizmos.circle(
                    flat_ring_isometry(dest + Vec3::Y * 0.2),
                    0.8 + 0.2 * pulse,
                    Color::srgb(0.35, 0.9, 0.95),
                );
            }
        }
    }

    // Links: HQ <-> squads and squad <-> squad, colored by quality.
    let mut endpoints: Vec<Vec3> = Vec::new();
    for (_, t) in hqs.iter() {
        endpoints.push(t.translation);
    }
    let hq_count = endpoints.len();
    for (_, p) in &squad_positions {
        endpoints.push(*p);
    }
    for i in 0..endpoints.len() {
        for j in (i + 1)..endpoints.len() {
            if i < hq_count && j < hq_count {
                continue;
            } // no HQ-HQ links
            let a = endpoints[i];
            let b = endpoints[j];
            let q = link_quality(
                a.distance(b),
                link_range,
                jammed_at((a + b) * 0.5) || jammed_at(a) || jammed_at(b),
            );
            draw_link(&mut gizmos, a, b, q, pulse);
        }
    }

    for (enemy, transform) in enemies.iter() {
        if enemy.hp <= 0 {
            continue;
        }
        sync_health_bar(
            &mut commands,
            &assets,
            &mut pool,
            &mut pooled,
            bar_idx,
            transform.translation,
            enemy.hp,
            enemy.max_hp,
            false,
        );
        bar_idx += 1;

        if enemy.ew {
            gizmos.circle(
                flat_ring_isometry(transform.translation + Vec3::Y * 0.15),
                JAM_RADIUS * (1.0 + 0.05 * pulse),
                Color::srgb(0.55, 0.12, 0.14),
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
    fn quality_thresholds() {
        assert!(matches!(link_quality(5.0, 18.0, false), LinkQuality::Good));
        assert!(matches!(
            link_quality(15.0, 18.0, false),
            LinkQuality::Degraded
        ));
        assert!(matches!(
            link_quality(20.0, 18.0, false),
            LinkQuality::OutOfRange
        ));
        assert!(matches!(link_quality(5.0, 18.0, true), LinkQuality::Jammed));
    }
}
