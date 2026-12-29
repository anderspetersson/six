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
pub mod tactical;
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
            .init_resource::<tactical::TacticalState>()
            .init_resource::<tactical::RosterState>()
            .init_state::<MissionStatus>()
            .add_message::<RestartMission>()
            .add_message::<TogglePause>()
            .add_message::<SetSpeed>()
            .add_message::<ToggleSigint>()
            .add_message::<ToggleResearchModal>()
            .add_message::<BuyCommsUpgrade>()
            .add_message::<BuyService>()
            .add_message::<SelectSquad>()
            // Fixed-step simulation tick: one step per `TICK_HZ` of virtual
            // time. Pause and speed are handled by `Time<Virtual>`.
            .insert_resource(Time::<Fixed>::from_hz(TICK_HZ))
            .add_systems(
                FixedUpdate,
                (
                    // Snapshot first: every other simulation system reads
                    // the same `TacticalState` this tick.
                    tactical::compute_tactical_state,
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
                (
                    GameSet::Input,
                    GameSet::Lifecycle,
                    GameSet::Terrain,
                    GameSet::Overlay,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    toggle_pause,
                    handle_pause,
                    handle_speed,
                    sigint::toggle_sigint_view,
                    handle_sigint_toggle,
                    research::toggle_research_modal,
                    handle_research_toggle,
                    handle_buy_comms,
                    handle_buy_service,
                    handle_select,
                    camera::camera_control,
                )
                    .chain()
                    .in_set(GameSet::Input),
            )
            // `restart_mission` runs before `check_mission_status` so the
            // freshly reset mission is not immediately re-evaluated against
            // the old squads (their despawn commands have not flushed yet).
            // `update_roster` runs before `despawn_dead` so a squad that
            // dies this frame is captured into the roster before removal;
            // both are ungated so `Dead` units are cleaned up while paused.
            .add_systems(
                Update,
                (
                    restart_mission,
                    tactical::update_roster,
                    tactical::despawn_dead,
                    check_mission_status.run_if(in_state(MissionStatus::InProgress)),
                )
                    .chain()
                    .in_set(GameSet::Lifecycle),
            )
            .add_systems(Update, terrain::anchor_to_terrain.in_set(GameSet::Terrain))
            .add_systems(
                Update,
                (overlay::update_comms_overlay, sigint::update_sigint_overlay)
                    .chain()
                    .in_set(GameSet::Overlay),
            )
            .add_systems(
                PostUpdate,
                player::handle_input.after(bevy::transform::TransformSystems::Propagate),
            )
            // HUD split into three sub-systems (each within Bevy's
            // 16-parameter cap): top bar, side panel, and floating panels.
            .add_systems(
                EguiPrimaryContextPass,
                (hud::hud_top_bar, hud::hud_side_panel, hud::hud_panels).chain(),
            );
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
#[derive(Resource, Default)]
pub struct MissionState {
    pub squads_alive: usize,
    pub squads_total: usize,
    pub enemies_alive: usize,
    pub kills: u32,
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

/// HUD request to toggle the simulation pause (`Time<Virtual>`).
#[derive(Debug, Clone, Copy, Message)]
pub struct TogglePause;

/// HUD request to set the simulation speed (and unpause).
#[derive(Debug, Clone, Copy, Message)]
pub struct SetSpeed(pub f32);

/// HUD request to toggle the SIGINT view.
#[derive(Debug, Clone, Copy, Message)]
pub struct ToggleSigint;

/// HUD request to toggle the research-tree modal.
#[derive(Debug, Clone, Copy, Message)]
pub struct ToggleResearchModal;

/// HUD request to buy one level of a communications branch.
#[derive(Debug, Clone, Copy, Message)]
pub struct BuyCommsUpgrade(pub usize);

/// HUD request to buy the next service level.
#[derive(Debug, Clone, Copy, Message)]
pub struct BuyService;

/// HUD request to select a squad (roster card click).
#[derive(Debug, Clone, Copy, Message)]
pub struct SelectSquad(pub Entity);

/// Apply a `TogglePause` message: pause/resume `Time<Virtual>`.
fn handle_pause(mut time: ResMut<Time<Virtual>>, mut messages: MessageReader<TogglePause>) {
    for _ in messages.read() {
        time.toggle();
    }
}

/// Apply a `SetSpeed` message: set `Time<Virtual>` speed and unpause.
fn handle_speed(mut time: ResMut<Time<Virtual>>, mut messages: MessageReader<SetSpeed>) {
    for speed in messages.read() {
        time.set_relative_speed(speed.0);
        time.unpause();
    }
}

/// Apply a `ToggleSigint` message.
fn handle_sigint_toggle(
    mut state: ResMut<sigint::SigintState>,
    mut messages: MessageReader<ToggleSigint>,
) {
    for _ in messages.read() {
        state.open = !state.open;
    }
}

/// Apply a `ToggleResearchModal` message.
fn handle_research_toggle(
    mut research: ResMut<research::ResearchState>,
    mut messages: MessageReader<ToggleResearchModal>,
) {
    for _ in messages.read() {
        research.modal_open = !research.modal_open;
    }
}

/// Apply a `BuyCommsUpgrade` message.
fn handle_buy_comms(
    mut research: ResMut<research::ResearchState>,
    mut messages: MessageReader<BuyCommsUpgrade>,
) {
    for upgrade in messages.read() {
        research.buy_comms(upgrade.0);
    }
}

/// Apply a `BuyService` message.
fn handle_buy_service(
    mut research: ResMut<research::ResearchState>,
    mut messages: MessageReader<BuyService>,
) {
    for _ in messages.read() {
        research.buy_service();
    }
}

/// Apply a `SelectSquad` message.
fn handle_select(
    mut player: ResMut<player::PlayerState>,
    mut messages: MessageReader<SelectSquad>,
) {
    for selection in messages.read() {
        player.selected = Some(selection.0);
    }
}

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
    // `TacticalState`/`RosterState` self-heal on the next tick/frame
    // (`compute_tactical_state` rebuilds, `update_roster` reconciles by
    // squad id), so they need no reset here — keeping this system under
    // Bevy's 16-parameter cap.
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
#[allow(clippy::too_many_arguments)]
fn check_mission_status(
    mut mission: ResMut<MissionState>,
    mut log: ResMut<EventLog>,
    mut research: ResMut<research::ResearchState>,
    mut next_state: ResMut<NextState<MissionStatus>>,
    wave: Res<enemy::WaveState>,
    roster: Res<tactical::RosterState>,
    squads: Query<&world::Squad, Without<world::Dead>>,
    enemies: Query<&enemy::Enemy, Without<world::Dead>>,
) {
    // `Without<Dead>` excludes dead units; the roster keeps the total
    // (including despawned `LOST` squads).
    let alive_squads = squads.iter().count();
    let alive_enemies = enemies.iter().count();
    mission.squads_alive = alive_squads;
    mission.enemies_alive = alive_enemies;

    if mission.squads_total == 0 {
        mission.squads_total = roster.entries.len();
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
