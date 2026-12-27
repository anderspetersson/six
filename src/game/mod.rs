//! Game plugin and top-level schedule wiring.
//! Submodules: `world` (map, buildings, squads), `camera` (pan/zoom rig),
//! `hud` (egui panels), `enemy` (enemy AI), `overlay` (comms visualization).

pub mod camera;
pub mod effects;
pub mod enemy;
pub mod hud;
pub mod icons;
pub mod overlay;
pub mod player;
pub mod research;
pub mod sigint;
pub mod terrain;
pub mod world;

use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>()
            .init_resource::<MissionState>()
            .init_resource::<EventLog>()
            .init_resource::<RestartRequested>()
            .init_resource::<player::PlayerState>()
            .init_resource::<research::ResearchState>()
            .init_resource::<sigint::SigintState>()
            .init_resource::<enemy::WaveState>()
            .init_resource::<camera::CameraRig>()
            // Real terrain (issue #9): bevytiles streams height grids
            // anchored at Warsaw; the WorldConfig is inserted after the
            // plugin so it overrides the plugin's default anchor.
            .add_plugins(bevytiles::TerrainPlugin)
            .insert_resource(terrain::world_config())
            // Low-camera LOD thresholds (issue #10): the plugin's
            // defaults never subdivide below the camera's absolute
            // altitude, so the map would stay at ~6 km tiles.
            .insert_resource(terrain::streaming_config())
            // Terrain tiles (issue #11): shaded-relief topographic
            // texture instead of the plugin's satellite imagery default.
            .insert_resource(terrain::network_config())
            .add_systems(
                Startup,
                (
                    // Icons are built first: every spawn below reads
                    // the IconSet resource, so the chain guarantees order.
                    icons::build_icon_set,
                    world::setup_lighting,
                    world::spawn_sun,
                    camera::setup_camera,
                    world::spawn_map,
                    world::spawn_decorations,
                    world::spawn_squads,
                    enemy::spawn_enemies,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    advance_sim_clock,
                    camera::camera_control,
                    player::move_squads,
                    enemy::manage_waves,
                    enemy::enemy_ai,
                    // Runs after the XZ movers above so every unit's Y
                    // tracks the terrain surface.
                    terrain::anchor_to_terrain,
                    enemy::resolve_combat,
                ),
            )
            // Split into a second call: Bevy's system-tuple limit is 8,
            // and the movement/anchoring above must run first.
            .add_systems(
                Update,
                (
                    overlay::update_comms_overlay,
                    effects::update_effects,
                    restart_mission,
                    check_mission_status,
                ),
            )
            .add_systems(
                Update,
                (
                    sigint::toggle_sigint_view,
                    sigint::update_sigint_overlay,
                    research::toggle_research_modal,
                ),
            )
            .add_systems(
                PostUpdate,
                player::handle_input.after(bevy::transform::TransformSystems::Propagate),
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
    pub kills: u32,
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
            kills: 0,
        }
    }
}

/// Short event feed shown in the HUD (kills, losses, wave warnings).
#[derive(Resource, Default)]
pub struct EventLog {
    pub entries: Vec<String>,
}

impl EventLog {
    pub fn push(&mut self, entry: String) {
        self.entries.push(entry);
        if self.entries.len() > 8 {
            self.entries.remove(0);
        }
    }
}

/// Set by the HUD restart button or the `R` key; consumed by `restart_mission`.
#[derive(Resource, Default)]
pub struct RestartRequested(pub bool);

/// Restart the mission from scratch (R key or HUD button).
#[allow(clippy::too_many_arguments)]
fn restart_mission(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut requested: ResMut<RestartRequested>,
    mut clock: ResMut<SimClock>,
    mut mission: ResMut<MissionState>,
    mut research: ResMut<research::ResearchState>,
    mut wave: ResMut<enemy::WaveState>,
    mut player: ResMut<player::PlayerState>,
    mut sigint: ResMut<sigint::SigintState>,
    mut log: ResMut<EventLog>,
    icons: Res<icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
    squads: Query<Entity, With<world::Squad>>,
    enemies: Query<Entity, With<enemy::Enemy>>,
    effects: Query<Entity, With<effects::Effect>>,
    // Overlay markers are rebuilt (despawned) every frame by
    // `overlay::update_comms_overlay`, so they need no cleanup here.
    // (Icons are cached in `IconSet` at startup, so respawning needs
    // no asset parameters — this stays within Bevy's 16-param cap.)
) {
    if !keyboard.just_pressed(KeyCode::KeyR) && !requested.0 {
        return;
    }
    requested.0 = false;
    *clock = SimClock::default();
    *mission = MissionState::default();
    *research = research::ResearchState::default();
    *wave = enemy::WaveState::default();
    *player = player::PlayerState::default();
    *sigint = sigint::SigintState::default();
    log.entries.clear();
    log.push("Mission restarted — Wave 1 incoming".into());
    for ent in squads.iter() {
        commands.entity(ent).despawn();
    }
    for ent in enemies.iter() {
        commands.entity(ent).despawn();
    }
    for ent in effects.iter() {
        commands.entity(ent).despawn();
    }
    world::spawn_squads_inner(&mut commands, &icons, &world);
    enemy::spawn_wave(&mut commands, &icons, &world, 1);
}

fn check_mission_status(
    mut mission: ResMut<MissionState>,
    mut log: ResMut<EventLog>,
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
        log.push("Mission failed — all squads lost".into());
        return;
    }

    // Success condition: final wave cleared (M3: survive all waves).
    if wave.wave >= enemy::FINAL_WAVE && alive_enemies == 0 {
        mission.status = MissionStatus::Success;
        log.push(format!(
            "Mission success — {} kills, {} squads survived",
            mission.kills, alive_squads
        ));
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
