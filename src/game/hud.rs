//! Modern tactical C2 HUD (GDD §5, issue #15):
//! - Top command bar: centered wave indicator and right aligned playback,
//!   SIGINT, and Research controls.
//! - Left unit rail with clickable unit icons and selected-unit details,
//!   plus a bottom-left color-coded event log.
//! - Persistent right-side unit production panel and top-bar income controls.
//! - Startup and pause menus share a complete keyboard and mouse controls list.
//! - Centered Research Tree modal over a dimmed scrim with 2×3 card grid
//!   and connected sequential Services pipeline.
//! - Floating SIGINT panel with RF spectrum analyzer strip and signal meters.
//! - Dramatic mission outcome modal card on Victory / Defeat.

use bevy::prelude::*;
use bevy_egui::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, Frame, Margin, Pos2, Rect, RichText,
    Sense, Stroke, UiBuilder, Vec2,
};
use bevy_egui::{EguiContexts, EguiTextureHandle};

use super::economy::{self, EconomyState};
use super::enemy::{FINAL_WAVE, WavePhase, WaveState};
use super::player::PlayerState;
use super::research::{self, ResearchState};
use super::sigint::{SigintState, detect_emitters};
use super::tactical::{RosterState, TacticalState};
use super::theme::{self, *};
use super::world::UnitKind;
use super::{
    BuyResearch, BuyUnit, EventLog, GameScreen, MapId, MapSelection, MissionState, MissionStatus,
    ResearchPurchase, RestartMission, SelectSquad, SetBudgetSplit, SetSpeed, ToggleBudgetPopup,
    ToggleResearchModal, ToggleSigint, ToggleSimulationPause,
};

const TOP_BAR_CONTROL_HEIGHT: f32 = 28.0;
const RESEARCH_MODAL_CONTENT_MIN_HEIGHT: f32 = 460.0;

