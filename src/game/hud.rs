//! Modern tactical C2 HUD (GDD §5, issue #15):
//! - Top command bar: brand mark, mission clock, tick, wave indicator,
//!   pause/speed controls, SIGINT & Research buttons with XP badge,
//!   mission status pill, and restart control.
//! - Right tactical sidebar: KPI tiles, wave progress rail, EW alert,
//!   clickable force roster cards with slim HP bars & link indicators,
//!   network summary strip, and color-coded event log.
//! - Bottom control bar: compact keycap shortcut badges.
//! - Centered Research Tree modal over a dimmed scrim with 2×3 card grid
//!   and connected sequential Services pipeline.
//! - Floating SIGINT panel with RF spectrum analyzer strip and signal meters.
//! - Dramatic mission outcome modal card on Victory / Defeat.

use bevy::prelude::*;
use bevy_egui::EguiContexts;
use bevy_egui::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, Frame, Margin, Rect, RichText, Sense,
    Stroke, StrokeKind, UiBuilder, Vec2,
};

use super::enemy::{FINAL_WAVE, WAVE_COOLDOWN, WavePhase, WaveState};
use super::player::PlayerState;
use super::research::{self, ResearchState};
use super::sigint::{SigintState, detect_emitters};
use super::tactical::{RosterState, TacticalState};
use super::theme::{self, *};
use super::world::{FRONT_LINE_X, HQ_POS, UnitKind};
use super::{
    BuyCommsUpgrade, BuyService, EventLog, MissionState, MissionStatus, RestartMission,
    SelectSquad, SetSpeed, SimClock, TogglePause, ToggleResearchModal, ToggleSigint,
};

#[allow(clippy::too_many_arguments)]
pub fn hud_top_bar(
    mut contexts: EguiContexts,
    clock: Res<SimClock>,
    mission: Res<MissionState>,
    time: Res<Time<Virtual>>,
    mut restart_writer: MessageWriter<RestartMission>,
    mut pause_writer: MessageWriter<TogglePause>,
    mut speed_writer: MessageWriter<SetSpeed>,
    mut sigint_writer: MessageWriter<ToggleSigint>,
    mut research_writer: MessageWriter<ToggleResearchModal>,
    sigint: Res<SigintState>,
    wave: Res<WaveState>,
    research: Res<ResearchState>,
    status: Res<State<MissionStatus>>,
) {
    // The HUD only reads state and writes messages (issue #19): every
    // action — pause, speed, SIGINT/research toggles, purchases, and
    // squad selection — goes through a `MessageWriter`, never a
    // `ResMut` on gameplay resources. Split into three sub-systems
    // so each stays within Bevy's 16-parameter cap.
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    theme::apply_theme(ctx);
    let viewport = ctx.viewport_rect();
    let mut ui = egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(viewport),
    );
    draw_top_bar(
        &mut ui,
        &time,
        &clock,
        &mission,
        &wave,
        &sigint,
        &research,
        &mut restart_writer,
        &mut pause_writer,
        &mut speed_writer,
        &mut sigint_writer,
        &mut research_writer,
        &status,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn hud_side_panel(
    mut contexts: EguiContexts,
    mission: Res<MissionState>,
    log: Res<EventLog>,
    mut select_writer: MessageWriter<SelectSquad>,
    player: Res<PlayerState>,
    wave: Res<WaveState>,
    research: Res<ResearchState>,
    tactical: Res<TacticalState>,
    roster: Res<RosterState>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    theme::apply_theme(ctx);
    let viewport = ctx.viewport_rect();
    let mut ui = egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(viewport),
    );
    draw_side_panel(
        &mut ui,
        &mission,
        &wave,
        &player,
        &tactical,
        &roster,
        &research,
        &log,
        &world,
        &mut select_writer,
    );
    draw_bottom_bar(&mut ui);
}

