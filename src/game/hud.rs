//! egui HUD (GDD §5): top bar (clock/tick/speed/status, SIGINT and
//! Research buttons), right-side mission panel (objectives, squads,
//! map, events), bottom hints, a centered research-tree modal
//! (issue #2 — buying happens there, not in the right panel), and
//! a centered outcome banner with a restart button.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui, egui::UiBuilder};

use super::enemy::{Enemy, FINAL_WAVE, WaveState};
use super::research::{self, ResearchState};
use super::sigint::{SigintState, detect_emitters};
use super::world::{FRONT_LINE_X, HQ_POS, HQNode, Squad};
use super::{EventLog, MissionState, MissionStatus, RestartRequested, SimClock, TICK_HZ};

#[allow(clippy::too_many_arguments)]
pub fn hud(
    mut contexts: EguiContexts,
    mut clock: ResMut<SimClock>,
    mission: Res<MissionState>,
    log: Res<EventLog>,
    mut restart: ResMut<RestartRequested>,
    player: Res<super::player::PlayerState>,
    mut sigint: ResMut<SigintState>,
    squads: Query<(Entity, &Squad, &Transform)>,
    enemies: Query<(&Enemy, &Transform)>,
    hqs: Query<&HQNode>,
    wave: Res<WaveState>,
    mut research: ResMut<ResearchState>,
    world: Res<bevytiles::config::WorldConfig>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let mut ui = egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(ctx.viewport_rect()),
    );

    egui::Panel::top("top_bar").show(&mut ui, |ui| {
        ui.horizontal(|ui| {
            let secs = clock.tick as f64 / TICK_HZ;
            ui.monospace(format!(
                "mission {:02}:{:02}",
                (secs / 60.0) as u32,
                (secs % 60.0) as u32
            ));
            ui.monospace(format!("tick {}", clock.tick));
            ui.monospace(format!("kills {}", mission.kills));
            ui.separator();
            if ui
                .button(if clock.running { "pause" } else { "resume" })
                .clicked()
            {
                clock.running = !clock.running;
            }
            for speed in [1.0f32, 2.0, 4.0] {
                if ui
                    .selectable_label(clock.speed == speed, format!("{}x", speed as u32))
                    .clicked()
                {
                    clock.speed = speed;
                    clock.running = true;
                }
            }
            if research.level(research::EW_SENSORS) > 0 {
                if ui
                    .button(if sigint.open {
                        "SIGINT (V): open"
                    } else {
                        "SIGINT (V)"
                    })
                    .clicked()
                {
                    sigint.open = !sigint.open;
                }
            } else {
                ui.label("SIGINT locked — research EW Sensors");
            }
            ui.separator();
            if ui
                .button(if research.modal_open {
                    format!("Research (T): open · XP {}", research.xp)
                } else {
                    format!("Research (T) · XP {}", research.xp)
                })
                .clicked()
            {
                research.modal_open = !research.modal_open;
            }
            ui.separator();
            let status_color = match mission.status {
                MissionStatus::InProgress => egui::Color32::from_rgb(220, 220, 180),
                MissionStatus::Success => egui::Color32::from_rgb(120, 220, 120),
                MissionStatus::Failed => egui::Color32::from_rgb(230, 90, 80),
            };
            ui.colored_label(status_color, format!("{:?}", mission.status).to_uppercase());
            if ui.button("Restart (R)").clicked() {
                restart.0 = true;
            }
        });
    });

    egui::Panel::right("mission").show(&mut ui, |ui| {
        ui.heading("Mission");
        ui.separator();
        ui.label("Objective: Survive all waves — keep at least one squad alive. Defend the NATO eastern flank: hold west of the front line; waves enter from the east.");
        ui.monospace(format!("Wave {} / {}", wave.wave, FINAL_WAVE));
        if wave.phase == super::enemy::WavePhase::Cooldown && wave.cooldown < f32::MAX {
            ui.monospace(format!("Next wave in {:.1}s", wave.cooldown));
        }
        let ew_alive = enemies.iter().filter(|(e, _)| e.hp > 0 && e.ew).count();
        if ew_alive > 0 {
            ui.label(
                egui::RichText::new(format!(
                    "EW jammers active: {} (halves squad damage)",
                    ew_alive
                ))
                .color(egui::Color32::from_rgb(230, 90, 80)),
            );
        }
        ui.label(format!(
            "Squads alive: {}/{}",
            mission.squads_alive, mission.squads_total
        ));
        ui.label(format!("Enemies alive: {}", mission.enemies_alive));
        ui.separator();
        ui.heading("Units");
        let link_range = research.link_range();
        let sensor_positions: Vec<Vec3> = squads
            .iter()
            .filter(|(_, s, _)| s.hp > 0 && s.kind.has_sensors())
            .map(|(_, _, t)| t.translation)
            .collect();
        for (ent, squad, transform) in &squads {
            let dead = squad.hp <= 0;
            let selected = player.selected == Some(ent);
            ui.group(|ui| {
                ui.strong(format!(
                    "{} ({}){}",
                    squad.name,
                    squad.kind.label(),
                    if dead {
                        " [LOST]"
                    } else if selected {
                        " ◀ selected"
                    } else {
                        ""
                    }
                ));
                let frac = squad.hp as f32 / squad.max_hp.max(1) as f32;
                ui.add(egui::ProgressBar::new(frac.max(0.0)).text(format!(
                    "{} / {}",
                    squad.hp.max(0),
                    squad.max_hp
                )));
                if !dead {
                    ui.monospace(format!(
                        "dmg {} · range {:.0} · speed {:.1}{}",
                        squad.kind.damage(&research),
                        squad.kind.attack_range(&research),
                        squad.kind.move_speed(&research),
                        if squad.kind.has_sensors() {
                            ""
                        } else {
                            " · no sensors"
                        }
                    ));
                    if !squad.kind.has_sensors() {
                        let linked = sensor_positions
                            .iter()
                            .any(|sp| transform.translation.distance(*sp) <= link_range);
                        ui.monospace(if linked {
                            "spotter link: OK"
                        } else {
                            "spotter link: NONE (cannot fire)"
                        });
                    }
                    if let Some(dest) = squad.destination {
                        // Display relative to the anchor (game space), not user-space.
                        ui.monospace(format!(
                            "moving → ({:.0}, {:.0})",
                            dest.x - world.origin_offset.x,
                            dest.z - world.origin_offset.z
                        ));
                    } else {
                        ui.monospace("holding position");
                    }
                }
            });
            ui.add_space(4.0);
        }
        // Research buying lives in the centered research-tree modal
        // (issue #2), not here — the right panel keeps mission/squad/map
        // info only. XP is shown on the top-bar Research button.
        ui.separator();
        ui.heading("Map — NATO eastern flank");
        // Named places (Warsaw, Gdansk, ...) come from the streamed
        // background map itself, so there is no MapFeature list here
        // anymore (issue #12).
        ui.monospace(format!(
            "Front line at x {:.0} · HQ west at ({:.0}, {:.0}) · waves enter from the east",
            FRONT_LINE_X, HQ_POS.x, HQ_POS.z
        ));
        ui.separator();
        ui.heading(format!("HQ ({})", hqs.iter().count()));
        for _hq in &hqs {
            ui.monospace(format!("HQ — link range {:.0}", research.link_range()));
        }
        ui.separator();
        ui.heading("Event log");
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .id_salt("events")
            .show(ui, |ui| {
                for entry in &log.entries {
                    ui.monospace(entry);
                }
            });
    });

    egui::Panel::bottom("hints").show(&mut ui, |ui| {
        ui.monospace("WASD/arrows pan · scroll/Q-E zoom · Z/X rotate · middle-drag pan · click squad to select, click ground to move · Space pause · R restart · Esc deselect · V SIGINT view · T research tree");
    });

    // Research-tree modal (issue #2): centered on the full viewport,
    // on top of the panels. Buying happens only here; the right panel
    // keeps mission / squad / map info. Ground clicks are blocked while
    // it is open (see player::handle_input), so it behaves like a modal.
    // `constrain_to(viewport_rect)` is what makes the anchor center on
    // the screen: without it the anchor centers in `content_rect` (the
    // viewport minus the top/right/bottom panels), which is shifted
    // left/up by those panels.
    if research.modal_open {
        egui::Area::new(egui::Id::new("research_modal"))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .constrain_to(ctx.viewport_rect())
            .order(egui::Order::Foreground)
            .show(&ui, |ui| {
                ui.set_max_width(760.0);
                research_modal(ui, &mut research);
            });
    }

    if sigint.open && research.level(research::EW_SENSORS) > 0 {
        let squad_positions: Vec<Vec3> = squads
            .iter()
            .filter(|(_, s, _)| s.hp > 0 && s.kind.has_sensors())
            .map(|(_, _, t)| t.translation)
            .collect();
        let enemy_list: Vec<(Vec3, bool, u32)> = enemies
            .iter()
            .filter(|(e, _)| e.hp > 0)
            .map(|(e, t)| (t.translation, e.ew, e.wave))
            .collect();
        let reports = detect_emitters(&squad_positions, &enemy_list, research.sensor_range());
        egui::Area::new(egui::Id::new("sigint"))
            .anchor(egui::Align2::LEFT_BOTTOM, [8.0, 40.0])
            .show(&ui, |ui| {
                ui.heading("SIGINT — emitters");
                ui.monospace(format!(
                    "{} emitters detected · sensor range {:.0} · V to close",
                    reports.len(),
                    research.sensor_range()
                ));
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .id_salt("sigint_emitters")
                    .show(ui, |ui| {
                        for r in &reports {
                            ui.monospace(format!(
                                "{} W{} · {:.0}° · {:.0}m · {} dBm · {:.0} MHz{}",
                                if r.is_jammer { "JAMMER" } else { "EMITTER" },
                                r.wave,
                                r.bearing_deg,
                                r.distance,
                                r.signal_dbm,
                                r.frequency_mhz,
                                if r.is_jammer { " ⚠" } else { "" }
                            ));
                            let bar = (((r.signal_dbm + 80.0) / 60.0 * 20.0) as usize).clamp(0, 20);
                            ui.monospace(format!("{} {}", "█".repeat(bar), "·".repeat(20 - bar)));
                        }
                        if reports.is_empty() {
                            ui.monospace("No emitters in sensor range.");
                        }
                    });
            });
    }

    match mission.status {
        MissionStatus::Success => {
            egui::Area::new(egui::Id::new("outcome"))
                .anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0])
                .show(&ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.heading(
                        egui::RichText::new("MISSION SUCCESS")
                            .color(egui::Color32::from_rgb(140, 230, 140)),
                    );
                    ui.label(format!(
                        "Survived all {} waves — {} kills.",
                        FINAL_WAVE, mission.kills
                    ));
                    if ui.button("Restart (R)").clicked() {
                        restart.0 = true;
                    }
                });
        }
        MissionStatus::Failed => {
            egui::Area::new(egui::Id::new("outcome"))
                .anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0])
                .show(&ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.heading(
                        egui::RichText::new("MISSION FAILED")
                            .color(egui::Color32::from_rgb(240, 90, 80)),
                    );
                    ui.label("All squads lost.");
                    if ui.button("Restart (R)").clicked() {
                        restart.0 = true;
                    }
                });
        }
        _ => {}
    }
}