/// Build the shared HUD `Ui`: applied theme and a full-viewport builder.
/// Returns `None` when the egui context is unavailable.
fn hud_ui(contexts: &mut EguiContexts) -> Option<egui::Ui> {
    let Ok(ctx) = contexts.ctx_mut() else {
        return None;
    };
    theme::apply_theme(ctx);
    let viewport = ctx.viewport_rect();
    Some(egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(viewport),
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn hud_top_bar(
    mut contexts: EguiContexts,
    screen: Res<State<GameScreen>>,
    time: Res<Time<Virtual>>,
    mut pause_writer: MessageWriter<ToggleSimulationPause>,
    mut speed_writer: MessageWriter<SetSpeed>,
    mut sigint_writer: MessageWriter<ToggleSigint>,
    mut research_writer: MessageWriter<ToggleResearchModal>,
    sigint: Res<SigintState>,
    wave: Res<WaveState>,
    research: Res<ResearchState>,
    economy: Res<EconomyState>,
    mut budget_toggle_writer: MessageWriter<ToggleBudgetPopup>,
    mut budget_writer: MessageWriter<SetBudgetSplit>,
) {
    if *screen.get() == GameScreen::MainMenu {
        return;
    }
    // The HUD only reads state and writes messages (issue #19): every
    // action — pause, speed, SIGINT/research toggles, purchases, and
    // squad selection — goes through a `MessageWriter`, never a
    // `ResMut` on gameplay resources. Split into three sub-systems
    // so each stays within Bevy's 16-parameter cap.
    let Some(mut ui) = hud_ui(&mut contexts) else {
        return;
    };
    draw_top_bar(
        &mut ui,
        screen.get(),
        &time,
        &wave,
        &sigint,
        &research,
        &economy,
        &mut budget_toggle_writer,
        &mut budget_writer,
        &mut pause_writer,
        &mut speed_writer,
        &mut sigint_writer,
        &mut research_writer,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn hud_side_panel(
    mut contexts: EguiContexts,
    screen: Res<State<GameScreen>>,
    log: Res<EventLog>,
    mut select_writer: MessageWriter<SelectSquad>,
    player: Res<PlayerState>,
    research: Res<ResearchState>,
    tactical: Res<TacticalState>,
    roster: Res<RosterState>,
    icons: Res<super::icons::IconSet>,
) {
    if *screen.get() == GameScreen::MainMenu {
        return;
    }
    let unit_icons = UnitUiIcons {
        infantry: std::array::from_fn(|i| {
            contexts.add_image(EguiTextureHandle::Weak(icons.infantry[i].icon_handle().id()))
        }),
        mortar: contexts.add_image(EguiTextureHandle::Weak(icons.mortar.icon_handle().id())),
        artillery: contexts.add_image(EguiTextureHandle::Weak(icons.artillery.icon_handle().id())),
    };
    let Some(ui) = hud_ui(&mut contexts) else {
        return;
    };
    draw_unit_rail(
        &ui,
        &player,
        &tactical,
        &roster,
        &research,
        unit_icons,
        &mut select_writer,
    );
    draw_event_log(&ui, &log);
}

pub fn hud_production_panel(
    mut contexts: EguiContexts,
    screen: Res<State<GameScreen>>,
    economy: Res<EconomyState>,
    icons: Res<super::icons::IconSet>,
    mut buy_writer: MessageWriter<BuyUnit>,
) {
    if *screen.get() == GameScreen::MainMenu {
        return;
    }
    let unit_icons = UnitUiIcons {
        infantry: std::array::from_fn(|i| {
            contexts.add_image(EguiTextureHandle::Weak(icons.infantry[i].icon_handle().id()))
        }),
        mortar: contexts.add_image(EguiTextureHandle::Weak(icons.mortar.icon_handle().id())),
        artillery: contexts.add_image(EguiTextureHandle::Weak(icons.artillery.icon_handle().id())),
    };
    let Some(ui) = hud_ui(&mut contexts) else {
        return;
    };
    let viewport = ui.ctx().viewport_rect();
    egui::Area::new(egui::Id::new("unit_production"))
        .anchor(Align2::RIGHT_TOP, [-12.0, 54.0])
        .order(egui::Order::Middle)
        .constrain_to(viewport)
        .show(&ui, |ui| {
            theme::floating_panel_frame(ACCENT_GREEN).show(ui, |ui| {
                // Two columns of the same width as the old single column.
                ui.set_width(440.0);
                ui.label(
                    RichText::new("UNIT PRODUCTION")
                        .size(11.0)
                        .strong()
                        .color(TEXT_PRIMARY)
                        .family(FontFamily::Monospace),
                );
                ui.add_space(8.0);
                ui.columns(2, |columns| {
                    production_row(
                        &mut columns[0],
                        UnitKind::Infantry,
                        unit_icons,
                        &economy,
                        &mut buy_writer,
                    );
                    production_row(
                        &mut columns[1],
                        UnitKind::Mortar,
                        unit_icons,
                        &economy,
                        &mut buy_writer,
                    );
                });
                ui.columns(2, |columns| {
                    production_row(
                        &mut columns[0],
                        UnitKind::Artillery,
                        unit_icons,
                        &economy,
                        &mut buy_writer,
                    );
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
pub fn hud_panels(
    mut contexts: EguiContexts,
    screen: Res<State<GameScreen>>,
    mut next_screen: ResMut<NextState<GameScreen>>,
    mut map_selection: ResMut<MapSelection>,
    mission: Res<MissionState>,
    mut restart_writer: MessageWriter<RestartMission>,
    mut sigint_writer: MessageWriter<ToggleSigint>,
    mut research_writer: MessageWriter<ToggleResearchModal>,
    mut buy_research_writer: MessageWriter<BuyResearch>,
    sigint: Res<SigintState>,
    research: Res<ResearchState>,
    economy: Res<EconomyState>,
    tactical: Res<TacticalState>,
    status: Res<State<MissionStatus>>,
    mut exit_writer: MessageWriter<AppExit>,
) {
    let Some(ui) = hud_ui(&mut contexts) else {
        return;
    };
    let viewport = ui.ctx().viewport_rect();

    if *screen.get() == GameScreen::MainMenu {
        draw_game_menu(
            ui.ctx(),
            &ui,
            GameScreen::MainMenu,
            &mut map_selection,
            &mut next_screen,
            &mut restart_writer,
            &mut exit_writer,
        );
        return;
    }

    // Floating SIGINT panel (issue #1): bottom-left tactical RF analyzer.
    // Drawn before modals so any open modal backdrop dims it cleanly.
    // Sensor positions and live enemies come from the `TacticalState`
    // snapshot, not fresh queries.
    if sigint.open && research.level(research::CommsBranch::EwSensors) > 0 {
        let reports = detect_emitters(
            &tactical.sensor_positions,
            &tactical.enemies,
            tactical.sensor_range,
        );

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
        theme::modal_backdrop(ui.ctx(), "research_backdrop", egui::Order::Middle);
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
                        &economy,
                        &mut buy_research_writer,
                        &mut research_writer,
                    );
                });
            });
    }

    // Mission outcome overlay.
    if *status.get() != MissionStatus::InProgress {
        draw_outcome_modal(ui.ctx(), &ui, &mission, &economy, &status, &mut restart_writer);
    }

    if *screen.get() != GameScreen::Playing {
        draw_game_menu(
            ui.ctx(),
            &ui,
            *screen.get(),
            &mut map_selection,
            &mut next_screen,
            &mut restart_writer,
            &mut exit_writer,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_top_bar(
    ui: &mut egui::Ui,
    screen: &GameScreen,
    time: &Time<Virtual>,
    wave: &WaveState,
    sigint: &SigintState,
    research: &ResearchState,
    economy: &EconomyState,
    budget_toggle_writer: &mut MessageWriter<ToggleBudgetPopup>,
    budget_writer: &mut MessageWriter<SetBudgetSplit>,
    pause_writer: &mut MessageWriter<ToggleSimulationPause>,
    speed_writer: &mut MessageWriter<SetSpeed>,
    sigint_writer: &mut MessageWriter<ToggleSigint>,
    research_writer: &mut MessageWriter<ToggleResearchModal>,
) {
    let wave_text = if wave.phase == WavePhase::Cooldown {
        format!("NEXT WAVE IN {:.1}s", wave.cooldown.max(0.0))
    } else {
        format!("WAVE {} / {}", wave.wave, FINAL_WAVE)
    };
    egui::Panel::top("top_bar")
        .show_separator_line(false)
        .frame(theme::top_bar_frame())
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let money_label =
                    format!("${:.0}", economy.research_funds + economy.production_funds);
                let money_button = theme::fixed_action_button(
                    ui,
                    money_label,
                    ACCENT_GREEN,
                    economy.budget_popup_open,
                    Vec2::new(120.0, TOP_BAR_CONTROL_HEIGHT),
                )
                .on_hover_text("Open income split controls");
                if money_button.clicked() {
                    budget_toggle_writer.write(ToggleBudgetPopup);
                }

                let running = *screen == GameScreen::Playing && !time.is_paused();
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    Frame::new()
                        .fill(BG_CARD)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(2, 2))
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                ui.spacing_mut().button_padding.y = 2.0;
                                for speed in [4.0f32, 2.0, 1.0] {
                                    let selected =
                                        running && (time.relative_speed() - speed).abs() < 0.01;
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
                                    .stroke(Stroke::new(
                                        1.0,
                                        if selected {
                                            with_alpha(ACCENT_CYAN, 170)
                                        } else {
                                            Color32::TRANSPARENT
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(4))
                                    // The frame adds 2 px of stroke and 4 px of vertical
                                    // margin, matching the 28 px toolbar controls.
                                    .min_size(Vec2::new(30.0, TOP_BAR_CONTROL_HEIGHT - 6.0));
                                    if ui
                                        .add_sized(
                                            Vec2::new(30.0, TOP_BAR_CONTROL_HEIGHT - 6.0),
                                            btn,
                                        )
                                        .clicked()
                                    {
                                        speed_writer.write(SetSpeed(speed));
                                    }
                                }

                                let pause_button = ui
                                    .add_sized(
                                        Vec2::new(30.0, TOP_BAR_CONTROL_HEIGHT - 6.0),
                                        egui::Button::new(" ")
                                            .fill(if running {
                                                Color32::TRANSPARENT
                                            } else {
                                                with_alpha(ACCENT_CYAN, 52)
                                            })
                                            .stroke(Stroke::new(
                                                1.0,
                                                if running {
                                                    Color32::TRANSPARENT
                                                } else {
                                                    with_alpha(ACCENT_CYAN, 170)
                                                },
                                            ))
                                            .corner_radius(CornerRadius::same(4))
                                            .min_size(Vec2::new(
                                                30.0,
                                                TOP_BAR_CONTROL_HEIGHT - 6.0,
                                            )),
                                    )
                                    .on_hover_text(if running {
                                        "Pause simulation"
                                    } else {
                                        "Resume simulation"
                                    });
                                let icon_color = if !running
                                    || pause_button.is_pointer_button_down_on()
                                    || pause_button.hovered()
                                {
                                    Color32::WHITE
                                } else {
                                    TEXT_SECONDARY
                                };
                                let center = pause_button.rect.center();
                                if running {
                                    for x_offset in [-3.0, 3.0] {
                                        ui.painter().rect_filled(
                                            egui::Rect::from_center_size(
                                                center + Vec2::new(x_offset, 0.0),
                                                Vec2::new(2.0, 8.0),
                                            ),
                                            CornerRadius::same(1),
                                            icon_color,
                                        );
                                    }
                                } else {
                                    ui.painter().add(egui::Shape::convex_polygon(
                                        vec![
                                            center + Vec2::new(-3.5, -4.5),
                                            center + Vec2::new(-3.5, 4.5),
                                            center + Vec2::new(4.5, 0.0),
                                        ],
                                        icon_color,
                                        Stroke::NONE,
                                    ));
                                }
                                if pause_button.clicked() {
                                    pause_writer.write(ToggleSimulationPause);
                                }
                            });
                        });

                    // The button keeps research progress visible while the tree is closed.
                    let research_progress = research.progress();
                    let research_label = research_progress.map_or_else(
                        || format!("RESEARCH [T]  ${:.0}", economy.research_funds.floor()),
                        |progress| format!("RESEARCH [T] {:.0}%", progress * 100.0),
                    );
                    if theme::fixed_action_button(
                        ui,
                        research_label,
                        ACCENT_AMBER,
                        research.modal_open,
                        Vec2::new(134.0, TOP_BAR_CONTROL_HEIGHT),
                    )
                    .on_hover_text(research_progress.map_or_else(
                        || "Open research tree".to_owned(),
                        |progress| format!("Research in progress: {:.0}%", progress * 100.0),
                    ))
                    .clicked()
                    {
                        research_writer.write(ToggleResearchModal);
                    }

                    // SIGINT button or compact locked indicator.
                    if research.level(research::CommsBranch::EwSensors) > 0 {
                        if theme::fixed_action_button(
                            ui,
                            "SIGINT [V]",
                            ACCENT_PURPLE,
                            sigint.open,
                            Vec2::new(82.0, TOP_BAR_CONTROL_HEIGHT),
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
            let center = ui.max_rect().center();
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                wave_text,
                egui::FontId::new(12.0, FontFamily::Monospace),
                ACCENT_AMBER,
            );
        });

    if economy.budget_popup_open {
        egui::Area::new(egui::Id::new("budget_split_popup"))
            .anchor(Align2::LEFT_TOP, [12.0, 48.0])
            .order(egui::Order::Foreground)
            .show(ui, |ui| {
                theme::floating_panel_frame(ACCENT_GREEN).show(ui, |ui| {
                    ui.set_width(254.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("INCOME ALLOCATION")
                                .size(11.0)
                                .strong()
                                .color(TEXT_PRIMARY)
                                .family(FontFamily::Monospace),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                budget_toggle_writer.write(ToggleBudgetPopup);
                            }
                        });
                    });
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new("Split automatic income between production and research.")
                            .size(9.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(7.0);
                    let mut production_percent = economy.production_percent;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("PRODUCTION  {}%", production_percent))
                                .size(10.0)
                                .strong()
                                .color(ACCENT_GREEN)
                                .family(FontFamily::Monospace),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("RESEARCH  {}%", 100 - production_percent))
                                    .size(10.0)
                                    .strong()
                                    .color(ACCENT_CYAN)
                                    .family(FontFamily::Monospace),
                            );
                        });
                    });
                    let slider = ui.add(
                        egui::Slider::new(&mut production_percent, 0..=100)
                            .show_value(false)
                            .trailing_fill(true),
                    );
                    if slider.changed() {
                        budget_writer.write(SetBudgetSplit(production_percent));
                    }
                });
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_unit_rail(
    ui: &egui::Ui,
    player: &PlayerState,
    tactical: &TacticalState,
    roster: &RosterState,
    research: &ResearchState,
    icons: UnitUiIcons,
    select_writer: &mut MessageWriter<SelectSquad>,
) {
    egui::Area::new(egui::Id::new("unit_rail"))
        .anchor(Align2::LEFT_TOP, [12.0, 54.0])
        .order(egui::Order::Middle)
        .show(ui, |ui| {
            theme::floating_panel_frame(ACCENT_GREEN).show(ui, |ui| {
                ui.set_width(232.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("FRIENDLY FORCE")
                            .size(10.5)
                            .strong()
                            .color(TEXT_SECONDARY)
                            .family(FontFamily::Monospace),
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        theme::status_pill(
                            ui,
                            &format!("{} LIVE", roster.entries.iter().filter(|e| !e.dead).count()),
                            ACCENT_GREEN,
                            with_alpha(ACCENT_GREEN, 24),
                            with_alpha(ACCENT_GREEN, 100),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    for (kind, short_name) in [
                        (UnitKind::Infantry, "INF"),
                        (UnitKind::Mortar, "MRT"),
                        (UnitKind::Artillery, "ART"),
                    ] {
                        let color = unit_color(kind);
                        let count = roster
                            .entries
                            .iter()
                            .filter(|entry| !entry.dead && entry.kind == kind)
                            .count();
                        theme::status_pill(
                            ui,
                            &format!("{short_name} {count}"),
                            color,
                            with_alpha(color, 24),
                            with_alpha(color, 100),
                        );
                    }
                });

                let mut live_entries: Vec<_> = roster.entries.iter().filter(|e| !e.dead).collect();
                // Keep support units at the top so Mortar and Artillery remain
                // visible before infantry as the roster grows.
                live_entries.sort_by_key(|entry| {
                    let kind_order = match entry.kind {
                        UnitKind::Mortar => 0,
                        UnitKind::Artillery => 1,
                        UnitKind::Infantry => 2,
                    };
                    (kind_order, entry.id)
                });

                if live_entries.is_empty() {
                    ui.label(
                        RichText::new("No units deployed")
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                }

                for entry in &live_entries {
                    let selected = player.selected == Some(entry.entity);
                    if roster_row(ui, entry, selected, icons) {
                        select_writer.write(SelectSquad(entry.entity));
                    }
                }
            });
        });

    let Some(entry) = roster
        .entries
        .iter()
        .find(|entry| !entry.dead && player.selected == Some(entry.entity))
    else {
        return;
    };
    let linked = tactical.linked_sensor(entry.entity, entry.position);
    let mut comms_peers: Vec<(String, f32, Vec3, bool)> = tactical
        .squads
        .iter()
        .filter(|squad| squad.entity != entry.entity)
        .filter_map(|squad| {
            let distance = entry.position.distance(squad.position);
            (tactical.link_range > 0.0
                && distance <= tactical.link_range
                && !tactical.link_jammed(entry.position, squad.position))
            .then(|| {
                (
                    format!("{} {}", squad.name, squad.id),
                    distance,
                    squad.position,
                    true,
                )
            })
        })
        .collect();
    comms_peers.extend(
        tactical
            .hq_positions
            .iter()
            .enumerate()
            .filter_map(|(idx, pos)| {
                let distance = entry.position.distance(*pos);
                (tactical.link_range > 0.0
                    && distance <= tactical.link_range
                    && !tactical.link_jammed(entry.position, *pos))
                    .then(|| (format!("HQ {}", idx + 1), distance, *pos, false))
            }),
    );
    comms_peers.sort_by(|a, b| a.1.total_cmp(&b.1));

    let sensed_contacts = tactical
        .enemies
        .iter()
        .filter(|enemy| entry.position.distance(enemy.position) <= tactical.sensor_contact_range)
        .count();
    let jammed_peer_in_range = tactical.link_range > 0.0
        && (tactical
            .squads
            .iter()
            .filter(|squad| squad.entity != entry.entity)
            .any(|squad| {
                entry.position.distance(squad.position) <= tactical.link_range
                    && tactical.link_jammed(entry.position, squad.position)
            })
            || tactical.hq_positions.iter().any(|pos| {
                entry.position.distance(*pos) <= tactical.link_range
                    && tactical.link_jammed(entry.position, *pos)
            }));
    let device_researched = research.link_range() > 0.0;
    let voice_device = voice_comms_device(research);
    egui::Area::new(egui::Id::new("selected_unit_detail"))
        .anchor(Align2::LEFT_TOP, [280.0, 54.0])
        .order(egui::Order::Middle)
        .show(ui, |ui| {
            theme::floating_panel_frame(unit_color(entry.kind)).show(ui, |ui| {
                ui.set_width(232.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new((
                        icons.for_unit(entry.kind, entry.id),
                        Vec2::splat(34.0),
                    )));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("{} {}", entry.name, entry.id))
                                .size(11.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(if linked {
                                "SENSOR LINK OK"
                            } else {
                                "SENSOR LOCAL"
                            })
                            .size(9.0)
                            .color(if linked { ACCENT_GREEN } else { ACCENT_AMBER })
                            .family(FontFamily::Monospace),
                        );
                    });
                });
                ui.add_space(3.0);
                theme::hp_bar(ui, entry.hp, entry.max_hp, 10.0);
                ui.label(
                    RichText::new(format!(
                        "DMG {}  ·  RNG {:.0}  ·  SPD {:.1}",
                        entry.kind.damage(research),
                        entry.kind.attack_range(research),
                        entry.kind.move_speed(research)
                    ))
                    .size(9.0)
                    .color(TEXT_SECONDARY)
                    .family(FontFamily::Monospace),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("SENSORS")
                        .size(9.0)
                        .strong()
                        .color(TEXT_SECONDARY)
                        .family(FontFamily::Monospace),
                );
                for sensor in research.sensor_equipment() {
                    ui.label(
                        RichText::new(sensor)
                            .size(8.5)
                            .color(TEXT_SECONDARY)
                            .family(FontFamily::Monospace),
                    );
                }
                ui.add_space(2.0);
                ui.label(
                    RichText::new("COMMUNICATION DEVICES")
                        .size(9.0)
                        .strong()
                        .color(TEXT_SECONDARY)
                        .family(FontFamily::Monospace),
                );
                let communication_devices = research.communication_devices();
                if communication_devices.is_empty() {
                    ui.label(
                        RichText::new("No comms devices researched")
                            .size(8.5)
                            .color(TEXT_MUTED)
                            .family(FontFamily::Monospace),
                    );
                } else {
                    for device in communication_devices {
                        ui.label(
                            RichText::new(device)
                                .size(8.5)
                                .color(TEXT_SECONDARY)
                                .family(FontFamily::Monospace),
                        );
                    }
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new("COMMUNICATIONS")
                        .size(9.0)
                        .strong()
                        .color(TEXT_SECONDARY)
                        .family(FontFamily::Monospace),
                );
                if comms_peers.is_empty() {
                    let no_link_status = if jammed_peer_in_range {
                        "NO LINK · EW JAMMED"
                    } else {
                        "NO LINK · OUT OF RANGE"
                    };
                    ui.label(
                        RichText::new(no_link_status)
                            .size(8.5)
                            .color(ACCENT_AMBER)
                            .family(FontFamily::Monospace),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(76.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (peer_name, _, peer_position, is_squad) in &comms_peers {
                                ui.label(
                                    RichText::new(format!("{peer_name} · {voice_device} · VOICE"))
                                        .size(8.5)
                                        .color(ACCENT_GREEN)
                                        .family(FontFamily::Monospace),
                                );
                                let digital_fires_active = *is_squad
                                    && research.services >= 4
                                    && tactical.enemies.iter().any(|enemy| {
                                        super::enemy::can_engage_enemy(
                                            entry.kind,
                                            entry.position,
                                            enemy.position,
                                            entry.kind.attack_range(research),
                                            tactical.sensor_contact_range,
                                            &[*peer_position],
                                            tactical.link_range,
                                        ) == Some(true)
                                    });
                                if digital_fires_active {
                                    ui.label(
                                        RichText::new(format!(
                                            "  {peer_name} · {} · DIGITAL FIRES",
                                            digital_fires_comms_device(research)
                                        ))
                                        .size(8.0)
                                        .color(ACCENT_CYAN)
                                        .family(FontFamily::Monospace),
                                    );
                                }
                            }
                        });
                }
                if sensed_contacts > 0 {
                    let contact_status = if comms_peers.is_empty() {
                        if jammed_peer_in_range {
                            "LOCAL CONTACT · EW JAMMED"
                        } else if !device_researched {
                            "LOCAL CONTACT · NO COMMS DEVICE"
                        } else {
                            "LOCAL CONTACT · OUT OF RANGE"
                        }
                    } else {
                        "LOCAL CONTACT · LINK AVAILABLE"
                    };
                    ui.label(
                        RichText::new(format!("{} · {contact_status}", sensed_contacts))
                            .size(8.0)
                            .color(if comms_peers.is_empty() {
                                ACCENT_AMBER
                            } else {
                                ACCENT_GREEN
                            })
                            .family(FontFamily::Monospace),
                    );
                }
                if matches!(entry.kind, UnitKind::Mortar | UnitKind::Artillery) {
                    let (status, color) = if entry.firing {
                        ("FIRING".to_owned(), ACCENT_ORANGE)
                    } else if entry.attack_timer > 0.0 {
                        (
                            format!("RELOADING {:.1}s", entry.attack_timer),
                            ACCENT_AMBER,
                        )
                    } else {
                        ("READY TO FIRE".to_owned(), ACCENT_GREEN)
                    };
                    ui.label(
                        RichText::new(status)
                            .size(9.0)
                            .color(color)
                            .family(FontFamily::Monospace),
                    );
                }
            });
        });
}