#[allow(clippy::too_many_arguments)]
pub fn hud_panels(
    mut contexts: EguiContexts,
    mission: Res<MissionState>,
    mut restart_writer: MessageWriter<RestartMission>,
    mut sigint_writer: MessageWriter<ToggleSigint>,
    mut research_writer: MessageWriter<ToggleResearchModal>,
    mut buy_comms_writer: MessageWriter<BuyCommsUpgrade>,
    mut buy_service_writer: MessageWriter<BuyService>,
    sigint: Res<SigintState>,
    research: Res<ResearchState>,
    tactical: Res<TacticalState>,
    status: Res<State<MissionStatus>>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    theme::apply_theme(ctx);
    let viewport = ctx.viewport_rect();
    let ui = egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(viewport),
    );

    // Floating SIGINT panel (issue #1): bottom-left tactical RF analyzer.
    // Drawn before modals so any open modal backdrop dims it cleanly.
    // Sensor positions and live enemies come from the `TacticalState`
    // snapshot, not fresh queries.
    if sigint.open && research.level(research::EW_SENSORS) > 0 {
        let squad_positions: Vec<Vec3> =
            tactical.sensor_positions.iter().map(|(_, p)| *p).collect();
        let enemy_list: Vec<(Vec3, bool, u32)> = tactical
            .enemies
            .iter()
            .map(|e| (e.position, e.ew, e.wave))
            .collect();
        let reports = detect_emitters(&squad_positions, &enemy_list, tactical.sensor_range);

        egui::Area::new(egui::Id::new("sigint"))
            .anchor(Align2::LEFT_BOTTOM, [12.0, -44.0])
            .constrain_to(viewport)
            .order(egui::Order::Middle)
            .show(&ui, |ui| {
                draw_sigint_panel(ui, &reports, tactical.sensor_range, &mut sigint_writer);
            });
    }

    // Research-tree modal (issue #2): centered over the full viewport
    // with a dimmed backdrop. Ground clicks are blocked while open.
    if research.modal_open {
        let modal_w = (viewport.width() - 48.0).clamp(520.0, 800.0);
        theme::modal_backdrop(ctx, "research_backdrop", egui::Order::Middle);
        egui::Area::new(egui::Id::new("research_modal"))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .constrain_to(viewport)
            .order(egui::Order::Foreground)
            .show(&ui, |ui| {
                theme::modal_frame(ACCENT_CYAN).show(ui, |ui| {
                    ui.set_width(modal_w);
                    research_modal(
                        ui,
                        &research,
                        &mut buy_comms_writer,
                        &mut buy_service_writer,
                        &mut research_writer,
                    );
                });
            });
    }

    // Mission outcome overlay.
    if *status.get() != MissionStatus::InProgress {
        draw_outcome_modal(ctx, &ui, &mission, &research, &status, &mut restart_writer);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_top_bar(
    ui: &mut egui::Ui,
    time: &Time<Virtual>,
    clock: &SimClock,
    mission: &MissionState,
    wave: &WaveState,
    sigint: &SigintState,
    research: &ResearchState,
    restart_writer: &mut MessageWriter<RestartMission>,
    pause_writer: &mut MessageWriter<TogglePause>,
    speed_writer: &mut MessageWriter<SetSpeed>,
    sigint_writer: &mut MessageWriter<ToggleSigint>,
    research_writer: &mut MessageWriter<ToggleResearchModal>,
    status: &State<MissionStatus>,
) {
    egui::Panel::top("top_bar")
        .show_separator_line(false)
        .frame(theme::top_bar_frame())
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Brand cluster.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (mark, _) = ui.allocate_exact_size(Vec2::new(5.0, 20.0), Sense::hover());
                    ui.painter()
                        .rect_filled(mark, CornerRadius::same(2), ACCENT_CYAN);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = -2.0;
                        ui.label(
                            RichText::new("SIX")
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY)
                                .family(FontFamily::Monospace),
                        );
                        ui.label(
                            RichText::new("S6 · C2")
                                .size(8.5)
                                .color(TEXT_MUTED)
                                .family(FontFamily::Monospace),
                        );
                    });
                });

                theme::toolbar_divider(ui, 24.0);

                // Mission clock: `Time<Virtual>` elapsed (pause/speed live
                // there), plus the fixed-step tick count.
                let secs = time.elapsed().as_secs_f64();
                let running = !time.is_paused();
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
                let dot_color = if running { ACCENT_GREEN } else { ACCENT_AMBER };
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.5, dot_color);
                if running {
                    ui.painter()
                        .circle_filled(dot_rect.center(), 5.5, with_alpha(dot_color, 55));
                }
                ui.label(
                    RichText::new(format!(
                        "{:02}:{:02}",
                        (secs / 60.0) as u32,
                        (secs % 60.0) as u32
                    ))
                    .size(14.0)
                    .strong()
                    .color(TEXT_PRIMARY)
                    .family(FontFamily::Monospace),
                );
                ui.label(
                    RichText::new(format!("T+{}", clock.tick))
                        .size(10.0)
                        .color(TEXT_MUTED)
                        .family(FontFamily::Monospace),
                );

                theme::toolbar_divider(ui, 24.0);

                // Wave & kills quick readouts.
                theme::status_pill(
                    ui,
                    &format!("WAVE {}/{}", wave.wave, FINAL_WAVE),
                    ACCENT_AMBER,
                    with_alpha(ACCENT_AMBER, 24),
                    with_alpha(ACCENT_AMBER, 85),
                );
                theme::status_pill(
                    ui,
                    &format!("KILLS {}", mission.kills),
                    TEXT_PRIMARY,
                    BG_CARD,
                    BORDER_SUBTLE,
                );

                theme::toolbar_divider(ui, 24.0);

                // Simulation playback controls (pause/speed via `Time<Virtual>`).
                let play_label = if running { "PAUSE" } else { "RESUME" };
                let play_accent = if running { ACCENT_CYAN } else { ACCENT_AMBER };
                if theme::action_button(
                    ui,
                    play_label,
                    play_accent,
                    !running,
                    Vec2::new(66.0, 24.0),
                )
                .clicked()
                {
                    pause_writer.write(TogglePause);
                }

                // Segmented speed selector.
                Frame::new()
                    .fill(BG_CARD)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(2, 2))
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for speed in [1.0f32, 2.0, 4.0] {
                                let selected = (time.relative_speed() - speed).abs() < 0.01;
                                let (fill, fg) = if selected {
                                    (with_alpha(ACCENT_CYAN, 52), Color32::WHITE)
                                } else {
                                    (Color32::TRANSPARENT, TEXT_SECONDARY)
                                };
                                let btn = egui::Button::new(
                                    RichText::new(format!("{}×", speed as u32))
                                        .size(11.0)
                                        .strong()
                                        .color(fg)
                                        .family(FontFamily::Monospace),
                                )
                                .fill(fill)
                                .stroke(if selected {
                                    Stroke::new(1.0, with_alpha(ACCENT_CYAN, 170))
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(30.0, 20.0));
                                if ui.add(btn).clicked() {
                                    speed_writer.write(SetSpeed(speed));
                                }
                            }
                        });
                    });

                // Right-aligned action & status cluster.
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if theme::action_button(
                        ui,
                        "RESTART [R]",
                        TEXT_SECONDARY,
                        false,
                        Vec2::new(82.0, 24.0),
                    )
                    .on_hover_text("Restart mission (R)")
                    .clicked()
                    {
                        restart_writer.write(RestartMission);
                    }

                    // Status pill comes from the `State<MissionStatus>` resource.
                    let (status_text, status_color) = match *status.get() {
                        MissionStatus::InProgress => ("ACTIVE", ACCENT_CYAN),
                        MissionStatus::Success => ("VICTORY", ACCENT_GREEN),
                        MissionStatus::Failed => ("DEFEAT", ACCENT_RED),
                    };
                    theme::status_pill(
                        ui,
                        status_text,
                        status_color,
                        with_alpha(status_color, 28),
                        with_alpha(status_color, 110),
                    );

                    theme::toolbar_divider(ui, 24.0);

                    // Research button with inline XP badge.
                    let research_label = format!("RESEARCH [T]  {} XP", research.xp);
                    if theme::action_button(
                        ui,
                        research_label,
                        ACCENT_AMBER,
                        research.modal_open,
                        Vec2::new(134.0, 24.0),
                    )
                    .clicked()
                    {
                        research_writer.write(ToggleResearchModal);
                    }

                    // SIGINT button or compact locked indicator.
                    if research.level(research::EW_SENSORS) > 0 {
                        if theme::action_button(
                            ui,
                            "SIGINT [V]",
                            ACCENT_PURPLE,
                            sigint.open,
                            Vec2::new(82.0, 24.0),
                        )
                        .clicked()
                        {
                            sigint_writer.write(ToggleSigint);
                        }
                    } else {
                        theme::status_pill(
                            ui,
                            "SIGINT LOCKED",
                            TEXT_MUTED,
                            rgba(18, 25, 36, 170),
                            BORDER_SUBTLE,
                        );
                    }
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_side_panel(
    ui: &mut egui::Ui,
    mission: &MissionState,
    wave: &WaveState,
    player: &PlayerState,
    tactical: &TacticalState,
    roster: &RosterState,
    research: &ResearchState,
    log: &EventLog,
    world: &bevytiles::config::WorldConfig,
    select_writer: &mut MessageWriter<SelectSquad>,
) {
    // Roster comes from `RosterState` (includes `LOST` squads whose
    // entities were despawned); sensor/link data comes from the
    // `TacticalState` snapshot — neither is recomputed here.
    egui::Panel::right("mission")
        .default_size(304.0)
        .min_size(276.0)
        .max_size(340.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(theme::side_panel_frame())
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("side_panel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let panel_w = ui.available_width();

                    // --- SITUATION ---
                    theme::section_header(
                        ui,
                        "SITUATION",
                        ACCENT_CYAN,
                        Some(&format!("W{}/{FINAL_WAVE}", wave.wave)),
                    );
                    ui.label(
                        RichText::new("Hold west of the front line. Survive all hostile waves.")
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_space(4.0);

                    // 3 compact KPI stat tiles.
                    let tile_gap = 6.0;
                    let tile_w = (panel_w - tile_gap * 2.0) / 3.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tile_gap;
                        let friendly_col = if mission.squads_alive == 0 {
                            ACCENT_RED
                        } else if mission.squads_alive < mission.squads_total {
                            ACCENT_AMBER
                        } else {
                            ACCENT_GREEN
                        };
                        theme::stat_tile(
                            ui,
                            "FRIENDLY",
                            &format!("{}/{}", mission.squads_alive, mission.squads_total),
                            friendly_col,
                            tile_w,
                        );
                        theme::stat_tile(
                            ui,
                            "HOSTILE",
                            &format!("{}", mission.enemies_alive),
                            if mission.enemies_alive > 0 {
                                ACCENT_RED
                            } else {
                                TEXT_MUTED
                            },
                            tile_w,
                        );
                        theme::stat_tile(
                            ui,
                            "KILLS",
                            &format!("{}", mission.kills),
                            ACCENT_CYAN,
                            tile_w,
                        );
                    });

                    ui.add_space(5.0);

                    // Wave progress rail.
                    draw_wave_rail(ui, wave);

                    // Active EW Jamming alert banner (live only, from snapshot).
                    let ew_alive = tactical.ew_count();
                    if ew_alive > 0 {
                        ui.add_space(4.0);
                        theme::card_frame(with_alpha(ACCENT_RED, 28), with_alpha(ACCENT_RED, 140))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("▲").size(11.0).color(ACCENT_RED).strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!("EW JAMMING · {ew_alive} ACTIVE"))
                                            .size(10.5)
                                            .strong()
                                            .color(ACCENT_RED)
                                            .family(FontFamily::Monospace),
                                    );
                                });
                            });
                    }

                    ui.add_space(10.0);

                    // --- FORCE ROSTER ---
                    theme::section_header(
                        ui,
                        "FORCE ROSTER",
                        ACCENT_GREEN,
                        Some("CLICK TO SELECT"),
                    );
                    let link_range = tactical.link_range;
                    // Entries are already sorted by ID by `update_roster`.
                    for entry in &roster.entries {
                        let dead = entry.dead;
                        let selected = player.selected == Some(entry.entity);
                        let linked = if entry.kind.has_sensors() {
                            true
                        } else {
                            tactical.linked(entry.position)
                        };
                        if draw_unit_card(ui, entry, selected, dead, linked, research, world)
                            && !dead
                        {
                            select_writer.write(SelectSquad(entry.entity));
                        }
                        ui.add_space(4.0);
                    }

                    ui.add_space(6.0);

                    // --- NETWORK ---
                    theme::section_header(
                        ui,
                        "NETWORK",
                        ACCENT_CYAN,
                        Some(&format!("{} HQ", tactical.hq_positions.len())),
                    );
                    let jam_pct = if research.jam_immune() {
                        "100%"
                    } else if research.jam_resistant() {
                        "50%"
                    } else {
                        "0%"
                    };
                    let sensor_str = if research.sensor_range() > 0.0 {
                        format!("{:.0}m", research.sensor_range())
                    } else {
                        "OFF".to_owned()
                    };
                    theme::card_frame(BG_CARD, BORDER_SUBTLE).show(ui, |ui| {
                        egui::Grid::new("net_stats")
                            .num_columns(2)
                            .spacing([14.0, 3.0])
                            .show(ui, |ui| {
                                net_kv(ui, "LINK RNG", &format!("{:.0}m", link_range), ACCENT_CYAN);
                                net_kv(
                                    ui,
                                    "SENSOR",
                                    &sensor_str,
                                    if research.sensor_range() > 0.0 {
                                        ACCENT_PURPLE
                                    } else {
                                        TEXT_MUTED
                                    },
                                );
                                ui.end_row();
                                net_kv(ui, "JAM RES", jam_pct, ACCENT_GREEN);
                                net_kv(
                                    ui,
                                    "FRONT X",
                                    &format!(
                                        "{:.0} ({:.0},{:.0})",
                                        FRONT_LINE_X, HQ_POS.x, HQ_POS.z
                                    ),
                                    ACCENT_AMBER,
                                );
                                ui.end_row();
                            });
                    });

                    ui.add_space(10.0);

                    // --- EVENT LOG ---
                    theme::section_header(
                        ui,
                        "EVENT LOG",
                        ACCENT_AMBER,
                        Some(&format!("{}", log.entries.len())),
                    );
                    Frame::new()
                        .fill(rgba(8, 12, 18, 225))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(8, 6))
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(130.0)
                                .stick_to_bottom(true)
                                .id_salt("events")
                                .show(ui, |ui| {
                                    if log.entries.is_empty() {
                                        ui.label(
                                            RichText::new("No events yet — awaiting contact.")
                                                .size(10.5)
                                                .color(TEXT_MUTED)
                                                .family(FontFamily::Monospace),
                                        );
                                    }
                                    for entry in &log.entries {
                                        let col = event_color(entry);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            let (bar, _) = ui.allocate_exact_size(
                                                Vec2::new(2.0, 12.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                bar,
                                                CornerRadius::same(1),
                                                col,
                                            );
                                            ui.label(
                                                RichText::new(entry)
                                                    .size(10.2)
                                                    .color(col)
                                                    .family(FontFamily::Monospace),
                                            );
                                        });
                                    }
                                });
                        });
                });
        });
}

