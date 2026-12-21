//! Game plugin and top-level schedule wiring.
//! Submodules grow here: `sim` (fixed-tick simulation), `net` (graph + signal sim),
//! `view` (world + comms overlay rendering), `hud` (egui panels).

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui, egui::UiBuilder};

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>()
            .add_systems(Startup, setup)
            .add_systems(Update, advance_sim_clock)
            .add_systems(EguiPrimaryContextPass, hud);
    }
}

/// Deterministic simulation clock: ticks at `TICK_HZ`, pausable, speed-adjustable.
/// Per the GDD (§2), the sim is a pure function of tick history; this resource
/// is its only mutable state.
#[derive(Resource)]
pub struct SimClock {
    pub tick: u64,
    pub running: bool,
    pub speed: f32,
    accumulated: f64,
}

impl Default for SimClock {
    fn default() -> Self {
        Self {
            tick: 0,
            running: true,
            speed: 1.0,
            accumulated: 0.0,
        }
    }
}

/// Simulation tick rate in Hz.
pub const TICK_HZ: f64 = 10.0;

fn advance_sim_clock(
    mut clock: ResMut<SimClock>,
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
) {
    if keyboard.just_pressed(KeyCode::Space) {
        clock.running = !clock.running;
    }
    if !clock.running {
        return;
    }
    clock.accumulated += time.delta_secs_f64() * f64::from(clock.speed) * TICK_HZ;
    let whole = clock.accumulated.floor() as u64;
    clock.accumulated -= whole as f64;
    clock.tick += whole;
}

fn setup(mut commands: Commands, mut ambient: ResMut<bevy::light::GlobalAmbientLight>) {
    ambient.brightness = 120.0;
    ambient.color = Color::srgb(0.85, 0.88, 0.92);

    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            illuminance: 1_200.0,
            contact_shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(40.0, 60.0, 25.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Angled top-down camera, ~55 deg, perspective (GDD §2 rendering).
    commands.spawn((
        Name::new("MainCamera"),
        Camera3d::default(),
        Transform::from_xyz(0.0, 40.0, 28.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Minimal HUD: top bar with tick readout, right-side contract panel placeholder.
/// Replaced by the real HUD in M1 (GDD §6).
fn hud(mut contexts: EguiContexts, clock: Res<SimClock>) {
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let mut ui = egui::Ui::new(
        ctx.clone(),
        "main".into(),
        UiBuilder::new().max_rect(ctx.viewport_rect()),
    );

    egui::Panel::top("top_bar").show(&mut ui, |ui| {
        ui.horizontal(|ui| {
            ui.monospace(format!("tick {}", clock.tick));
            ui.monospace(if clock.running {
                "running"
            } else {
                "PAUSED [space]"
            });
            ui.separator();
            ui.monospace("budget 0");
        });
    });

    egui::Panel::right("contracts").show(&mut ui, |ui| {
        ui.heading("Service contracts");
        ui.separator();
        ui.label("(none yet — M1)");
    });
}