/// The research-tree modal (issue #2): a centered card layout —
/// Communications as level-pipped cards in two columns, Services as a
/// sequential chain with a single "buy next" button, and the derived
/// battalion stats underneath. All buying goes through
/// `ResearchState::buy_comms` / `buy_service`, so the modal is the
/// only research UI.
fn research_modal(ui: &mut egui::Ui, research: &mut ResearchState) {
    ui.horizontal(|ui| {
        ui.heading("Research Tree");
        ui.add_space(12.0);
        ui.strong(format!(
            "XP: {} · earned {}",
            research.xp, research.total_xp
        ));
        if ui.button("Close (Esc)").clicked() {
            research.modal_open = false;
        }
    });
    ui.separator();
    ui.label(
        "Research is global: buying a node upgrades the whole battalion at once. T toggles this modal; Esc closes it.",
    );

    ui.heading("Communications");
    ui.columns_const(|[left, right]| {
        for i in 0..3 {
            comms_card(left, research, i);
        }
        for i in 3..6 {
            comms_card(right, research, i);
        }
    });

    ui.separator();
    ui.heading("Services — sequential");
    ui.horizontal(|ui| {
        for (idx, name) in research::SERVICES.iter().enumerate() {
            let level = idx as u8 + 1;
            let owned = research.services >= level;
            let is_next = research.services + 1 == level;
            ui.group(|ui| {
                let (text, color) = if owned {
                    (
                        format!("✓ {level}. {name}"),
                        egui::Color32::from_rgb(120, 220, 120),
                    )
                } else if is_next {
                    (
                        format!("{level}. {name} — next"),
                        egui::Color32::from_rgb(220, 220, 180),
                    )
                } else {
                    (
                        format!("{level}. {name}"),
                        egui::Color32::from_rgb(150, 150, 150),
                    )
                };
                ui.colored_label(color, text);
                ui.monospace(match (owned, is_next) {
                    (true, _) => format!("Owned — {}", research::service_effect(level)),
                    (false, true) => format!("Next — {}", research::service_effect(level)),
                    _ => research::service_effect(level).to_owned(),
                });
            });
        }
    });
    let next = research.services + 1;
    if next <= 5 {
        let cost = research::service_cost(next);
        let affordable = research.xp >= cost;
        ui.add_enabled_ui(affordable, |ui| {
            if ui
                .button(format!(
                    "Buy Service Lv{}: {} — {} XP · {}",
                    next,
                    research::SERVICES[(next - 1) as usize],
                    cost,
                    research::service_effect(next)
                ))
                .clicked()
            {
                research.buy_service();
            }
        });
        if !affordable {
            ui.monospace(format!("Need {} XP (have {})", cost, research.xp));
        }
    } else {
        ui.label("Services: max level");
    }

    ui.separator();
    ui.heading("Current battalion stats");
    let jam_pct = if research.jam_immune() {
        100
    } else if research.jam_resistant() {
        50
    } else {
        0
    };
    ui.monospace(format!(
        "link range {:.0} · jam resist {}% · fire cooldown {:.1}s · sensor range {:.0} · EW Sensors Lv{}",
        research.link_range(),
        jam_pct,
        research.attack_cooldown(),
        research.sensor_range(),
        research.level(research::EW_SENSORS)
    ));
    ui.monospace(format!(
        "attack range {:.0} · damage {} · speed {:.1}",
        research.squad_attack_range(),
        research.squad_damage(),
        6.0 + research.squad_speed_bonus()
    ));
}