fn net_kv(ui: &mut egui::Ui, label: &str, value: &str, val_color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(
            RichText::new(label)
                .size(9.5)
                .color(TEXT_MUTED)
                .family(FontFamily::Monospace),
        );
        ui.label(
            RichText::new(value)
                .size(10.5)
                .strong()
                .color(val_color)
                .family(FontFamily::Monospace),
        );
    });
}

fn event_color(entry: &str) -> Color32 {
    if entry.contains("lost") || entry.contains("failed") || entry.contains('✖') {
        ACCENT_RED
    } else if entry.contains("destroyed") || entry.contains("cleared") || entry.contains("success")
    {
        ACCENT_GREEN
    } else if entry.contains("Wave") || entry.contains('⚠') {
        ACCENT_AMBER
    } else {
        TEXT_SECONDARY
    }
}

fn draw_wave_rail(ui: &mut egui::Ui, wave: &WaveState) {
    theme::card_frame(BG_CARD, BORDER_SUBTLE).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("WAVES")
                    .size(9.5)
                    .strong()
                    .color(TEXT_MUTED)
                    .family(FontFamily::Monospace),
            );
            ui.add_space(4.0);
            for w in 1..=FINAL_WAVE {
                let (fg, bg, border) = if w < wave.wave {
                    (
                        ACCENT_GREEN,
                        with_alpha(ACCENT_GREEN, 30),
                        with_alpha(ACCENT_GREEN, 120),
                    )
                } else if w == wave.wave {
                    (
                        ACCENT_AMBER,
                        with_alpha(ACCENT_AMBER, 34),
                        with_alpha(ACCENT_AMBER, 160),
                    )
                } else {
                    (TEXT_MUTED, BG_TRACK, BORDER_SUBTLE)
                };
                theme::status_pill(ui, &format!("W{w}"), fg, bg, border);
            }
            if wave.phase == WavePhase::Cooldown && wave.cooldown < f32::MAX {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("NEXT {:.1}s", wave.cooldown.max(0.0)))
                            .size(10.0)
                            .strong()
                            .color(ACCENT_AMBER)
                            .family(FontFamily::Monospace),
                    );
                });
            }
        });
        if wave.phase == WavePhase::Cooldown && wave.cooldown < f32::MAX {
            ui.add_space(4.0);
            let frac = (1.0 - (wave.cooldown / WAVE_COOLDOWN)).clamp(0.0, 1.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), BG_TRACK);
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height())),
                CornerRadius::same(2),
                ACCENT_AMBER,
            );
        }
    });
}

