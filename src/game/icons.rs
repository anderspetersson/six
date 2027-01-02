//! NATO APP-6(E) Version 2 map symbols (issues #12, #13, #14).
//!
//! Every 2D unit/HQ symbol on the map is generated from its official
//! 20-digit APP-6(E) Version 2 SIDC using the native Rust `milsymbol`
//! crate with `Standard::App6EVersion2`, then rasterized to an RGBA
//! texture via `resvg` on a shared unit `Plane3d` (normal +Y, lying in
//! the XZ plane). Icons ride the terrain via `GroundAnchored` and stay
//! north-up (unrotated) so NATO frames, echelon dots/bars, and HQ
//! staffs remain legible.
//!
//! Non-military map decorations (trees, hedgerows) were removed so that
//! all 2D map objects are authentic APP-6(E) symbols; the streamed
//! Esri World Topo Map tiles supply real terrain features underneath.

use super::world::UnitKind;
use bevy::asset::RenderAssetUsages;
use bevy::material::AlphaMode;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use milsymbol::options::TextField;
use milsymbol::{Renderer, Standard};
use resvg::{tiny_skia, usvg};

/// Rasterized symbol texture edge in pixels.
const ICON_SIZE: u32 = 128;

/// Relative symbol size passed to `milsymbol` (pixel units before fit).
const SYMBOL_SIZE: f64 = 64.0;

/// Padding in pixels kept around the fitted symbol inside the texture.
const ICON_PADDING: f32 = 6.0;

/// APP-6(E) Version 2 (`16`) SIDCs — Symbol Set `10` (Land Unit).
///
/// Format: VV AA SS T H EE FFFFFF M1 M2
/// - `16`: APP-6(E) Version 2
/// - `03` / `06`: Friend / Hostile
/// - `10`: Land Unit
/// - `0`: Present
/// - `0` / `2`: None / Headquarters
/// - `12` / `13` / `14` / `16`: Squad / Section / Platoon / Battalion
pub const SIDC_INFANTRY: &str = "16031000121211020000";
pub const SIDC_MORTAR: &str = "16031000131308000000";
pub const SIDC_ARTILLERY: &str = "16031000141303000000";
pub const SIDC_HQ: &str = "16031002161110000000";
pub const SIDC_ENEMY: &str = "16061000121211000000";
pub const SIDC_ENEMY_EW: &str = "16061000121505000000";

/// One APP-6(E) symbol: its 3D material, plus an egui texture for
/// friendly units shown in roster/procurement cards. Hostile and HQ
/// symbols are material-only (`icon: None`).
#[derive(Debug, Clone)]
pub struct Symbol {
    pub material: Handle<StandardMaterial>,
    pub icon: Option<Handle<Image>>,
}

impl Symbol {
    /// The egui texture for this symbol; panics for material-only symbols.
    pub fn icon_handle(&self) -> Handle<Image> {
        self.icon.clone().expect("this symbol carries an egui icon")
    }
}

/// All APP-6(E) icon handles, built once at startup.
#[derive(Resource)]
pub struct IconSet {
    /// Unit `Plane3d` (1 x 1, +Y normal); scale it per icon.
    pub plane: Handle<Mesh>,
    /// Friendly mechanized infantry squads, indexed by `id - 1`.
    pub infantry: [Symbol; 3],
    /// Friendly mortar section.
    pub mortar: Symbol,
    /// Friendly field artillery platoon.
    pub artillery: Symbol,
    /// Hostile infantry unit.
    pub enemy: Symbol,
    /// Hostile electromagnetic warfare (jammer) unit.
    pub enemy_ew: Symbol,
    /// Friendly Signal Battalion HQ.
    pub hq: Symbol,
}

