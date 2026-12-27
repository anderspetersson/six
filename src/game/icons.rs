//! Flat map-symbol icons (issue #12): units and decorations are icons,
//! not 3D models. Each icon is a procedurally drawn RGBA texture on a
//! shared unit `Plane3d` (normal +Y, lying in the XZ plane), so an icon
//! rides the terrain via `GroundAnchored` and turns with the unit's
//! heading via its `Transform` Y-rotation, exactly like the old
//! counters did. No external assets: the textures are generated at
//! startup into an [`IconSet`] resource, once, and reused by every
//! spawn (initial, waves, restarts).
//!
//! Orientation: `Plane3d` UVs run `u` along +X and `v` along +Z, and
//! texture row 0 is sampled at `v = 0`, i.e. the -Z (forward) edge.
//! So in the generated buffer, row 0 is the forward edge and the last
//! row is the rear; the squad's chevron is drawn at the top of the
//! buffer to point forward. All other symbols are symmetric.

use super::world::SQUAD_STARTS;
use bevy::asset::RenderAssetUsages;
use bevy::material::AlphaMode;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Icon texture edge in pixels.
const ICON_SIZE: u32 = 64;

/// All icon handles, built once at startup.
#[derive(Resource)]
pub struct IconSet {
    /// Unit `Plane3d` (1 x 1, +Y normal); scale it per icon.
    pub plane: Handle<Mesh>,
    /// One per squad, indexed by `squad_id - 1`.
    pub squad: [Handle<StandardMaterial>; 3],
    /// Plain hostile unit.
    pub enemy: Handle<StandardMaterial>,
    /// EW (jammer) hostile unit.
    pub enemy_ew: Handle<StandardMaterial>,
    /// HQ (NATO star-in-circle symbol).
    pub hq: Handle<StandardMaterial>,
    /// Tree decoration.
    pub tree: Handle<StandardMaterial>,
    /// Hedgerow decoration (long axis along U / local +X).
    pub hedgerow: Handle<StandardMaterial>,
}

impl IconSet {
    /// The icon for squad `id` (1-based, as in `SQUAD_STARTS`).
    pub fn squad_for(&self, id: u32) -> Handle<StandardMaterial> {
        self.squad[(id.saturating_sub(1) as usize) % self.squad.len()].clone()
    }
}

/// A 64x64 RGBA buffer, row-major, row 0 = forward (-Z) edge.
struct Canvas {
    data: Vec<u8>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            data: vec![0; (ICON_SIZE * ICON_SIZE * 4) as usize],
        }
    }

    fn set(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= ICON_SIZE as i32 || y >= ICON_SIZE as i32 {
            return;
        }
        let s = color.to_srgba();
        let i = ((y as usize * ICON_SIZE as usize) + x as usize) * 4;
        self.data[i] = (s.red.clamp(0.0, 1.0) * 255.0) as u8;
        self.data[i + 1] = (s.green.clamp(0.0, 1.0) * 255.0) as u8;
        self.data[i + 2] = (s.blue.clamp(0.0, 1.0) * 255.0) as u8;
        self.data[i + 3] = (s.alpha.clamp(0.0, 1.0) * 255.0) as u8;
    }

    /// Filled disc centred at (cx, cy).
    fn disc(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
        let x0 = (cx - r).floor() as i32;
        let x1 = (cx + r).ceil() as i32;
        let y0 = (cy - r).floor() as i32;
        let y1 = (cy + r).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= r {
                    self.set(x, y, color);
                }
            }
        }
    }

    /// Ring (annulus) centred at (cx, cy), outer radius `r`, band `thickness`.
    fn ring(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, color: Color) {
        let x0 = (cx - r).floor() as i32;
        let x1 = (cx + r).ceil() as i32;
        let y0 = (cy - r).floor() as i32;
        let y1 = (cy + r).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                if d <= r && d >= r - thickness {
                    self.set(x, y, color);
                }
            }
        }
    }

    /// Filled diamond with horizontal radius `rx` and vertical radius `ry`.
    fn diamond(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, color: Color) {
        let x0 = (cx - rx).floor() as i32;
        let x1 = (cx + rx).ceil() as i32;
        let y0 = (cy - ry).floor() as i32;
        let y1 = (cy + ry).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if (x as f32 + 0.5 - cx).abs() / rx + (y as f32 + 0.5 - cy).abs() / ry <= 1.0 {
                    self.set(x, y, color);
                }
            }
        }
    }

    /// Filled axis-aligned rectangle, inclusive bounds.
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, color);
            }
        }
    }

    /// Thick segment from (x0, y0) to (x1, y1), stamped as discs.
    fn segment(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: Color) {
        let steps = ((x1 - x0).hypot(y1 - y0) * 2.0).ceil() as i32;
        for i in 0..=steps.max(1) {
            let t = i as f32 / steps.max(1) as f32;
            self.disc(
                x0 + (x1 - x0) * t,
                y0 + (y1 - y0) * t,
                thickness * 0.5,
                color,
            );
        }
    }

    /// Arc segment centred at (cx, cy), from `start_deg` to `end_deg`
    /// (canvas coords: y grows downward, so negative angles are "up").
    #[allow(clippy::too_many_arguments)]
    fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        thickness: f32,
        color: Color,
        start_deg: f32,
        end_deg: f32,
    ) {
        let steps = ((end_deg - start_deg).abs() / 4.0).ceil() as i32;
        for i in 0..=steps.max(1) {
            let a =
                (start_deg + (end_deg - start_deg) * i as f32 / steps.max(1) as f32).to_radians();
            self.disc(cx + r * a.cos(), cy + r * a.sin(), thickness * 0.5, color);
        }
    }

    fn into_image(self) -> Image {
        Image::new(
            Extent3d {
                width: ICON_SIZE,
                height: ICON_SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        )
    }
}