fn draw_unit_card(
    ui: &mut egui::Ui,
    entry: &super::tactical::RosterEntry,
    selected: bool,
    dead: bool,
    linked: bool,
    research: &ResearchState,
    world: &bevytiles::config::WorldConfig,
) -> bool {
    let (role_short, role_color) = match entry.kind {
        UnitKind::Infantry => ("INF", ACCENT_CYAN),
        UnitKind::Mortar => ("MRT", ACCENT_AMBER),
        UnitKind::Artillery => ("ART", ACCENT_ORANGE),
    };

    let fill = if dead {
        rgba(16, 20, 28, 175)
    } else if selected {
        BG_CARD_SELECTED
    } else {
        BG_CARD
    };
    let border = if selected && !dead {
        with_alpha(ACCENT_CYAN, 200)
    } else if !dead && !linked {
        with_alpha(ACCENT_AMBER, 130)
    } else {
        BORDER_SUBTLE
    };

    let inner = theme::card_frame(fill, border).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Header row: role badge + name + status badge.
        ui.horizontal(|ui| {
            let role_col = if dead { TEXT_MUTED } else { role_color };
            theme::status_pill(
                ui,
                role_short,
                role_col,
                with_alpha(role_col, 28),
                with_alpha(role_col, 100),
            );
            ui.label(
                RichText::new(entry.name)
                    .size(12.0)
                    .strong()
                    .color(if dead { TEXT_MUTED } else { TEXT_PRIMARY }),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if dead {
                    theme::status_pill(
                        ui,
                        "LOST",
                        ACCENT_RED,
                        with_alpha(ACCENT_RED, 28),
                        with_alpha(ACCENT_RED, 110),
                    );
                } else if selected {
                    theme::status_pill(
                        ui,
                        "SEL",
                        ACCENT_CYAN,
                        with_alpha(ACCENT_CYAN, 36),
                        with_alpha(ACCENT_CYAN, 160),
                    );
                } else if !entry.kind.has_sensors() {
                    if linked {
                        theme::status_pill(
                            ui,
                            "LINK OK",
                            ACCENT_GREEN,
                            with_alpha(ACCENT_GREEN, 24),
                            with_alpha(ACCENT_GREEN, 90),
                        );
                    } else {
                        theme::status_pill(
                            ui,
                            "NO LINK",
                            ACCENT_AMBER,
                            with_alpha(ACCENT_AMBER, 30),
                            with_alpha(ACCENT_AMBER, 130),
                        );
                    }
                }
            });
        });

        ui.add_space(4.0);
        theme::hp_bar(ui, entry.hp, entry.max_hp, 12.0);

        if !dead {
            ui.add_space(3.0);
            ui.label(
                RichText::new(format!(
                    "DMG {}  ·  RNG {:.0}  ·  SPD {:.1}",
                    entry.kind.damage(research),
                    entry.kind.attack_range(research),
                    entry.kind.move_speed(research),
                ))
                .size(9.8)
                .color(TEXT_SECONDARY)
                .family(FontFamily::Monospace),
            );
            let (status_text, status_color) = if let Some(dest) = entry.destination {
                (
                    format!(
                        "→ MOVE ({:.0}, {:.0})",
                        dest.x - world.origin_offset.x,
                        dest.z - world.origin_offset.z
                    ),
                    ACCENT_CYAN,
                )
            } else if !entry.kind.has_sensors() && !linked {
                ("NO SPOTTER — CANNOT FIRE".to_owned(), ACCENT_AMBER)
            } else {
                ("HOLDING POSITION".to_owned(), TEXT_MUTED)
            };
            ui.label(
                RichText::new(status_text)
                    .size(9.2)
                    .color(status_color)
                    .family(FontFamily::Monospace),
            );
        }
    });

    if dead {
        return false;
    }
    let resp = ui
        .interact(
            inner.response.rect,
            egui::Id::new(("unit_card", entry.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() && !selected {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.0, with_alpha(ACCENT_CYAN, 110)),
            StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn draw_bottom_bar(ui: &mut egui::Ui) {
    egui::Panel::bottom("hints")
        .show_separator_line(false)
        .frame(theme::bottom_bar_frame())
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                theme::keycap(ui, "WASD", "Pan");
                theme::keycap(ui, "SCROLL / Q·E", "Zoom");
                theme::keycap(ui, "Z·X", "Rotate");
                theme::keycap(ui, "CLICK", "Select / Move");
                theme::keycap(ui, "SPACE", "Pause");
                theme::keycap(ui, "V", "SIGINT");
                theme::keycap(ui, "T", "Research");
                theme::keycap(ui, "R", "Restart");
                theme::keycap(ui, "ESC", "Close / Deselect");
            });
        });
}