/// Pick the preferred voice radio from globally researched equipment. The
/// simulation currently models one aggregate comms link, so the HUD uses a
/// deterministic channel choice and favors researched anti-jam capability.
/// VHF is the baseline handset.
fn voice_comms_device(research: &ResearchState) -> &'static str {
    if research.level(research::CommsBranch::Hf) >= 3 {
        "HF"
    } else if research.level(research::CommsBranch::Vhf) >= 3 {
        "VHF"
    } else if research.level(research::CommsBranch::Hf) >= 2 {
        "HF"
    } else if research.level(research::CommsBranch::Vhf) >= 2 {
        "VHF"
    } else if research.level(research::CommsBranch::Uhf) >= 3 {
        "UHF"
    } else if research.level(research::CommsBranch::Vhf) > 0 {
        "VHF"
    } else if research.level(research::CommsBranch::Uhf) > 0 {
        "UHF"
    } else if research.level(research::CommsBranch::Hf) > 0 {
        "HF"
    } else if research.level(research::CommsBranch::Satcom) > 0 {
        "SATCOM"
    } else if research.level(research::CommsBranch::Lte) > 0 {
        "LTE"
    } else {
        "VHF"
    }
}

/// Digital Fires prefers LTE when available; otherwise it uses the
/// battalion's voice radio for the shared target report.
fn digital_fires_comms_device(research: &ResearchState) -> &'static str {
    if research.level(research::CommsBranch::Lte) > 0 {
        "LTE"
    } else {
        voice_comms_device(research)
    }
}

