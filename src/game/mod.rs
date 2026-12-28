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
pub mod theme;
pub mod world;

use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;

pub struct GamePlugin;

/// Ordered phases within `Update` so input, mission lifecycle, terrain
/// anchoring, and overlays run deterministically each frame. The simulation
/// itself (wave spawning, movement, combat, effects, and the tick counter)
/// runs in `FixedUpdate` at `TICK_HZ` and is gated by `State<MissionStatus>`
/// and `Time<Virtual>`; rendering helpers stay in `Update` so they keep
/// running while the mission is paused or finished.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameSet {
    Input,
    Lifecycle,
    Terrain,
    Overlay,
}

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimClock>()
            .init_resource::<MissionState>()
            .init_resource::<EventLog>()
            .init_resource::<player::PlayerState>()
            .init_resource::<research::ResearchState>()
            .init_resource::<sigint::SigintState>()
            .init_resource::<enemy::WaveState>()
            .init_resource::<camera::CameraRig>()
            .init_resource::<overlay::OverlayPool>()
            .init_state::<MissionStatus>()
            .add_message::<RestartMission>()
            // Fixed-step simulation tick: one step per `TICK_HZ` of virtual
            // time. Pause and speed are handled by `Time<Virtual>`.
            .insert_resource(Time::<Fixed>::from_hz(TICK_HZ))
            .add_systems(
                FixedUpdate,
                (
                    enemy::manage_waves,
                    player::move_squads,
                    enemy::enemy_ai,
                    enemy::resolve_combat,
                    effects::update_effects,
                    advance_sim_clock,
                )
                    .chain()
                    .run_if(in_state(MissionStatus::InProgress)),
            )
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
                    // Asset sets are built first: every spawn below reads
                    // them, so the chain guarantees order.
                    icons::build_icon_set,
                    effects::build_effect_assets,
                    overlay::build_overlay_assets,
                    world::setup_lighting,
                    world::spawn_sun,
                    camera::setup_camera,
                    world::spawn_map,
                    world::spawn_squads,
                    enemy::spawn_enemies,
                )
                    .chain(),
            )
            .configure_sets(
                Update,
                (GameSet::Input, GameSet::Lifecycle, GameSet::Terrain, GameSet::Overlay)
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    toggle_pause,
                    sigint::toggle_sigint_view,
                    research::toggle_research_modal,
                    camera::camera_control,
                )
                    .chain()
                    .in_set(GameSet::Input),
            )
            // `restart_mission` runs before `check_mission_status` so the
            // freshly reset mission is not immediately re-evaluated against
            // the old squads (their despawn commands have not flushed yet).
            .add_systems(
                Update,
                (restart_mission, check_mission_status.run_if(in_state(MissionStatus::InProgress)))
                    .chain()
                    .in_set(GameSet::Lifecycle),
            )
            .add_systems(Update, terrain::anchor_to_terrain.in_set(GameSet::Terrain))
            .add_systems(
                Update,
                (
                    overlay::update_comms_overlay,
                    sigint::update_sigint_overlay,
                )
                    .chain()
                    .in_set(GameSet::Overlay),
            )
            .add_systems(
                PostUpdate,
                player::handle_input.after(bevy::transform::TransformSystems::Propagate),
            )
            .add_systems(EguiPrimaryContextPass, hud::hud);
    }
}

/// Simulation tick counter, advanced once per `FixedUpdate` step.
/// Pause and speed are handled by `Time<Virtual>`, not here.
#[derive(Resource, Default)]
pub struct SimClock {
    pub tick: u64,
}

/// Simulation tick rate in Hz.
pub const TICK_HZ: f64 = 10.0;

/// Mission outcome, tracked as a Bevy `State` so the `FixedUpdate`
/// simulation chain can be gated with `in_state` and the HUD can read
/// the current status via `State<MissionStatus>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, States)]
pub enum MissionStatus {
    #[default]
    InProgress,
    Success,
    Failed,
}

/// Mission counters for M1: win/lose conditions and objectives. The
/// outcome itself lives in `State<MissionStatus>`.
#[derive(Resource)]
pub struct MissionState {
    pub squads_alive: usize,
    pub squads_total: usize,
    pub enemies_alive: usize,
    pub kills: u32,
}