fn draw_sigint_panel(
    ui: &mut egui::Ui,
    reports: &[super::sigint::EmitterReport],
    sensor_range: f32,
    sigint_writer: &mut MessageWriter<ToggleSigint>,
) {
    theme::floating_panel_frame(ACCENT_PURPLE).show(ui, |ui| {
        ui.set_width(320.0);
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.5, ACCENT_PURPLE);
            ui.label(
                RichText::new("SIGINT · EMITTERS")
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY)
                    .family(FontFamily::Monospace),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if theme::action_button(ui, "✕", TEXT_SECONDARY, false, Vec2::new(22.0, 20.0))
                    .clicked()
                {
                    sigint_writer.write(ToggleSigint);
                }
                theme::status_pill(
                    ui,
                    &format!("{} LIVE", reports.len()),
                    ACCENT_PURPLE,
                    with_alpha(ACCENT_PURPLE, 28),
                    with_alpha(ACCENT_PURPLE, 110),
                );
            });
        });
        ui.label(
            RichText::new(format!(
                "Sensor range {sensor_range:.0}m · Spectrum 850–1500 MHz"
            ))
            .size(10.0)
            .color(TEXT_MUTED)
            .family(FontFamily::Monospace),
        );

        ui.add_space(5.0);
        theme::spectrum_strip(ui, reports);
        ui.add_space(6.0);

        egui::ScrollArea::vertical()
            .max_height(170.0)
            .id_salt("sigint_emitters")
            .show(ui, |ui| {
                if reports.is_empty() {
                    theme::card_frame(BG_CARD, BORDER_SUBTLE).show(ui, |ui| {
                        ui.label(
                            RichText::new("No emitters detected in sensor range.")
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                    });
                }
                for r in reports {
                    let accent = if r.is_jammer {
                        ACCENT_MAGENTA
                    } else {
                        ACCENT_PURPLE
                    };
                    theme::card_frame(BG_CARD, with_alpha(accent, 75)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            theme::status_pill(
                                ui,
                                if r.is_jammer { "JAMMER" } else { "EMITTER" },
                                accent,
                                with_alpha(accent, 28),
                                with_alpha(accent, 115),
                            );
                            ui.label(
                                RichText::new(format!("W{}", r.wave))
                                    .size(9.5)
                                    .color(TEXT_MUTED)
                                    .family(FontFamily::Monospace),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{:.0} dBm", r.signal_dbm))
                                        .size(10.0)
                                        .strong()
                                        .color(accent)
                                        .family(FontFamily::Monospace),
                                );
                            });
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(format!(
                                "BRG {:03.0}°  ·  RNG {:.0}m  ·  {:.0} MHz",
                                r.bearing_deg, r.distance, r.frequency_mhz
                            ))
                            .size(10.0)
                            .color(TEXT_SECONDARY)
                            .family(FontFamily::Monospace),
                        );
                        ui.add_space(3.0);
                        theme::signal_meter(ui, r.signal_dbm, r.is_jammer);
                    });
                    ui.add_space(4.0);
                }
            });
    });
}

