//! Game plugin and top-level schedule wiring.
//! Submodules: `world` (map, buildings, squads), `camera` (pan/zoom rig),
//! `hud` (egui panels). Later milestones add `sim` (fixed-tick rules) and
//! `net` (graph + signal sim).

pub mod camera;
pub mod hud;
pub mod world;

use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>()
            .init_resource::<camera::CameraRig>()
            .add_systems(
                Startup,
                (
                    world::setup_lighting,
                    world::spawn_sun,
                    camera::setup_camera,
                    world::spawn_map,
                    world::spawn_squads,
                ),
            )
            .add_systems(
                Update,
                (
                    advance_sim_clock,
                    camera::camera_control,
                ),
            )
            .add_systems(EguiPrimaryContextPass, hud::hud);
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
