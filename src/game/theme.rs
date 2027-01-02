//! Modern tactical C2 UI theme and reusable egui widgets (issue #15).
//!
//! Palette: deep frosted charcoal-slate glass over the real topographic map,
//! hairline slate dividers, crisp typography hierarchy, and semantic accents:
//! - Cyan (`ACCENT_CYAN`): NATO / selection / active controls
//! - Green (`ACCENT_GREEN`): healthy / linked / owned / victory
//! - Amber (`ACCENT_AMBER`): research funds / waves / front line / caution
//! - Red (`ACCENT_RED`): hostile / EW jamming / lost / critical HP / defeat
//! - Purple (`ACCENT_PURPLE`): SIGINT / EW sensors

use bevy_egui::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Pos2, Rect,
    RichText, Sense, Shadow, Stroke, StrokeKind, TextStyle, Vec2,
};

use super::sigint::EmitterReport;

/// Properly premultiply unmultiplied sRGBA channels into a `Color32`.
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let a16 = a as u16;
    Color32::from_rgba_premultiplied(
        ((r as u16 * a16 + 127) / 255) as u8,
        ((g as u16 * a16 + 127) / 255) as u8,
        ((b as u16 * a16 + 127) / 255) as u8,
        a,
    )
}

// --- Surfaces ---
pub const BG_BAR: Color32 = rgba(9, 13, 20, 240);
pub const BG_PANEL: Color32 = rgba(11, 16, 24, 232);
pub const BG_CARD: Color32 = rgba(18, 25, 36, 235);
pub const BG_CARD_HOVER: Color32 = rgba(24, 34, 48, 245);
pub const BG_CARD_SELECTED: Color32 = rgba(14, 38, 52, 245);
pub const BG_MODAL: Color32 = rgba(10, 15, 23, 248);
pub const BG_SCRIM: Color32 = rgba(3, 6, 12, 160);
pub const BG_TRACK: Color32 = Color32::from_rgb(28, 37, 50);
pub const BG_KEYCAP: Color32 = Color32::from_rgb(24, 33, 46);

// --- Borders ---
pub const BORDER_SUBTLE: Color32 = rgba(148, 163, 184, 36);
pub const BORDER_STRONG: Color32 = rgba(148, 163, 184, 72);

// --- Typography ---
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(232, 238, 246);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(156, 170, 190);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139);

// --- Semantic accents ---
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(56, 189, 248);
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(251, 191, 36);
pub const ACCENT_ORANGE: Color32 = Color32::from_rgb(251, 146, 60);
pub const ACCENT_RED: Color32 = Color32::from_rgb(248, 113, 113);
pub const ACCENT_PURPLE: Color32 = Color32::from_rgb(192, 132, 252);
pub const ACCENT_MAGENTA: Color32 = Color32::from_rgb(232, 121, 249);

/// Returns `c` with its alpha replaced by `alpha` (properly premultiplied).
pub const fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    rgba(c.r(), c.g(), c.b(), alpha)
}

/// Apply the Six tactical dark-glass theme to an egui context.
/// Guarded via egui temp data so style mutation only runs once.
pub fn apply_theme(ctx: &egui::Context) {
    let tag = egui::Id::new("six_theme_applied_v1");
    let already_applied = ctx.data(|d| d.get_temp::<bool>(tag).unwrap_or(false));
    if already_applied {
        return;
    }

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        // Typography hierarchy using egui's bundled fonts.
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(16.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(12.5, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(12.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(11.0, FontFamily::Monospace),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(10.0, FontFamily::Proportional),
        );

        // Spacing and rhythm.
        style.spacing.item_spacing = Vec2::new(6.0, 5.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.indent = 12.0;
        style.spacing.scroll.bar_width = 5.0;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.floating = true;

        // Visuals & surface hierarchy.
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(TEXT_PRIMARY);
        visuals.panel_fill = BG_PANEL;
        visuals.window_fill = BG_MODAL;
        visuals.extreme_bg_color = BG_TRACK;
        visuals.faint_bg_color = rgba(148, 163, 184, 14);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
        visuals.window_shadow = modal_shadow();
        visuals.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
        visuals.selection.bg_fill = with_alpha(ACCENT_CYAN, 48);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT_CYAN);
        visuals.hyperlink_color = ACCENT_CYAN;
        visuals.warn_fg_color = ACCENT_AMBER;
        visuals.error_fg_color = ACCENT_RED;

        // Non-interactive chrome.
        visuals.widgets.noninteractive.bg_fill = BG_PANEL;
        visuals.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

        // Inactive buttons / controls.
        visuals.widgets.inactive.bg_fill = BG_CARD;
        visuals.widgets.inactive.weak_bg_fill = rgba(24, 34, 48, 210);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
        visuals.widgets.inactive.expansion = 0.0;

        // Hover state.
        visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
        visuals.widgets.hovered.weak_bg_fill = rgba(32, 46, 64, 235);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, with_alpha(ACCENT_CYAN, 150));
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, Color32::WHITE);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
        visuals.widgets.hovered.expansion = 0.0;

        // Active / pressed state.
        visuals.widgets.active.bg_fill = BG_CARD_SELECTED;
        visuals.widgets.active.weak_bg_fill = with_alpha(ACCENT_CYAN, 52);
        visuals.widgets.active.bg_stroke = Stroke::new(1.2, ACCENT_CYAN);
        visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        visuals.widgets.active.corner_radius = CornerRadius::same(6);
        visuals.widgets.active.expansion = 0.0;

        // Open popup trigger.
        visuals.widgets.open.bg_fill = BG_CARD_SELECTED;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT_CYAN);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
        visuals.widgets.open.corner_radius = CornerRadius::same(6);

        style.visuals = visuals;
    });

    ctx.data_mut(|d| d.insert_temp(tag, true));
}