impl IconSet {
    /// The symbol for a friendly unit (`id` is 1-based). The single
    /// modulo-indexing point shared by `unit_for` and `unit_icon`.
    pub fn symbol_for(&self, kind: UnitKind, id: u32) -> &Symbol {
        match kind {
            UnitKind::Infantry => {
                &self.infantry[(id.saturating_sub(1) as usize) % self.infantry.len()]
            }
            UnitKind::Mortar => &self.mortar,
            UnitKind::Artillery => &self.artillery,
        }
    }

    /// The APP-6(E) material for a friendly unit (`id` is 1-based).
    pub fn unit_for(&self, kind: UnitKind, id: u32) -> Handle<StandardMaterial> {
        self.symbol_for(kind, id).material.clone()
    }

    /// APP-6(E) image matching the material used for a deployed unit.
    pub fn unit_icon(&self, kind: UnitKind, id: u32) -> Handle<Image> {
        self.symbol_for(kind, id).icon_handle()
    }
}

/// Render an APP-6(E) Version 2 SIDC to SVG with an optional unique
/// designation label (e.g. `"1"`, `"2"`, `"3"`).
pub fn render_app6e_svg(sidc: &str, designation: Option<&str>) -> String {
    let renderer = Renderer::builder()
        .standard(Standard::App6EVersion2)
        .build();
    let mut builder = renderer
        .symbol(sidc)
        .strict()
        .size(SYMBOL_SIZE)
        .outline_width(2.0);
    if let Some(label) = designation {
        builder = builder.text(TextField::UniqueDesignation, label);
    }
    builder
        .render()
        .unwrap_or_else(|e| panic!("failed to render APP-6E SIDC {sidc}: {e}"))
        .to_svg()
}

/// Rasterize an SVG string into an un-premultiplied RGBA buffer of size
/// `ICON_SIZE x ICON_SIZE`, preserving aspect ratio and centering the
/// symbol inside the canvas.
fn rasterize_svg(svg: &str, font_resolver: &usvg::FontdbResolver) -> Vec<u8> {
    let opt = usvg::Options::default();
    let resolvers = usvg::Resolvers {
        font: font_resolver,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_data(svg.as_bytes(), &opt, &resolvers)
        .unwrap_or_else(|e| panic!("failed to parse APP-6E SVG: {e}"));

    let size = tree.size();
    let target = ICON_SIZE as f32;
    let available = target - 2.0 * ICON_PADDING;
    let scale = (available / size.width().max(1.0)).min(available / size.height().max(1.0));
    let tx = (target - size.width() * scale) * 0.5;
    let ty = (target - size.height() * scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);

    let mut pixmap =
        tiny_skia::Pixmap::new(ICON_SIZE, ICON_SIZE).expect("ICON_SIZE must be non-zero");
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // `tiny_skia` outputs premultiplied RGBA; convert to straight RGBA
    // for Bevy's `Rgba8UnormSrgb` alpha blending.
    let mut data = pixmap.take();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let inv = 255.0 / f32::from(a);
            px[0] = (f32::from(px[0]) * inv).round().min(255.0) as u8;
            px[1] = (f32::from(px[1]) * inv).round().min(255.0) as u8;
            px[2] = (f32::from(px[2]) * inv).round().min(255.0) as u8;
        }
    }
    data
}