fn draw_outcome_modal(
    ctx: &egui::Context,
    ui: &egui::Ui,
    mission: &MissionState,
    research: &ResearchState,
    status: &State<MissionStatus>,
    restart_writer: &mut MessageWriter<RestartMission>,
) {
    let (title, subtitle, accent) = match *status.get() {
        MissionStatus::Success => (
            "MISSION ACCOMPLISHED",
            format!("All {FINAL_WAVE} hostile waves repelled. Flank secured."),
            ACCENT_GREEN,
        ),
        MissionStatus::Failed => (
            "MISSION FAILED",
            "All friendly squads were lost in action.".to_owned(),
            ACCENT_RED,
        ),
        MissionStatus::InProgress => return,
    };

    theme::modal_backdrop(ctx, "outcome_backdrop", egui::Order::Middle);
    egui::Area::new(egui::Id::new("outcome"))
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .constrain_to(ctx.viewport_rect())
        .order(egui::Order::Foreground)
        .show(ui, |ui| {
            theme::modal_frame(accent).show(ui, |ui| {
                ui.set_width(380.0);
                // Top accent bar.
                let (bar, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(2), accent);
                ui.add_space(10.0);

                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(title)
                            .size(20.0)
                            .strong()
                            .color(accent)
                            .family(FontFamily::Monospace),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new(subtitle).size(12.5).color(TEXT_SECONDARY));
                });

                ui.add_space(14.0);

                let tile_gap = 8.0;
                let tile_w = (ui.available_width() - tile_gap * 2.0) / 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tile_gap;
                    theme::stat_tile(ui, "KILLS", &format!("{}", mission.kills), accent, tile_w);
                    theme::stat_tile(
                        ui,
                        "SURVIVORS",
                        &format!("{}/{}", mission.squads_alive, mission.squads_total),
                        ACCENT_CYAN,
                        tile_w,
                    );
                    theme::stat_tile(
                        ui,
                        "TOTAL XP",
                        &format!("{}", research.total_xp),
                        ACCENT_AMBER,
                        tile_w,
                    );
                });

                ui.add_space(16.0);

                ui.vertical_centered(|ui| {
                    if theme::action_button(
                        ui,
                        "PLAY AGAIN [R]",
                        accent,
                        true,
                        Vec2::new(190.0, 34.0),
                    )
                    .clicked()
                    {
                        restart_writer.write(RestartMission);
                    }
                });
            });
        });
}

