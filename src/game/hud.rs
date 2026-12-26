//! egui HUD (GDD §5): top bar (clock/tick/speed/status), right-side
//! mission panel (objectives, squads, research, events), bottom hints,
//! and a centered outcome banner with a restart button.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui, egui::UiBuilder};

use super::enemy::{Enemy, FINAL_WAVE, WaveState};
use super::research::{self, ResearchState};
use super::sigint::{SigintState, detect_emitters};
use super::world::{FRONT_LINE_X, HQ_POS, HQNode, MAP_FEATURES, Squad};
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
        ui.heading("Squads");
        for (ent, squad, _) in &squads {
            let dead = squad.hp <= 0;
            let selected = player.selected == Some(ent);
            ui.group(|ui| {
                ui.strong(format!(
                    "{}{}",
                    squad.name,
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
                        "dmg {} · range {:.0} · speed {:.1}",
                        research.squad_damage(),
                        research.squad_attack_range(),
                        6.0 + research.squad_speed_bonus()
                    ));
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
        ui.separator();
        ui.heading("Comms / Research");
        let jam_pct = if research.jam_immune() {
            100
        } else if research.jam_resistant() {
            50
        } else {
            0
        };
        ui.monospace(format!(
            "link range {:.0} · jam resist {}% · fire cooldown {:.1}s",
            research.link_range(),
            jam_pct,
            research.attack_cooldown()
        ));
        ui.monospace(format!(
            "sensor range {:.0} · EW Sensors Lv{}",
            research.sensor_range(),
            research.level(research::EW_SENSORS)
        ));
        ui.label(format!(
            "XP: {} (earned {})",
            research.xp, research.total_xp
        ));
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .id_salt("research")
            .show(ui, |ui| {
                for (i, name) in research::COMMS_BRANCHES.iter().enumerate() {
                    let lvl = research.comms[i];
                    let cost = research::comms_cost(lvl + 1);
                    let maxed = lvl >= research::COMMS_MAX_LEVEL;
                    let label = if maxed {
                        format!(
                            "{} Lv{} (max) · {}",
                            name,
                            lvl,
                            research::branch_effect(i, lvl)
                        )
                    } else {
                        format!(
                            "{} Lv{} → {} ({} XP) · {}",
                            name,
                            lvl,
                            lvl + 1,
                            cost,
                            research::branch_effect(i, lvl + 1)
                        )
                    };
                    if maxed || research.xp < cost {
                        ui.label(&label);
                    } else if ui.button(&label).clicked() {
                        research.buy_comms(i);
                    }
                }
                let next = research.services + 1;
                if next <= 5 {
                    let cost = research::service_cost(next);
                    let label = format!(
                        "Service Lv{}: {} ({} XP) · {}",
                        next,
                        research::SERVICES[(next - 1) as usize],
                        cost,
                        research::service_effect(next)
                    );
                    if research.xp < cost {
                        ui.label(&label);
                    } else if ui.button(&label).clicked() {
                        research.buy_service();
                    }
                } else {
                    ui.label("Services: max level");
                }
            });
        ui.separator();
        ui.heading("Map — NATO eastern flank");
        ui.monospace(format!(
            "Front line at x {:.0} · HQ west at ({:.0}, {:.0}) · waves enter from the east",
            FRONT_LINE_X, HQ_POS.x, HQ_POS.z
        ));
        for feature in MAP_FEATURES {
            let side = if feature.pos.x < FRONT_LINE_X {
                "NATO"
            } else {
                "east of front line"
            };
            ui.monospace(format!(
                "{} ({}) — x {:.0}, z {:.0}",
                feature.name,
                side,
                feature.pos.x,
                feature.pos.z
            ));
        }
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
        ui.monospace("WASD/arrows pan · scroll/Q-E zoom · Z/X rotate · middle-drag pan · click squad to select, click ground to move · Space pause · R restart · Esc deselect · V SIGINT view");
    });

    if sigint.open && research.level(research::EW_SENSORS) > 0 {
        let squad_positions: Vec<Vec3> = squads
            .iter()
            .filter(|(_, s, _)| s.hp > 0)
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