impl Default for MissionState {
    fn default() -> Self {
        Self {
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

/// Message requesting a full mission restart (HUD button or `R` key).
/// `restart_mission` drains it in `Update`; the HUD and keyboard handlers
/// only write the message.
#[derive(Debug, Clone, Copy, Message)]
pub struct RestartMission;

/// Pause / resume the simulation by toggling `Time<Virtual>` (Space key).
/// The `FixedUpdate` chain is gated on `in_state(MissionStatus::InProgress)`
/// and runs at `TICK_HZ`, so pausing `Time<Virtual>` freezes the simulation
/// without freezing rendering or the HUD.
fn toggle_pause(mut time: ResMut<Time<Virtual>>, keyboard: Res<ButtonInput<KeyCode>>) {
    if keyboard.just_pressed(KeyCode::Space) {
        time.toggle();
    }
}

/// Restart the mission from scratch (R key or HUD button).
/// Reads `RestartMission` messages and resets the mission state; a
/// pending `NextState` of `InProgress` restores the simulation gate.
#[allow(clippy::too_many_arguments)]
fn restart_mission(
    mut commands: Commands,
    mut messages: MessageReader<RestartMission>,
    mut clock: ResMut<SimClock>,
    mut mission: ResMut<MissionState>,
    mut research: ResMut<research::ResearchState>,
    mut wave: ResMut<enemy::WaveState>,
    mut player: ResMut<player::PlayerState>,
    mut sigint: ResMut<sigint::SigintState>,
    mut log: ResMut<EventLog>,
    mut next_state: ResMut<NextState<MissionStatus>>,
    icons: Res<icons::IconSet>,
    world: Res<bevytiles::config::WorldConfig>,
    squads: Query<Entity, With<world::Squad>>,
    enemies: Query<Entity, With<enemy::Enemy>>,
    effects: Query<Entity, With<effects::Effect>>,
    // Overlay pool entries are updated/hidden in place every frame by
    // `overlay::update_comms_overlay`; SIGINT uses Gizmos with no entities.
    // (Icons are cached in `IconSet` at startup, so respawning needs
    // no asset parameters — this stays within Bevy's 16-param cap.)
) {
    if messages.is_empty() {
        return;
    }
    // Drain all queued requests; a single restart is enough.
    messages.clear();
    *clock = SimClock::default();
    *mission = MissionState::default();
    *research = research::ResearchState::default();
    *wave = enemy::WaveState::default();
    *player = player::PlayerState::default();
    *sigint = sigint::SigintState::default();
    log.entries.clear();
    log.push("Mission restarted — Wave 1 incoming".into());
    next_state.set_if_different(MissionStatus::InProgress);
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

/// Evaluate win/lose conditions once per `Update`, gated on
/// `in_state(MissionStatus::InProgress)` so a finished mission is not
/// re-evaluated. State changes go through `NextState`, which applies
/// before `FixedUpdate`, so the simulation gate flips on the next frame.
fn check_mission_status(
    mut mission: ResMut<MissionState>,
    mut log: ResMut<EventLog>,
    mut research: ResMut<research::ResearchState>,
    mut next_state: ResMut<NextState<MissionStatus>>,
    wave: Res<enemy::WaveState>,
    squads: Query<&world::Squad>,
    enemies: Query<&enemy::Enemy>,
) {
    let alive_squads = squads.iter().filter(|s| s.hp > 0).count();
    let alive_enemies = enemies.iter().filter(|e| e.hp > 0).count();
    mission.squads_alive = alive_squads;
    mission.enemies_alive = alive_enemies;

    if mission.squads_total == 0 {
        mission.squads_total = squads.iter().count();
    }

    // Fail condition: all squads eliminated.
    if alive_squads == 0 {
        next_state.set_if_different(MissionStatus::Failed);
        log.push("Mission failed — all squads lost".into());
        return;
    }

    // Success condition: final wave cleared (M3: survive all waves).
    if wave.wave >= enemy::FINAL_WAVE && alive_enemies == 0 {
        next_state.set_if_different(MissionStatus::Success);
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

/// Advance the tick counter once per `FixedUpdate` step. `Time<Virtual>`
/// handles pause and speed; this only counts fixed steps.
fn advance_sim_clock(mut clock: ResMut<SimClock>) {
    clock.tick += 1;
}