/// Cream used for frames, X marks and chevrons.
const CREAM: Color = Color::srgb(0.92, 0.90, 0.82);

/// Square frame (outer `outer`, inner `inner`) with a filled inner field.
fn framed_square(field: Color, frame: Color) -> Canvas {
    let mut c = Canvas::new();
    c.rect(6, 6, 57, 57, frame);
    c.rect(11, 11, 52, 52, field);
    c
}

/// Friendly squad icon: framed square in the squad's olive tint, a
/// cream diamond, and a forward chevron at the top (forward) edge.
fn squad_icon(color: Color) -> Canvas {
    let mut c = framed_square(color, CREAM);
    c.diamond(32.0, 36.0, 13.0, 13.0, CREAM);
    c.disc(32.0, 36.0, 4.0, color);
    // Chevron pointing forward (top of the buffer = -Z edge).
    c.segment(32.0, 14.0, 21.0, 25.0, 4.0, Color::srgb(0.25, 0.28, 0.20));
    c.segment(32.0, 14.0, 43.0, 25.0, 4.0, Color::srgb(0.25, 0.28, 0.20));
    c
}

/// Hostile icon: framed square with a white X (hostile symbol).
fn enemy_icon(field: Color, frame: Color, x_color: Color) -> Canvas {
    let mut c = framed_square(field, frame);
    c.segment(15.0, 15.0, 49.0, 49.0, 6.0, x_color);
    c.segment(49.0, 15.0, 15.0, 49.0, 6.0, x_color);
    c.disc(32.0, 32.0, 5.0, x_color);
    c
}

/// EW hostile icon: maroon square, lavender X, and signal arcs on
/// the forward (top) side, marking the jammer.
fn enemy_ew_icon() -> Canvas {
    let mut c = enemy_icon(
        Color::srgb(0.30, 0.16, 0.28),
        Color::srgb(0.42, 0.25, 0.38),
        Color::srgb(0.85, 0.70, 0.95),
    );
    c.arc(
        32.0,
        32.0,
        23.0,
        3.0,
        Color::srgb(0.85, 0.70, 0.95),
        -150.0,
        -30.0,
    );
    c.arc(
        32.0,
        32.0,
        27.0,
        3.0,
        Color::srgb(0.85, 0.70, 0.95),
        -150.0,
        -30.0,
    );
    c
}

/// HQ icon: NATO star-in-circle (blue ring, cream disc, blue star).
fn hq_icon() -> Canvas {
    let mut c = Canvas::new();
    let blue = Color::srgb(0.30, 0.50, 0.80);
    c.ring(32.0, 32.0, 27.0, 5.0, blue);
    c.disc(32.0, 32.0, 22.0, CREAM);
    for k in 0..5 {
        let a = (-90.0 + k as f32 * 72.0).to_radians();
        c.segment(
            32.0,
            32.0,
            32.0 + 16.0 * a.cos(),
            32.0 + 16.0 * a.sin(),
            4.5,
            blue,
        );
    }
    c.disc(32.0, 32.0, 5.0, blue);
    c
}

/// Tree icon: green canopy disc with a lighter core and a trunk dot.
fn tree_icon() -> Canvas {
    let mut c = Canvas::new();
    c.ring(32.0, 32.0, 24.0, 2.0, Color::srgb(0.22, 0.36, 0.20));
    c.disc(32.0, 32.0, 22.0, Color::srgb(0.32, 0.48, 0.30));
    c.disc(32.0, 32.0, 11.0, Color::srgb(0.45, 0.62, 0.38));
    c.disc(32.0, 32.0, 4.0, Color::srgb(0.45, 0.35, 0.25));
    c
}