fn rgba_to_material(
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    data: Vec<u8>,
) -> (Handle<StandardMaterial>, Handle<Image>) {
    let image = Image::new(
        Extent3d {
            width: ICON_SIZE,
            height: ICON_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    let image = images.add(image);
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(image.clone()),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    (material, image)
}

fn app6e_material(
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    font_resolver: &usvg::FontdbResolver,
    sidc: &str,
    designation: Option<&str>,
) -> (Handle<StandardMaterial>, Handle<Image>) {
    let svg = render_app6e_svg(sidc, designation);
    let data = rasterize_svg(&svg, font_resolver);
    rgba_to_material(images, materials, data)
}

fn build_symbol(
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    font_resolver: &usvg::FontdbResolver,
    sidc: &str,
    designation: Option<&str>,
    with_icon: bool,
) -> Symbol {
    let (material, icon) = app6e_material(images, materials, font_resolver, sidc, designation);
    Symbol {
        material,
        icon: with_icon.then_some(icon),
    }
}

/// Build the [`IconSet`] once, at startup, before any spawn system
/// runs (see the `.chain()` in `GamePlugin`). Friendly units get an
/// egui icon; hostile/HQ symbols are material-only.
pub fn build_icon_set(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let font_resolver = usvg::FontdbResolver::system();
    let plane = meshes.add(Plane3d::default());
    let infantry: [Symbol; 3] = std::array::from_fn(|i| {
        build_symbol(
            &mut images,
            &mut materials,
            &font_resolver,
            SIDC_INFANTRY,
            Some(["1", "2", "3"][i]),
            true,
        )
    });
    let mortar = build_symbol(&mut images, &mut materials, &font_resolver, SIDC_MORTAR, None, true);
    let artillery = build_symbol(
        &mut images,
        &mut materials,
        &font_resolver,
        SIDC_ARTILLERY,
        None,
        true,
    );
    let enemy = build_symbol(&mut images, &mut materials, &font_resolver, SIDC_ENEMY, None, false);
    let enemy_ew = build_symbol(
        &mut images,
        &mut materials,
        &font_resolver,
        SIDC_ENEMY_EW,
        None,
        false,
    );
    let hq = build_symbol(&mut images, &mut materials, &font_resolver, SIDC_HQ, None, false);
    commands.insert_resource(IconSet {
        plane,
        infantry,
        mortar,
        artillery,
        enemy,
        enemy_ew,
        hq,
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
    fn all_app6e_sidcs_are_valid_and_rasterize() {
        let font_resolver = usvg::FontdbResolver::system();
        for (sidc, label) in [
            (SIDC_INFANTRY, Some("1")),
            (SIDC_MORTAR, None),
            (SIDC_ARTILLERY, None),
            (SIDC_HQ, None),
            (SIDC_ENEMY, None),
            (SIDC_ENEMY_EW, None),
        ] {
            let renderer = Renderer::builder()
                .standard(Standard::App6EVersion2)
                .build();
            let mut builder = renderer.symbol(sidc).strict().size(SYMBOL_SIZE);
            if let Some(l) = label {
                builder = builder.text(TextField::UniqueDesignation, l);
            }
            let sym = builder.render().expect("SIDC must render in strict mode");
            assert!(
                sym.sidc_validity().is_valid(),
                "SIDC {sidc} must be valid APP-6(E) v2: {:?}",
                sym.sidc_validity()
            );
            let data = rasterize_svg(&sym.to_svg(), &font_resolver);
            let (opaque, transparent) = opaque_and_transparent(&data);
            assert!(opaque, "symbol {sidc} should have opaque pixels");
            assert!(transparent, "symbol {sidc} should have transparent padding");
            assert_eq!(data[3], 0, "top-left corner must be transparent for {sidc}");
        }
    }

    #[test]
    fn unit_and_enemy_symbols_are_distinct() {
        let font_resolver = usvg::FontdbResolver::system();
        let inf = rasterize_svg(&render_app6e_svg(SIDC_INFANTRY, None), &font_resolver);
        let mrt = rasterize_svg(&render_app6e_svg(SIDC_MORTAR, None), &font_resolver);
        let art = rasterize_svg(&render_app6e_svg(SIDC_ARTILLERY, None), &font_resolver);
        let ene = rasterize_svg(&render_app6e_svg(SIDC_ENEMY, None), &font_resolver);
        let ew = rasterize_svg(&render_app6e_svg(SIDC_ENEMY_EW, None), &font_resolver);
        let hq = rasterize_svg(&render_app6e_svg(SIDC_HQ, None), &font_resolver);
        let all = [inf, mrt, art, ene, ew, hq];
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert_ne!(
                    all[i], all[j],
                    "symbols {i} and {j} must be visually distinct"
                );
            }
        }
    }
}
