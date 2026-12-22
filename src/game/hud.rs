//! egui HUD: top bar (clock/tick/speed), right-side squad list, control hints.
//! M1 replaces the placeholder panels with the full HUD (GDD §2, §5, §6).

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui, egui::UiBuilder};

use super::world::Squad;
use super::{TICK_HZ, SimClock};

pub fn hud(
    mut contexts: EguiContexts,
    mut clock: ResMut<SimClock>,
    squads: Query<&Squad>,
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
            ui.monospace("M0 prototype — 3 squads, no enemy AI");
        });
    });

    egui::Panel::right("squads").show(&mut ui, |ui| {
        ui.heading("Squads");
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for squad in &squads {
                ui.group(|ui| {
                    ui.strong(squad.name);
                    let frac = squad.hp as f32 / squad.max_hp as f32;
                    ui.add(

                        egui::ProgressBar::new(frac)
                            .text(format!("{} / {}", squad.hp, squad.max_hp)),
                    );
                });
                ui.add_space(4.0);
            }
        });
    });

    egui::Panel::bottom("hints").show(&mut ui, |ui| {
        ui.monospace("WASD/arrows pan · scroll or Q/E zoom · Space pause");
    });
}