fn branch_accent(branch: usize) -> Color32 {
    match branch {
        research::VHF => ACCENT_CYAN,
        research::UHF => ACCENT_GREEN,
        research::HF => ACCENT_AMBER,
        research::SATCOM => ACCENT_ORANGE,
        research::LTE => Color32::from_rgb(96, 165, 250),
        research::EW_SENSORS => ACCENT_PURPLE,
        _ => ACCENT_CYAN,
    }
}

/// The research-tree modal (issue #2): dimmed scrim, 2×3 Communications
/// cards with segmented level bars, connected Services pipeline, and
/// live battalion stat chips.
fn research_modal(
    ui: &mut egui::Ui,
    research: &ResearchState,
    buy_comms_writer: &mut MessageWriter<BuyCommsUpgrade>,
    buy_service_writer: &mut MessageWriter<BuyService>,
    research_writer: &mut MessageWriter<ToggleResearchModal>,
) {
    // Header.
    ui.horizontal(|ui| {
        let (bar, _) = ui.allocate_exact_size(Vec2::new(4.0, 26.0), Sense::hover());
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), ACCENT_AMBER);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                RichText::new("RESEARCH TREE")
                    .size(16.0)
                    .strong()
                    .color(TEXT_PRIMARY)
                    .family(FontFamily::Monospace),
            );
            ui.label(
                RichText::new("Upgrades apply globally to the entire battalion")
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if theme::action_button(
                ui,
                "CLOSE [ESC]",
                TEXT_SECONDARY,
                false,
                Vec2::new(92.0, 26.0),
            )
            .clicked()
            {
                research_writer.write(ToggleResearchModal);
            }
            theme::status_pill(
                ui,
                &format!("TOTAL {} XP", research.total_xp),
                TEXT_SECONDARY,
                BG_CARD,
                BORDER_SUBTLE,
            );
            theme::status_pill(
                ui,
                &format!("{} XP AVAILABLE", research.xp),
                ACCENT_AMBER,
                with_alpha(ACCENT_AMBER, 30),
                with_alpha(ACCENT_AMBER, 130),
            );
        });
    });

    ui.add_space(12.0);
    theme::section_header(
        ui,
        "COMMUNICATIONS",
        ACCENT_CYAN,
        Some("6 BRANCHES · LV 1–3"),
    );

    ui.columns_const(|[left, right]| {
        for i in 0..3 {
            comms_card(left, research, buy_comms_writer, i);
        }
        for i in 3..6 {
            comms_card(right, research, buy_comms_writer, i);
        }
    });

    ui.add_space(10.0);
    theme::section_header(
        ui,
        "SERVICES PIPELINE",
        ACCENT_GREEN,
        Some("SEQUENTIAL · LV 1–5"),
    );

    // Connected 5-step horizontal pipeline.
    let gap = 6.0;
    let node_w = (ui.available_width() - gap * 4.0) / 5.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (idx, name) in research::SERVICES.iter().enumerate() {
            let level = idx as u8 + 1;
            let owned = research.services >= level;
            let is_next = research.services + 1 == level;
            let (accent, fill, status_label) = if owned {
                (ACCENT_GREEN, with_alpha(ACCENT_GREEN, 24), "OWNED")
            } else if is_next {
                (ACCENT_AMBER, with_alpha(ACCENT_AMBER, 20), "NEXT")
            } else {
                (TEXT_MUTED, BG_CARD, "LOCKED")
            };
            theme::card_frame(fill, with_alpha(accent, if is_next { 160 } else { 85 })).show(
                ui,
                |ui| {
                    ui.set_width((node_w - 22.0).max(80.0));
                    ui.set_min_height(64.0);
                    ui.horizontal(|ui| {
                        theme::status_pill(
                            ui,
                            &format!("LV{level}"),
                            accent,
                            with_alpha(accent, 28),
                            with_alpha(accent, 110),
                        );
                        ui.label(
                            RichText::new(status_label)
                                .size(9.0)
                                .strong()
                                .color(accent)
                                .family(FontFamily::Monospace),
                        );
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(*name)
                            .size(11.5)
                            .strong()
                            .color(if owned || is_next {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            }),
                    );
                    ui.label(
                        RichText::new(research::service_effect(level))
                            .size(9.5)
                            .color(TEXT_SECONDARY),
                    );
                },
            );
        }
    });

    ui.add_space(8.0);
    let next = research.services + 1;
    ui.horizontal(|ui| {
        if next <= 5 {
            let cost = research::service_cost(next);
            let affordable = research.xp >= cost;
            ui.add_enabled_ui(affordable, |ui| {
                let label = format!(
                    "UNLOCK LV{next}: {}  ·  {cost} XP",
                    research::SERVICES[(next - 1) as usize]
                );
                if theme::action_button(ui, label, ACCENT_AMBER, affordable, Vec2::new(260.0, 28.0))
                    .clicked()
                {
                    buy_service_writer.write(BuyService);
                }
            });
            if !affordable {
                ui.label(
                    RichText::new(format!("Need {} more XP", cost - research.xp))
                        .size(10.5)
                        .color(TEXT_MUTED)
                        .family(FontFamily::Monospace),
                );
            }
        } else {
            theme::status_pill(
                ui,
                "ALL SERVICES UNLOCKED",
                ACCENT_GREEN,
                with_alpha(ACCENT_GREEN, 28),
                with_alpha(ACCENT_GREEN, 120),
            );
        }
    });

    ui.add_space(12.0);
    theme::section_header(ui, "BATTALION TELEMETRY", ACCENT_CYAN, None);
    let jam_pct = if research.jam_immune() {
        "100%"
    } else if research.jam_resistant() {
        "50%"
    } else {
        "0%"
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        stat_chip(
            ui,
            "LINK",
            &format!("{:.0}m", research.link_range()),
            ACCENT_CYAN,
        );
        stat_chip(
            ui,
            "SENSOR",
            &format!("{:.0}m", research.sensor_range()),
            ACCENT_PURPLE,
        );
        stat_chip(
            ui,
            "ATK RNG",
            &format!("{:.1}m", research.squad_attack_range()),
            ACCENT_ORANGE,
        );
        stat_chip(
            ui,
            "DMG",
            &format!("{}", research.squad_damage()),
            ACCENT_AMBER,
        );
        stat_chip(
            ui,
            "ROF",
            &format!("{:.1}s", research.attack_cooldown()),
            TEXT_PRIMARY,
        );
        stat_chip(
            ui,
            "SPEED",
            &format!("{:.1}", 6.0 + research.squad_speed_bonus()),
            ACCENT_GREEN,
        );
        stat_chip(ui, "JAM RES", jam_pct, ACCENT_GREEN);
    });
}