#[derive(Clone, Copy)]
struct UnitUiIcons {
    infantry: [egui::TextureId; 3],
    mortar: egui::TextureId,
    artillery: egui::TextureId,
}

impl UnitUiIcons {
    fn for_unit(self, kind: UnitKind, id: u32) -> egui::TextureId {
        match kind {
            UnitKind::Infantry => {
                self.infantry[(id.saturating_sub(1) as usize) % self.infantry.len()]
            }
            UnitKind::Mortar => self.mortar,
            UnitKind::Artillery => self.artillery,
        }
    }
}

fn roster_row(
    ui: &mut egui::Ui,
    entry: &super::tactical::RosterEntry,
    selected: bool,
    icons: UnitUiIcons,
) -> bool {
    let mut clicked = false;
    Frame::new()
        .fill(if selected { BG_CARD_SELECTED } else { BG_CARD })
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(5, 3))
        .stroke(Stroke::new(
            1.0,
            if selected { ACCENT_CYAN } else { BORDER_SUBTLE },
        ))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new((
                    icons.for_unit(entry.kind, entry.id),
                    Vec2::splat(30.0),
                )));
                let button = egui::Button::new(
                    RichText::new(format!("{} {}", entry.name, entry.id))
                        .size(10.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                )
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .min_size(Vec2::new(145.0, 30.0));
                clicked = ui.add(button).clicked();
            });
        });
    clicked
}

