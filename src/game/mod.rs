//! Game plugin and top-level schedule wiring.
//! Submodules: `world` (map, buildings, squads), `camera` (pan/zoom rig),
//! `hud` (egui panels), `enemy` (enemy AI), `overlay` (comms visualization).

pub mod camera;
pub mod enemy;
pub mod hud;
pub mod overlay;
pub mod research;
pub mod world;

use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>()
            .init_resource::<MissionState>()
            .init_resource::<research::ResearchState>()
            .init_resource::<enemy::WaveState>()
            .init_resource::<camera::CameraRig>()
            .add_systems(
                Startup,
                (
                    world::setup_lighting,
                    world::spawn_sun,
                    camera::setup_camera,
                    world::spawn_map,
                    world::spawn_squads,
                    enemy::spawn_enemies,
                ),
            )
            .add_systems(
                Update,
                (
                    advance_sim_clock,
                    camera::camera_control,
                    enemy::manage_waves,
                    enemy::enemy_ai,
                    enemy::resolve_combat,
                    overlay::update_comms_overlay,
                    check_mission_status,
                ),
            )
            .add_systems(EguiPrimaryContextPass, hud::hud);
    }
}

/// Deterministic simulation clock: ticks at `TICK_HZ`, pausable, speed-adjustable.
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

/// Mission state tracking for M1: win/lose conditions and objectives.
#[derive(Resource)]
pub struct MissionState {
    pub status: MissionStatus,
    pub squads_alive: usize,
    pub squads_total: usize,
    pub enemies_alive: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MissionStatus {
    InProgress,
    Success,
    Failed,
}

impl Default for MissionState {
    fn default() -> Self {
        Self {
            status: MissionStatus::InProgress,
            squads_alive: 0,
            squads_total: 0,
            enemies_alive: 0,
        }
    }
}

fn check_mission_status(
    mut mission: ResMut<MissionState>,
    mut research: ResMut<research::ResearchState>,
    wave: Res<enemy::WaveState>,
    squads: Query<&world::Squad>,
    enemies: Query<&enemy::Enemy>,
) {
    if mission.status != MissionStatus::InProgress {
        return;
    }

    let alive_squads = squads.iter().filter(|s| s.hp > 0).count();
    let alive_enemies = enemies.iter().filter(|e| e.hp > 0).count();
    mission.squads_alive = alive_squads;
    mission.enemies_alive = alive_enemies;

    if mission.squads_total == 0 {
        mission.squads_total = squads.iter().count();
    }

    // Fail condition: all squads eliminated.
    if alive_squads == 0 {
        mission.status = MissionStatus::Failed;
        return;
    }

    // Success condition: final wave cleared (M3: survive all waves).
    if wave.wave >= enemy::FINAL_WAVE && alive_enemies == 0 {
        mission.status = MissionStatus::Success;
        if !research.end_xp_granted {
            research.end_xp_granted = true;
            research.grant_xp(alive_squads as u32 * research::XP_PER_SURVIVING_SQUAD);
        }
    }
}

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