/// One Communications card: name, level pips, current/next effect, and a
/// single upgrade button (disabled when unaffordable or maxed).
fn comms_card(ui: &mut egui::Ui, research: &mut ResearchState, branch: usize) {
    let name = research::COMMS_BRANCHES[branch];
    let lvl = research.level(branch);
    let maxed = lvl >= research::COMMS_MAX_LEVEL;
    let next = lvl + 1;
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.strong(name);
            ui.add_space(8.0);
            ui.monospace(format!(
                "{} {}",
                "●".repeat(lvl as usize),
                "○".repeat((research::COMMS_MAX_LEVEL - lvl) as usize)
            ));
        });
        if lvl > 0 {
            ui.monospace(format!("Now: {}", research::branch_effect(branch, lvl)));
        } else {
            ui.monospace("No effect yet");
        }
        if !maxed {
            ui.monospace(format!(
                "Next Lv{}: {}",
                next,
                research::branch_effect(branch, next)
            ));
        }
        if maxed {
            ui.label("MAX — fully researched");
        } else {
            let cost = research::comms_cost(next);
            let affordable = research.xp >= cost;
            ui.add_enabled_ui(affordable, |ui| {
                if ui
                    .button(format!("Upgrade to Lv{} — {} XP", next, cost))
                    .clicked()
                {
                    research.buy_comms(branch);
                }
            });
            if !affordable {
                ui.monospace(format!("Need {} XP (have {})", cost, research.xp));
            }
        }
    });
    ui.add_space(6.0);
}