fn production_row(
    ui: &mut egui::Ui,
    kind: UnitKind,
    icons: UnitUiIcons,
    economy: &EconomyState,
    buy_writer: &mut MessageWriter<BuyUnit>,
) {
    let cost = economy::unit_cost(kind);
    let is_building = economy.pending.is_some_and(|order| order.kind == kind);
    let can_afford = economy.production_funds >= cost as f32;
    let card_disabled = !is_building && (economy.pending.is_some() || !can_afford);
    let price_unaffordable = !is_building && !can_afford;
    let can_order = economy.pending.is_none() && can_afford;
    let card = theme::card_frame(
        if card_disabled {
            theme::rgba(14, 17, 21, 245)
        } else {
            BG_CARD
        },
        if card_disabled {
            with_alpha(BORDER_SUBTLE, 90)
        } else if can_order {
            with_alpha(ACCENT_GREEN, 120)
        } else {
            BORDER_SUBTLE
        },
    )
    .show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let icon_tint = if card_disabled {
                Color32::from_gray(105)
            } else {
                Color32::WHITE
            };
            ui.add(egui::Image::new((icons.for_unit(kind, 1), Vec2::splat(38.0))).tint(icon_tint));
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(kind.label().to_uppercase())
                        .size(10.5)
                        .strong()
                        .color(if card_disabled {
                            TEXT_MUTED
                        } else {
                            TEXT_PRIMARY
                        }),
                );
                ui.label(
                    RichText::new(format!("${cost}"))
                        .size(9.0)
                        .color(if price_unaffordable {
                            ACCENT_RED
                        } else if card_disabled {
                            TEXT_MUTED
                        } else {
                            TEXT_SECONDARY
                        })
                        .family(FontFamily::Monospace),
                );
            });
            if is_building {
                let remaining = economy.pending.map_or(0.0, |order| order.remaining_seconds);
                let gap = ui.spacing().item_spacing.x;
                ui.add_space((ui.available_width() - 22.0 - gap).max(0.0));
                draw_production_spinner(ui, remaining);
            }
        });
    });
    let response = ui.interact(
        card.response.rect,
        egui::Id::new(("unit-production-card", kind.label())),
        egui::Sense::click(),
    );
    if response.hovered() && can_order {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() && can_order {
        buy_writer.write(BuyUnit(kind));
    }
    ui.add_space(3.0);
}

fn draw_production_spinner(ui: &mut egui::Ui, remaining_seconds: f32) {
    let size = 22.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let center = rect.center();
    let radius = 8.5;
    let progress = (1.0 - remaining_seconds / economy::UNIT_BUILD_TIME).clamp(0.0, 1.0);

    ui.painter().circle_stroke(
        center,
        radius,
        Stroke::new(2.5, with_alpha(ACCENT_AMBER, 48)),
    );
    if progress <= 0.0 {
        return;
    }

    let segments = (progress * 48.0).ceil().max(1.0) as usize;
    let points: Vec<_> = (0..=segments)
        .map(|step| {
            let angle = -std::f32::consts::FRAC_PI_2
                + std::f32::consts::TAU * progress * step as f32 / segments as f32;
            center + Vec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(2.5, ACCENT_AMBER)));
}