/// Hedgerow icon: a dashed green strip along U (local +X), so
/// stretching the plane stretches the strip; rotate Y by 90° for
/// north-south hedgerows.
fn hedgerow_icon() -> Canvas {
    let mut c = Canvas::new();
    let dark = Color::srgb(0.35, 0.50, 0.32);
    let light = Color::srgb(0.48, 0.62, 0.40);
    let mut x: f32 = 4.0;
    let mut i = 0;
    while x < 56.0 {
        let end = (x + 11.0).min(60.0);
        c.segment(
            x,
            32.0,
            end,
            32.0,
            9.0,
            if i % 2 == 0 { dark } else { light },
        );
        x = end + 5.0;
        i += 1;
    }
    c
}

fn icon_material(
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    canvas: Canvas,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(images.add(canvas.into_image())),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        ..default()
    })
}

/// Build the [`IconSet`] once, at startup, before any spawn system
/// runs (see the `.chain()` in `GamePlugin`).
#[allow(clippy::too_many_arguments)]
pub fn build_icon_set(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let plane = meshes.add(Plane3d::default());
    let squad: [Handle<StandardMaterial>; 3] = std::array::from_fn(|i| {
        icon_material(&mut images, &mut materials, squad_icon(SQUAD_STARTS[i].3))
    });
    commands.insert_resource(IconSet {
        plane,
        squad,
        enemy: icon_material(
            &mut images,
            &mut materials,
            enemy_icon(
                Color::srgb(0.45, 0.22, 0.20),
                Color::srgb(0.65, 0.35, 0.32),
                CREAM,
            ),
        ),
        enemy_ew: icon_material(&mut images, &mut materials, enemy_ew_icon()),
        hq: icon_material(&mut images, &mut materials, hq_icon()),
        tree: icon_material(&mut images, &mut materials, tree_icon()),
        hedgerow: icon_material(&mut images, &mut materials, hedgerow_icon()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque_and_transparent(data: &[u8]) -> (bool, bool) {
        let mut opaque = false;
        let mut transparent = false;
        for px in data.as_chunks::<4>().0 {
            if px[3] > 200 {
                opaque = true;
            }
            if px[3] == 0 {
                transparent = true;
            }
        }
        (opaque, transparent)
    }

    #[test]
    fn icons_have_opaque_pixels_and_transparent_corners() {
        let icons = [
            squad_icon(Color::srgb(0.42, 0.48, 0.32)),
            enemy_icon(
                Color::srgb(0.45, 0.22, 0.20),
                Color::srgb(0.65, 0.35, 0.32),
                CREAM,
            ),
            enemy_ew_icon(),
            hq_icon(),
            tree_icon(),
            hedgerow_icon(),
        ];
        for canvas in icons {
            let (opaque, transparent) = opaque_and_transparent(&canvas.data);
            assert!(opaque, "icon should have opaque pixels");
            assert!(transparent, "icon should have transparent pixels");
            // Corners are always transparent (symbols are centred).
            assert_eq!(canvas.data[3], 0, "top-left corner must be transparent");
        }
    }

    #[test]
    fn squad_icons_differ_per_squad() {
        let a = squad_icon(SQUAD_STARTS[0].3);
        let b = squad_icon(SQUAD_STARTS[1].3);
        assert_ne!(a.data, b.data);
    }

    #[test]
    fn ew_icon_is_distinct_from_plain_enemy() {
        let plain = enemy_icon(
            Color::srgb(0.45, 0.22, 0.20),
            Color::srgb(0.65, 0.35, 0.32),
            CREAM,
        );
        assert_ne!(plain.data, enemy_ew_icon().data);
    }

    #[test]
    fn squad_chevron_sits_on_the_forward_edge() {
        // Row 0 is the forward (-Z) edge; the chevron tip is drawn
        // near the top centre, so those pixels must be opaque while
        // the matching rear row stays clear of the chevron.
        let c = squad_icon(Color::srgb(0.42, 0.48, 0.32));
        let px = |x: usize, y: usize| ((y * ICON_SIZE as usize) + x) * 4;
        assert!(c.data[px(31, 14) + 3] > 200, "chevron tip near top centre");
        // A chevron leg pixel (dark) vs the matching rear pixel
        // (field olive): the chevron only exists on the forward side.
        assert!(c.data[px(26, 20)] < 90, "chevron leg is dark");
        assert!(c.data[px(26, 44)] > 90, "rear side shows only the field");
    }
}