pub fn modal_shadow() -> Shadow {
    Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(150),
    }
}

pub fn top_bar_frame() -> Frame {
    Frame::new()
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(14, 7))
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
}

pub fn side_panel_frame() -> Frame {
    Frame::new()
        .fill(BG_PANEL)
        .inner_margin(Margin::symmetric(12, 10))
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
}

pub fn card_frame(fill: Color32, border: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .stroke(Stroke::new(1.0, border))
}

pub fn modal_frame(accent: Color32) -> Frame {
    Frame::new()
        .fill(BG_MODAL)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
        .stroke(Stroke::new(1.2, with_alpha(accent, 110)))
        .shadow(modal_shadow())
}

pub fn floating_panel_frame(accent: Color32) -> Frame {
    Frame::new()
        .fill(BG_PANEL)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0, with_alpha(accent, 120)))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(130),
        })
}

/// Compact rounded badge pill.
pub fn status_pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32, border: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 2))
        .stroke(Stroke::new(1.0, border))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(10.0)
                    .strong()
                    .color(fg)
                    .family(FontFamily::Monospace),
            );
        });
}

/// Styled modern button with semantic accent color and active highlight.
pub fn action_button(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    accent: Color32,
    active: bool,
    min_size: Vec2,
) -> egui::Response {
    ui.add(action_button_widget(text, accent, active).min_size(min_size))
}

/// Styled action button constrained to an exact widget size.
pub fn fixed_action_button(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    accent: Color32,
    active: bool,
    size: Vec2,
) -> egui::Response {
    ui.add_sized(
        size,
        action_button_widget(text, accent, active).min_size(size),
    )
}

fn action_button_widget(
    text: impl Into<String>,
    accent: Color32,
    active: bool,
) -> egui::Button<'static> {
    let text = text.into();
    let (fill, border, fg) = if active {
        (
            with_alpha(accent, 48),
            with_alpha(accent, 210),
            Color32::WHITE,
        )
    } else {
        (rgba(22, 31, 44, 230), with_alpha(accent, 75), TEXT_PRIMARY)
    };
    egui::Button::new(RichText::new(text).size(11.5).strong().color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(6))
}

/// Subtle vertical hairline separator for horizontal toolbars.
pub fn toolbar_divider(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(7.0, height), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.top() + 3.0..=rect.bottom() - 3.0,
        Stroke::new(1.0, BORDER_SUBTLE),
    );
}

/// Uppercase section header with a small colored accent bar and optional right tag.
pub fn section_header(ui: &mut egui::Ui, title: &str, accent: Color32, right_tag: Option<&str>) {
    ui.horizontal(|ui| {
        let (bar, _) = ui.allocate_exact_size(Vec2::new(3.0, 12.0), Sense::hover());
        ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
        ui.label(
            RichText::new(title)
                .size(10.5)
                .strong()
                .color(TEXT_SECONDARY)
                .family(FontFamily::Monospace),
        );
        if let Some(tag) = right_tag {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(tag)
                        .size(10.0)
                        .color(TEXT_MUTED)
                        .family(FontFamily::Monospace),
                );
            });
        }
    });
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
    ui.painter().hline(
        line.left()..=line.right(),
        line.center().y,
        Stroke::new(1.0, BORDER_SUBTLE),
    );
    ui.add_space(3.0);
}

