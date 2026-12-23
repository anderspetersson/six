//! egui HUD for M1 (GDD §5): top bar (clock/tick/speed/status), right-side
//! mission panel (objectives, squads, enemies), bottom hints.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui, egui::UiBuilder};

use super::enemy::{Enemy, FINAL_WAVE, WaveState};
use super::research::{self, ResearchState};
use super::world::Squad;
use super::{MissionState, MissionStatus, SimClock, TICK_HZ};

pub fn hud(
    mut contexts: EguiContexts,
    mut clock: ResMut<SimClock>,
    mission: Res<MissionState>,
    squads: Query<&Squad>,
    enemies: Query<&Enemy>,
    wave: Res<WaveState>,
    mut research: ResMut<ResearchState>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let mut ui = egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(ctx.viewport_rect()),
    );

    // Top bar: mission clock, tick, pause/speed, status.
    egui::Panel::top("top_bar").show(&mut ui, |ui| {
        ui.horizontal(|ui| {
            let secs = clock.tick as f64 / TICK_HZ;
            ui.monospace(format!(
                "mission {:02}:{:02}",
                (secs / 60.0) as u32,
                (secs % 60.0) as u32
            ));
            ui.monospace(format!("tick {}", clock.tick));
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
            ui.separator();
            let status_color = match mission.status {
                MissionStatus::InProgress => egui::Color32::from_rgb(220, 220, 180),
                MissionStatus::Success => egui::Color32::from_rgb(120, 220, 120),
                MissionStatus::Failed => egui::Color32::from_rgb(230, 90, 80),
            };
            ui.colored_label(status_color, format!("{:?}", mission.status).to_uppercase());
        });
    });

    // Right panel: objectives + squads + enemies.
    egui::Panel::right("mission").show(&mut ui, |ui| {
        ui.heading("Mission");
        ui.separator();
        ui.label("Objective:");
        ui.monospace(format!("Survive {} waves", FINAL_WAVE));
        ui.label(format!("Wave {} / {}", wave.wave, FINAL_WAVE));
        if wave.phase == super::enemy::WavePhase::Cooldown && wave.cooldown < f32::MAX {
            ui.monospace(format!("Next wave in {:.1}s", wave.cooldown));
        }
        let ew_alive = enemies.iter().filter(|e| e.hp > 0 && e.ew).count();
        if ew_alive > 0 {
            ui.label(
                egui::RichText::new(format!("EW units active: {}", ew_alive))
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
        egui::ScrollArea::vertical()
            .id_salt("squads")
            .show(ui, |ui| {
                for squad in &squads {
                    ui.group(|ui| {
                        let dead = squad.hp <= 0;
                        ui.strong(format!(
                            "{}{}",
                            squad.name,
                            if dead { " [LOST]" } else { "" }
                        ));
                        let frac = squad.hp as f32 / squad.max_hp as f32;
                        ui.add(egui::ProgressBar::new(frac.max(0.0)).text(format!(
                            "{} / {}",
                            squad.hp.max(0),
                            squad.max_hp
                        )));
                    });
                    ui.add_space(4.0);
                }
            });
        ui.separator();
        ui.heading("Research");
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
                        format!("{} Lv{} (max)", name, lvl)
                    } else {
                        format!("{} Lv{} → {} ({} XP)", name, lvl, lvl + 1, cost)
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
                        "Service Lv{}: {} ({} XP)",
                        next,
                        research::SERVICES[(next - 1) as usize],
                        cost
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
        ui.heading("Enemies");
        egui::ScrollArea::vertical()
            .id_salt("enemies")
            .show(ui, |ui| {
                for enemy in &enemies {
                    ui.group(|ui| {
                        ui.strong(format!("Enemy (hp {}/{})", enemy.hp.max(0), enemy.max_hp));
                    });
                }
            });
    });

    // Bottom hints.
    egui::Panel::bottom("hints").show(&mut ui, |ui| {
        ui.monospace("WASD/arrows pan · scroll or Q/E zoom · Space pause");
    });

    // Outcome banner.
    match mission.status {
        MissionStatus::Success => {
            egui::Area::new(egui::Id::new("outcome"))
                .anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0])
                .show(&mut ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.heading(
                        egui::RichText::new("MISSION SUCCESS")
                            .color(egui::Color32::from_rgb(140, 230, 140)),
                    );
                    ui.label(format!("Survived all {} waves.", FINAL_WAVE));
                });
        }
        MissionStatus::Failed => {
            egui::Area::new(egui::Id::new("outcome"))
                .anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0])
                .show(&mut ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.heading(
                        egui::RichText::new("MISSION FAILED")
                            .color(egui::Color32::from_rgb(240, 90, 80)),
                    );
                    ui.label("All squads lost.");
                });
        }
        _ => {}
    }
}