fn draw_event_log(ui: &egui::Ui, log: &EventLog) {
    egui::Area::new(egui::Id::new("event_log"))
        .anchor(Align2::LEFT_BOTTOM, [12.0, -12.0])
        .order(egui::Order::Middle)
        .show(ui, |ui| {
            theme::floating_panel_frame(ACCENT_AMBER).show(ui, |ui| {
                ui.set_width(350.0);
                theme::section_header(ui, "EVENT LOG", ACCENT_AMBER, None);
                egui::ScrollArea::vertical()
                    .max_height(110.0)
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
                                let (bar, _) =
                                    ui.allocate_exact_size(Vec2::new(2.0, 12.0), Sense::hover());
                                ui.painter().rect_filled(bar, CornerRadius::same(1), col);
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
}

fn unit_color(kind: UnitKind) -> Color32 {
    match kind {
        UnitKind::Infantry => ACCENT_CYAN,
        UnitKind::Mortar => ACCENT_AMBER,
        UnitKind::Artillery => ACCENT_ORANGE,
    }
}

fn draw_game_menu(
    ctx: &egui::Context,
    ui: &egui::Ui,
    screen: GameScreen,
    map_selection: &mut MapSelection,
    next_screen: &mut NextState<GameScreen>,
    restart_writer: &mut MessageWriter<RestartMission>,
    exit_writer: &mut MessageWriter<AppExit>,
) {
    theme::modal_backdrop(ctx, "game_menu_backdrop", egui::Order::Middle);
    egui::Area::new(egui::Id::new("game_menu"))
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .constrain_to(ctx.viewport_rect())
        .order(egui::Order::Foreground)
        .show(ui, |ui| {
            theme::modal_frame(ACCENT_CYAN).show(ui, |ui| {
                ui.set_width(500.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if screen == GameScreen::MainMenu {
                            "SIX"
                        } else {
                            "PAUSED"
                        })
                        .size(27.0)
                        .strong()
                        .color(TEXT_PRIMARY)
                        .family(FontFamily::Monospace),
                    );
                });

                let selected = map_selection.0 == Some(MapId::Finland);
                if screen == GameScreen::MainMenu {
                    ui.add_space(16.0);
                    theme::section_header(ui, "SELECT MAP", ACCENT_GREEN, Some("1 AVAILABLE"));
                    let map_card = theme::card_frame(
                        if selected { BG_CARD_SELECTED } else { BG_CARD },
                        if selected {
                            with_alpha(ACCENT_CYAN, 160)
                        } else {
                            BORDER_SUBTLE
                        },
                    )
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("◈").size(17.0).color(ACCENT_CYAN));
                            ui.vertical(|ui| {
                                ui.label(RichText::new("FINLAND").size(12.0).strong());
                                ui.label(
                                    RichText::new("Northern European operational area")
                                        .size(10.0)
                                        .color(TEXT_SECONDARY),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                theme::status_pill(
                                    ui,
                                    if selected {
                                        "SELECTED"
                                    } else {
                                        "CLICK TO SELECT"
                                    },
                                    if selected {
                                        ACCENT_GREEN
                                    } else {
                                        TEXT_SECONDARY
                                    },
                                    with_alpha(
                                        if selected { ACCENT_GREEN } else { TEXT_MUTED },
                                        28,
                                    ),
                                    with_alpha(
                                        if selected { ACCENT_GREEN } else { TEXT_MUTED },
                                        110,
                                    ),
                                );
                            });
                        });
                    });
                    if ui
                        .interact(
                            map_card.response.rect,
                            egui::Id::new("map_finland_choice"),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        map_selection.0 = Some(MapId::Finland);
                    }
                }

                ui.add_space(14.0);
                theme::section_header(ui, "CONTROLS", ACCENT_AMBER, None);
                egui::Grid::new("menu_controls")
                    .num_columns(2)
                    .spacing([12.0, 5.0])
                    .show(ui, |ui| {
                        menu_control(ui, "W A S D / ↑↓←→", "Pan camera");
                        menu_control(ui, "SCROLL / Q E", "Zoom camera");
                        ui.end_row();
                        menu_control(ui, "Z / X", "Rotate camera");
                        menu_control(ui, "LEFT CLICK", "Select / move unit");
                        ui.end_row();
                        menu_control(ui, "RIGHT CLICK", "Deselect unit");
                        menu_control(ui, "SPACE", "Pause / resume simulation");
                        menu_control(ui, "ESC", "Open / close pause menu");
                        ui.end_row();
                        menu_control(ui, "V", "SIGINT view");
                        menu_control(ui, "T", "Research tree");
                        ui.end_row();
                        menu_control(ui, "R", "Restart mission");
                        ui.end_row();
                    });

                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if screen == GameScreen::MainMenu {
                        let start = ui.add_enabled(
                            selected,
                            egui::Button::new(
                                RichText::new("START GAME").strong().color(ACCENT_GREEN),
                            )
                            .min_size(Vec2::new(170.0, 36.0)),
                        );
                        if start.clicked() {
                            restart_writer.write(RestartMission);
                            next_screen.set(GameScreen::Playing);
                        }
                        if theme::action_button(
                            ui,
                            "QUIT",
                            ACCENT_RED,
                            false,
                            Vec2::new(120.0, 36.0),
                        )
                        .clicked()
                        {
                            exit_writer.write(AppExit::Success);
                        }
                    } else {
                        if theme::action_button(
                            ui,
                            "RESUME",
                            ACCENT_GREEN,
                            false,
                            Vec2::new(112.0, 36.0),
                        )
                        .clicked()
                        {
                            next_screen.set(GameScreen::Playing);
                        }
                        if theme::action_button(
                            ui,
                            "RESTART",
                            ACCENT_AMBER,
                            false,
                            Vec2::new(112.0, 36.0),
                        )
                        .clicked()
                        {
                            restart_writer.write(RestartMission);
                            next_screen.set(GameScreen::Playing);
                        }
                        if theme::action_button(
                            ui,
                            "MAIN MENU",
                            ACCENT_CYAN,
                            false,
                            Vec2::new(122.0, 36.0),
                        )
                        .clicked()
                        {
                            next_screen.set(GameScreen::MainMenu);
                        }
                        if theme::action_button(
                            ui,
                            "QUIT TO DESKTOP",
                            ACCENT_RED,
                            false,
                            Vec2::new(150.0, 36.0),
                        )
                        .clicked()
                        {
                            exit_writer.write(AppExit::Success);
                        }
                    }
                });
            });
        });
}