/// Compact KPI stat tile used in the mission overview and outcome card.
pub fn stat_tile(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32, width: f32) {
    Frame::new()
        .fill(BG_CARD)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 6))
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(40.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new(label)
                        .size(9.0)
                        .strong()
                        .color(TEXT_MUTED)
                        .family(FontFamily::Monospace),
                );
                ui.label(
                    RichText::new(value)
                        .size(16.0)
                        .strong()
                        .color(accent)
                        .family(FontFamily::Monospace),
                );
            });
        });
}

/// Health bands shared by every health display (HUD bars and overlay
/// bars). The 0.35 / 0.7 thresholds live here only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HpBand {
    Depleted,
    Critical,
    Damaged,
    Healthy,
}

impl HpBand {
    pub fn from_frac(frac: f32) -> Self {
        if frac <= 0.0 {
            Self::Depleted
        } else if frac < 0.35 {
            Self::Critical
        } else if frac < 0.7 {
            Self::Damaged
        } else {
            Self::Healthy
        }
    }
}

/// Color-graded health fraction color.
pub fn hp_color(frac: f32) -> Color32 {
    match HpBand::from_frac(frac) {
        HpBand::Depleted => TEXT_MUTED,
        HpBand::Critical => ACCENT_RED,
        HpBand::Damaged => ACCENT_AMBER,
        HpBand::Healthy => ACCENT_GREEN,
    }
}

/// Sleek custom-painted health bar with crisp numeric readout.
pub fn hp_bar(ui: &mut egui::Ui, current: i32, max: i32, height: f32) {
    let frac = (current.max(0) as f32 / max.max(1) as f32).clamp(0.0, 1.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same(3);

    painter.rect_filled(rect, radius, BG_TRACK);
    if frac > 0.0 {
        let fill_rect =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
        let col = hp_color(frac);
        painter.rect_filled(fill_rect, radius, col);
        // Subtle top sheen for modern depth.
        let sheen = Rect::from_min_size(
            fill_rect.min,
            Vec2::new(fill_rect.width(), (fill_rect.height() * 0.4).max(1.0)),
        );
        painter.rect_filled(sheen, radius, Color32::from_white_alpha(38));
    }
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    if height >= 11.0 {
        let label = format!("{}/{}", current.max(0), max);
        painter.text(
            Pos2::new(rect.right() - 5.0, rect.center().y),
            Align2::RIGHT_CENTER,
            label,
            FontId::new(9.0, FontFamily::Monospace),
            Color32::from_rgba_unmultiplied(245, 248, 252, 230),
        );
    }
}

/// Painted segmented level indicator replacing ASCII `●●○` dots.
pub fn level_pips(ui: &mut egui::Ui, current: u8, max: u8, accent: Color32) {
    let pip_w = 16.0;
    let pip_h = 6.0;
    let gap = 3.0;
    let total_w = max as f32 * pip_w + (max.saturating_sub(1)) as f32 * gap;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, pip_h), Sense::hover());
    let painter = ui.painter();
    for i in 0..max {
        let x = rect.left() + i as f32 * (pip_w + gap);
        let seg = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(pip_w, pip_h));
        let fill = if i < current { accent } else { BG_TRACK };
        painter.rect_filled(seg, CornerRadius::same(2), fill);
        let border = if i < current {
            with_alpha(accent, 220)
        } else {
            BORDER_SUBTLE
        };
        painter.rect_stroke(
            seg,
            CornerRadius::same(2),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
}

/// Painted horizontal RF signal strength meter (replacing ASCII blocks).
pub fn signal_meter(ui: &mut egui::Ui, signal_dbm: f32, is_jammer: bool) {
    let frac = ((signal_dbm + 80.0) / 60.0).clamp(0.0, 1.0);
    let accent = if is_jammer {
        ACCENT_MAGENTA
    } else {
        ACCENT_PURPLE
    };
    let width = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same(2);

    painter.rect_filled(rect, radius, BG_TRACK);
    let segs = 16usize;
    let gap = 2.0;
    let seg_w = (rect.width() - gap * (segs - 1) as f32) / segs as f32;
    let lit = (frac * segs as f32).round() as usize;
    for i in 0..segs {
        let x = rect.left() + i as f32 * (seg_w + gap);
        let seg = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(seg_w, rect.height()));
        let col = if i < lit {
            if i >= 12 && is_jammer {
                ACCENT_RED
            } else {
                accent
            }
        } else {
            rgba(148, 163, 184, 24)
        };
        painter.rect_filled(seg, CornerRadius::same(1), col);
    }
}