fn stat_chip(ui: &mut egui::Ui, key: &str, value: &str, color: Color32) {
    Frame::new()
        .fill(BG_CARD)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 5))
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(
                    RichText::new(key)
                        .size(9.5)
                        .color(TEXT_MUTED)
                        .family(FontFamily::Monospace),
                );
                ui.label(
                    RichText::new(value)
                        .size(11.5)
                        .strong()
                        .color(color)
                        .family(FontFamily::Monospace),
                );
            });
        });
}

/// One Communications card: accent border, name, painted level pips,
/// effect text, and modern upgrade action button.
fn comms_card(
    ui: &mut egui::Ui,
    research: &ResearchState,
    buy_comms_writer: &mut MessageWriter<BuyCommsUpgrade>,
    branch: usize,
) {
    let name = research::COMMS_BRANCHES[branch];
    let lvl = research.level(branch);
    let maxed = lvl >= research::COMMS_MAX_LEVEL;
    let next = lvl + 1;
    let accent = branch_accent(branch);
    let cost = if maxed { 0 } else { research::comms_cost(next) };
    let affordable = !maxed && research.xp >= cost;

    let border = if maxed {
        with_alpha(ACCENT_GREEN, 120)
    } else if affordable {
        with_alpha(accent, 140)
    } else {
        BORDER_SUBTLE
    };

    theme::card_frame(BG_CARD, border).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (stripe, _) = ui.allocate_exact_size(Vec2::new(3.0, 14.0), Sense::hover());
            ui.painter()
                .rect_filled(stripe, CornerRadius::same(2), accent);
            ui.label(RichText::new(name).size(13.0).strong().color(TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("LV {lvl}/{}", research::COMMS_MAX_LEVEL))
                        .size(9.5)
                        .color(TEXT_MUTED)
                        .family(FontFamily::Monospace),
                );
                theme::level_pips(ui, lvl, research::COMMS_MAX_LEVEL, accent);
            });
        });

        ui.add_space(4.0);
        ui.label(
            RichText::new(research::branch_effect(
                branch,
                if maxed { lvl } else { next },
            ))
            .size(11.0)
            .color(TEXT_SECONDARY),
        );

        ui.add_space(6.0);
        if maxed {
            theme::status_pill(
                ui,
                "MAXED",
                ACCENT_GREEN,
                with_alpha(ACCENT_GREEN, 28),
                with_alpha(ACCENT_GREEN, 110),
            );
        } else {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(affordable, |ui| {
                    if theme::action_button(
                        ui,
                        format!("UPGRADE LV{next}  ·  {cost} XP"),
                        accent,
                        affordable,
                        Vec2::new(160.0, 24.0),
                    )
                    .clicked()
                    {
                        buy_comms_writer.write(BuyCommsUpgrade(branch));
                    }
                });
                if !affordable {
                    ui.label(
                        RichText::new(format!("-{} XP", cost - research.xp))
                            .size(10.0)
                            .color(TEXT_MUTED)
                            .family(FontFamily::Monospace),
                    );
                }
            });
        }
    });
    ui.add_space(6.0);
}