fn menu_control(ui: &mut egui::Ui, keys: &str, action: &str) {
    ui.horizontal(|ui| {
        theme::status_pill(ui, keys, ACCENT_CYAN, BG_KEYCAP, BORDER_SUBTLE);
        ui.label(RichText::new(action).size(10.5).color(TEXT_SECONDARY));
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
    economy: &EconomyState,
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
                        "TOTAL INCOME",
                        &format!("${:.0}", economy.total_earned.floor()),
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

fn branch_accent(branch: research::CommsBranch) -> Color32 {
    match branch {
        research::CommsBranch::Vhf => ACCENT_CYAN,
        research::CommsBranch::Uhf => ACCENT_GREEN,
        research::CommsBranch::Hf => ACCENT_AMBER,
        research::CommsBranch::Satcom => ACCENT_ORANGE,
        research::CommsBranch::Lte => Color32::from_rgb(96, 165, 250),
        research::CommsBranch::EwSensors => ACCENT_PURPLE,
    }
}

/// The research-tree modal (issues #2 and #43): connected level nodes for
/// each communications branch and the sequential Services path.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ResearchTreeTab {
    #[default]
    Comms,
    Sensors,
    Services,
}

fn research_modal(
    ui: &mut egui::Ui,
    research: &ResearchState,
    economy: &EconomyState,
    buy_research_writer: &mut MessageWriter<BuyResearch>,
    research_writer: &mut MessageWriter<ToggleResearchModal>,
) {
    ui.set_min_height(RESEARCH_MODAL_CONTENT_MIN_HEIGHT);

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
                &format!("GENERATED ${:.0}", economy.total_earned.floor()),
                TEXT_SECONDARY,
                BG_CARD,
                BORDER_SUBTLE,
            );
            theme::status_pill(
                ui,
                &format!("RESEARCH ${:.0}", economy.research_funds.floor()),
                ACCENT_AMBER,
                with_alpha(ACCENT_AMBER, 30),
                with_alpha(ACCENT_AMBER, 130),
            );
        });
    });

    ui.add_space(10.0);
    let tab_id = egui::Id::new("research-tree-tab");
    let mut selected_tab = ui
        .ctx()
        .data(|data| data.get_temp::<ResearchTreeTab>(tab_id).unwrap_or_default());
    ui.horizontal(|ui| {
        for (tab, label, accent) in [
            (ResearchTreeTab::Comms, "COMMS", ACCENT_CYAN),
            (ResearchTreeTab::Sensors, "SENSORS", ACCENT_PURPLE),
            (ResearchTreeTab::Services, "SERVICES", ACCENT_GREEN),
        ] {
            if theme::action_button(
                ui,
                label,
                accent,
                selected_tab == tab,
                Vec2::new(112.0, 30.0),
            )
            .clicked()
            {
                selected_tab = tab;
            }
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(tab_id, selected_tab));

    ui.add_space(10.0);
    match selected_tab {
        ResearchTreeTab::Comms => draw_comms_tree(
            ui,
            research,
            economy,
            buy_research_writer,
            &[
                research::CommsBranch::Vhf,
                research::CommsBranch::Uhf,
                research::CommsBranch::Hf,
                research::CommsBranch::Satcom,
                research::CommsBranch::Lte,
            ],
        ),
        ResearchTreeTab::Sensors => {
            ui.columns(2, |columns| {
                draw_binoculars_tree(&mut columns[0], research, economy, buy_research_writer);
                draw_comms_tree(
                    &mut columns[1],
                    research,
                    economy,
                    buy_research_writer,
                    &[research::CommsBranch::EwSensors],
                );
            });
        }
        ResearchTreeTab::Services => draw_services_tree(ui, research, economy, buy_research_writer),
    }
}

/// Whether `level` is the next level to research and can be started now:
/// it is the next level, nothing is researching it, the queue is free,
/// and funds cover the cost. The single affordability gate for all trees.
fn next_level_affordable(
    research: &ResearchState,
    economy: &EconomyState,
    current: u8,
    level: u8,
    target: research::ResearchTarget,
    cost: u32,
) -> bool {
    current + 1 == level
        && research.progress_for(target).is_none()
        && research.pending.is_none()
        && economy.research_funds >= cost as f32
}

/// A vertical column: a root label at the top, then `count` level nodes
/// chained by connector lines. Shared by the binoculars and comms trees.
fn level_column(
    tree_rect: Rect,
    left: f32,
    width: f32,
    count: usize,
) -> (Rect, Vec<Rect>) {
    let root = Rect::from_min_size(
        Pos2::new(left, tree_rect.top() + 3.0),
        Vec2::new(width, 34.0),
    );
    let nodes: Vec<Rect> = (0..count)
        .map(|level_index| {
            Rect::from_min_size(
                Pos2::new(
                    left + width * 0.06,
                    root.bottom() + 10.0 + level_index as f32 * 58.0,
                ),
                Vec2::new(width * 0.88, 46.0),
            )
        })
        .collect();
    (root, nodes)
}

/// Draw the connector lines from the root through each node of a column.
fn draw_column_connectors(
    painter: &egui::Painter,
    root: Rect,
    nodes: &[Rect],
    accent: Color32,
    owned_level: u8,
) {
    let mut previous = root;
    for (level_index, node_rect) in nodes.iter().copied().enumerate() {
        let line_color = with_alpha(
            if owned_level > level_index as u8 {
                ACCENT_GREEN
            } else {
                accent
            },
            125,
        );
        painter.line_segment(
            [previous.center_bottom(), node_rect.center_top()],
            Stroke::new(1.5, line_color),
        );
        previous = node_rect;
    }
}

fn draw_binoculars_tree(
    ui: &mut egui::Ui,
    research: &ResearchState,
    economy: &EconomyState,
    buy_writer: &mut MessageWriter<BuyResearch>,
) {
    let tree_width = ui.available_width();
    let (tree_rect, _) = ui.allocate_exact_size(Vec2::new(tree_width, 230.0), Sense::hover());
    let (root, level_rects) = level_column(tree_rect, tree_rect.left(), tree_width, 2);
    let painter = ui.painter();
    draw_column_connectors(painter, root, &level_rects, ACCENT_CYAN, research.binoculars);
    paint_branch_root(ui, root, "BINOCULARS", ACCENT_CYAN);
    for (level_index, node_rect) in level_rects.into_iter().enumerate() {
        let level = level_index as u8 + 1;
        let owned = research.binoculars >= level;
        let is_next = research.binoculars + 1 == level;
        let target = research::ResearchTarget::Binoculars { level };
        let progress = research.progress_for(target);
        let cost = research::binoculars_cost(level);
        let affordable = next_level_affordable(
            research,
            economy,
            research.binoculars,
            level,
            target,
            cost,
        );
        let status = research_node_status(
            owned,
            is_next,
            affordable,
            cost as f32,
            economy,
            progress,
            research.pending.is_some(),
        );
        if paint_research_node(
            ui,
            node_rect,
            egui::Id::new(("binoculars-research-node", level)),
            &format!("LEVEL {level}"),
            binoculars_effect_short(level),
            &status,
            ACCENT_CYAN,
            owned,
            affordable,
            progress,
        ) && affordable
        {
            buy_writer.write(BuyResearch(ResearchPurchase::Binoculars));
        }
    }
}

fn draw_comms_tree(
    ui: &mut egui::Ui,
    research: &ResearchState,
    economy: &EconomyState,
    buy_research_writer: &mut MessageWriter<BuyResearch>,
    branches: &[research::CommsBranch],
) {
    let tree_width = ui.available_width();
    let column_gap = 10.0;
    let column_count = branches.len().max(1);
    let column_width = ((tree_width - column_gap * column_count.saturating_sub(1) as f32)
        / column_count as f32)
        .max(48.0);
    let content_width =
        column_width * branches.len() as f32 + column_gap * branches.len().saturating_sub(1) as f32;
    let content_left = ((tree_width - content_width) * 0.5).max(0.0);
    let (tree_rect, _) = ui.allocate_exact_size(Vec2::new(tree_width, 230.0), Sense::hover());
    let columns: Vec<(Rect, Vec<Rect>)> = (0..branches.len())
        .map(|column| {
            level_column(
                tree_rect,
                tree_rect.left() + content_left + column as f32 * (column_width + column_gap),
                column_width,
                3,
            )
        })
        .collect();
    let painter = ui.painter();
    for (column, branch) in branches.iter().copied().enumerate() {
        let (root, nodes) = &columns[column];
        draw_column_connectors(
            painter,
            *root,
            nodes,
            branch_accent(branch),
            research.level(branch),
        );
    }
    for (column, branch) in branches.iter().copied().enumerate() {
        let (root, nodes) = columns[column].clone();
        let accent = branch_accent(branch);
        paint_branch_root(ui, root, branch.label(), accent);
        let current_level = research.level(branch);
        for (level_index, node_rect) in nodes.into_iter().enumerate() {
            let level = level_index as u8 + 1;
            let owned = current_level >= level;
            let is_next = current_level + 1 == level;
            let target = research::ResearchTarget::Comms { branch, level };
            let progress = research.progress_for(target);
            let cost = research::comms_cost(level);
            let affordable = next_level_affordable(
                research,
                economy,
                current_level,
                level,
                target,
                cost,
            );
            let status = research_node_status(
                owned,
                is_next,
                affordable,
                cost as f32,
                economy,
                progress,
                research.pending.is_some(),
            );
            let effect = comms_effect_short(branch, level);
            if paint_research_node(
                ui,
                node_rect,
                egui::Id::new(("comms-research-node", branch, level)),
                &format!("LEVEL {level}"),
                &effect,
                &status,
                accent,
                owned,
                affordable,
                progress,
            ) && affordable
            {
                buy_research_writer.write(BuyResearch(ResearchPurchase::Comms(branch)));
            }
        }
    }
}

fn draw_services_tree(
    ui: &mut egui::Ui,
    research: &ResearchState,
    economy: &EconomyState,
    buy_research_writer: &mut MessageWriter<BuyResearch>,
) {
    theme::section_header(
        ui,
        "SERVICES TREE",
        ACCENT_GREEN,
        Some("SEQUENTIAL · LV 1–5"),
    );

    let service_width = ui.available_width();
    let service_gap = 6.0;
    let service_node_width = ((service_width - service_gap * 4.0) / 5.0).max(52.0);
    let service_row_height = 70.0;
    let (service_row, _) =
        ui.allocate_exact_size(Vec2::new(service_width, service_row_height), Sense::hover());
    let service_center_y = service_row.center().y;
    let service_left = (service_width - (service_node_width * 5.0 + service_gap * 4.0)) * 0.5;
    let service_rects: [Rect; 5] = std::array::from_fn(|idx| {
        Rect::from_min_size(
            Pos2::new(
                service_row.left() + service_left + idx as f32 * (service_node_width + service_gap),
                service_row.top() + 2.0,
            ),
            Vec2::new(service_node_width, service_row_height - 4.0),
        )
    });
    let painter = ui.painter();
    for pair in service_rects.windows(2) {
        painter.line_segment(
            [
                Pos2::new(pair[0].right(), service_center_y),
                Pos2::new(pair[1].left(), service_center_y),
            ],
            Stroke::new(1.5, with_alpha(ACCENT_GREEN, 110)),
        );
    }
    for (idx, node_rect) in service_rects.into_iter().enumerate() {
        let level = idx as u8 + 1;
        let owned = research.services >= level;
        let is_next = research.services + 1 == level;
        let progress = research.progress_for(research::ResearchTarget::Service { level });
        let cost = research::service_cost(level);
        let affordable = next_level_affordable(
            research,
            economy,
            research.services,
            level,
            research::ResearchTarget::Service { level },
            cost,
        );
        let status = research_node_status(
            owned,
            is_next,
            affordable,
            cost as f32,
            economy,
            progress,
            research.pending.is_some(),
        );
        let effect = service_effect_short(level);
        if paint_research_node(
            ui,
            node_rect,
            egui::Id::new(("service-research-node", level)),
            &format!("{level} {}", research::SERVICES[idx]),
            &effect,
            &status,
            ACCENT_GREEN,
            owned,
            affordable,
            progress,
        ) && affordable
        {
            buy_research_writer.write(BuyResearch(ResearchPurchase::Service));
        }
    }
}

fn research_node_status(
    owned: bool,
    is_next: bool,
    affordable: bool,
    cost: f32,
    economy: &EconomyState,
    progress: Option<f32>,
    queue_busy: bool,
) -> String {
    if let Some(progress) = progress {
        format!("RESEARCHING · {:.0}%", progress * 100.0)
    } else if owned {
        "RESEARCHED".to_owned()
    } else if affordable {
        format!("RESEARCH · ${cost:.0}")
    } else if is_next && queue_busy {
        "QUEUE BUSY".to_owned()
    } else if is_next {
        format!(
            "NEED ${:.0}",
            (cost - economy.research_funds).max(0.0).ceil()
        )
    } else {
        "LOCKED".to_owned()
    }
}

fn paint_branch_root(ui: &egui::Ui, rect: Rect, name: &str, accent: Color32) {
    let painter = ui.painter();
    let clipped = painter.with_clip_rect(rect);
    let branch_name = name.to_ascii_uppercase();
    painter.line_segment(
        [
            Pos2::new(rect.left() + 3.0, rect.center().y - 7.0),
            Pos2::new(rect.left() + 3.0, rect.center().y + 7.0),
        ],
        Stroke::new(2.5, accent),
    );
    clipped.text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        branch_name,
        egui::FontId::new(10.5, FontFamily::Monospace),
        accent,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 10.0, rect.bottom() - 2.0),
            Pos2::new(rect.right() - 3.0, rect.bottom() - 2.0),
        ],
        Stroke::new(1.0, with_alpha(accent, 85)),
    );
}