/// Miniature RF spectrum analyzer strip painted across 850–1500 MHz.
pub fn spectrum_strip(ui: &mut egui::Ui, reports: &[EmitterReport]) {
    let min_mhz = 850.0f32;
    let max_mhz = 1500.0f32;
    let width = ui.available_width().max(260.0);
    let height = 54.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(6), rgba(8, 11, 18, 245));
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, with_alpha(ACCENT_PURPLE, 70)),
        StrokeKind::Inside,
    );

    // Subtle horizontal grid lines.
    for row in 1..4 {
        let y = rect.top() + (rect.height() - 14.0) * (row as f32 / 4.0);
        painter.hline(
            (rect.left() + 4.0)..=(rect.right() - 4.0),
            y,
            Stroke::new(1.0, rgba(192, 132, 252, 22)),
        );
    }

    // Frequency axis labels.
    let plot_bottom = rect.bottom() - 14.0;
    let plot_h = (plot_bottom - rect.top() - 4.0).max(10.0);
    for mhz in [900.0f32, 1100.0, 1300.0, 1450.0] {
        let t = (mhz - min_mhz) / (max_mhz - min_mhz);
        let x = rect.left() + 8.0 + t * (rect.width() - 16.0);
        painter.vline(
            x,
            (rect.top() + 3.0)..=plot_bottom,
            Stroke::new(1.0, rgba(148, 163, 184, 18)),
        );
        painter.text(
            Pos2::new(x, rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            format!("{mhz:.0}"),
            FontId::new(8.5, FontFamily::Monospace),
            TEXT_MUTED,
        );
    }

    // Baseline noise floor.
    painter.hline(
        (rect.left() + 6.0)..=(rect.right() - 6.0),
        plot_bottom,
        Stroke::new(1.0, with_alpha(ACCENT_PURPLE, 90)),
    );

    // Emitter spikes.
    for r in reports {
        let t = ((r.frequency_mhz - min_mhz) / (max_mhz - min_mhz)).clamp(0.0, 1.0);
        let strength = ((r.signal_dbm + 80.0) / 60.0).clamp(0.12, 1.0);
        let x = rect.left() + 8.0 + t * (rect.width() - 16.0);
        let top_y = plot_bottom - strength * plot_h;
        let col = if r.is_jammer {
            ACCENT_MAGENTA
        } else {
            ACCENT_PURPLE
        };
        // Glow halo behind the spike.
        painter.vline(
            x,
            top_y..=plot_bottom,
            Stroke::new(5.0, with_alpha(col, 48)),
        );
        // Core spike.
        painter.vline(x, top_y..=plot_bottom, Stroke::new(2.0, col));
        painter.circle_filled(Pos2::new(x, top_y), 2.5, Color32::WHITE);
    }
}

/// Full-viewport dimmed backdrop behind modals and outcome banners.
/// Drawn on `order` and kept at the top of that layer so it dims
/// floating panels on the same layer while staying strictly below
/// modal cards placed on `Order::Foreground`.
pub fn modal_backdrop(ctx: &egui::Context, id: &str, order: egui::Order) {
    let rect = ctx.viewport_rect();
    let resp = egui::Area::new(egui::Id::new(id))
        .fixed_pos(rect.min)
        .order(order)
        .interactable(true)
        .show(ctx, |ui| {
            let (bg, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            ui.painter().rect_filled(bg, CornerRadius::ZERO, BG_SCRIM);
        });
    ctx.move_to_top(resp.response.layer_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_premultiplies_channels_without_overflow() {
        let c = rgba(255, 128, 0, 128);
        assert_eq!(c.a(), 128);
        assert!(c.r() <= c.a());
        assert!(c.g() <= c.a());
        assert_eq!(c.b(), 0);
        // Full alpha keeps channels unchanged.
        let opaque = rgba(56, 189, 248, 255);
        assert_eq!(opaque, Color32::from_rgb(56, 189, 248));
    }

    #[test]
    fn with_alpha_scales_rgb_for_premultiplied_blending() {
        let tinted = with_alpha(ACCENT_CYAN, 64);
        assert_eq!(tinted.a(), 64);
        assert!(tinted.r() <= 64 && tinted.g() <= 64 && tinted.b() <= 64);
    }

    #[test]
    fn hp_color_reflects_health_thresholds() {
        assert_eq!(hp_color(0.0), TEXT_MUTED);
        assert_eq!(hp_color(0.2), ACCENT_RED);
        assert_eq!(hp_color(0.5), ACCENT_AMBER);
        assert_eq!(hp_color(0.9), ACCENT_GREEN);
    }
}