/// Short HUD wording for a comms branch level, derived from the
/// canonical `research::branch_effect` text: keep the leading stat and
/// shorten the frequency-hopping suffix.
fn comms_effect_short(branch: research::CommsBranch, level: u8) -> String {
    let full = research::branch_effect(branch, level);
    let stat = full.split(" ·").next().unwrap_or(full);
    if full.contains("frequency hopping halves") {
        format!("{stat} · freq hop")
    } else if full.contains("frequency hopping prevents") {
        format!("{stat} · fast freq hop")
    } else if full.contains("frequency hopping") {
        "Freq hopping · anti-jam".to_owned()
    } else {
        stat.to_owned()
    }
}

/// Short HUD wording for a binoculars level, derived from
/// `BINOCULARS_VISUAL_RANGE_BONUS` (6 per level).
fn binoculars_effect_short(level: u8) -> &'static str {
    match level {
        1 => "+6 visual range",
        2 => "+12 total visual range",
        _ => "",
    }
}

/// Paint and interact with a single research level card.
#[allow(clippy::too_many_arguments)]
fn paint_research_node(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    title: &str,
    effect: &str,
    status: &str,
    accent: Color32,
    owned: bool,
    affordable: bool,
    progress: Option<f32>,
) -> bool {
    let response = ui.interact(rect, id, Sense::click());
    let can_start = affordable && !owned;
    let active = can_start || progress.is_some();
    let color = if owned {
        ACCENT_GREEN
    } else if active {
        accent
    } else {
        TEXT_MUTED
    };
    let fill = if owned {
        with_alpha(ACCENT_GREEN, 24)
    } else if active {
        with_alpha(accent, 24)
    } else {
        BG_CARD
    };
    let border = if owned {
        with_alpha(ACCENT_GREEN, 155)
    } else if active {
        with_alpha(accent, 180)
    } else {
        BORDER_SUBTLE
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(if active { 1.4 } else { 1.0 }, border),
        egui::StrokeKind::Inside,
    );
    let clipped = painter.with_clip_rect(rect.shrink(5.0));
    clipped.text(
        Pos2::new(rect.left() + 7.0, rect.top() + 11.0),
        Align2::LEFT_CENTER,
        title,
        egui::FontId::new(9.0, FontFamily::Monospace),
        if active || owned {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    );
    clipped.text(
        Pos2::new(rect.left() + 7.0, rect.center().y + 1.0),
        Align2::LEFT_CENTER,
        effect,
        egui::FontId::new(8.5, FontFamily::Proportional),
        TEXT_SECONDARY,
    );
    clipped.text(
        Pos2::new(rect.left() + 7.0, rect.bottom() - 10.0),
        Align2::LEFT_CENTER,
        status,
        egui::FontId::new(8.0, FontFamily::Monospace),
        color,
    );
    if let Some(progress) = progress {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 7.0, rect.bottom() - 4.0),
            Vec2::new((rect.width() - 14.0).max(0.0), 2.0),
        );
        painter.rect_filled(bar, CornerRadius::same(1), with_alpha(accent, 45));
        painter.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(bar.width() * progress, bar.height())),
            CornerRadius::same(1),
            accent,
        );
    }

    if can_start && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
        .on_hover_text(format!("{title}\n{effect}\n{status}"))
        .clicked()
}

/// Short HUD wording for a service level, derived from the canonical
/// `research::service_effect` text (the clause after the name colon).
fn service_effect_short(level: u8) -> String {
    match level {
        2 => "Friendly positions".to_owned(),
        _ => {
            let full = research::service_effect(level);
            full.split_once(':').map_or(full, |(_, rest)| rest.trim()).to_owned()
        }
    }
}
