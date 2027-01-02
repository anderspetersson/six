//! Game plugin and top-level schedule wiring.
//! Submodules: `world` (map, buildings, squads), `camera` (pan/zoom rig),
//! `hud` (egui panels), `enemy` (enemy AI), `overlay` (comms visualization).

pub mod audio;
pub mod camera;
pub mod economy;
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
/// itself (wave spawning, movement, combat, and the tick counter)
/// runs in `FixedUpdate` at `TICK_HZ`, with elapsed simulation time scaled by
/// `TICK_SCALE`, and is gated by mission and screen
/// state; transient combat effects animate smoothly in `Update` driven by
/// `Time<Virtual>` (freezing on pause and scaling with speed), and rendering
/// helpers stay in `Update` so they keep running while paused or finished.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameSet {
    Input,
    Lifecycle,
    Terrain,
    Overlay,
}

type UnitVisibilityFilter = Or<(With<world::Squad>, With<enemy::Enemy>, With<world::HQNode>)>;
type UnitVisibilityQuery<'w, 's> = Query<
    'w,
    's,
    (
        Has<enemy::Enemy>,
        &'static Transform,
        &'static mut Visibility,
    ),
    UnitVisibilityFilter,
>;

type MissionEntitiesFilter = Or<(
    With<world::Squad>,
    With<enemy::Enemy>,
    With<effects::Effect>,
)>;
type MissionEntitiesQuery<'w, 's> = Query<'w, 's, Entity, MissionEntitiesFilter>;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(audio::GameAudioPlugin)
            .init_resource::<SimClock>()
            .init_resource::<MissionState>()
            .init_resource::<EventLog>()
            .init_resource::<player::PlayerState>()
            .init_resource::<research::ResearchState>()
            .init_resource::<economy::EconomyState>()
            .init_resource::<sigint::SigintState>()
            .init_resource::<enemy::WaveState>()
            .init_resource::<camera::CameraRig>()
            .init_resource::<terrain::TerrainConfig>()
            .init_resource::<overlay::OverlayPool>()
            .init_resource::<tactical::TacticalState>()
            .init_resource::<tactical::RosterState>()
            .init_resource::<MapSelection>()
            .init_state::<MissionStatus>()
            .init_state::<GameScreen>()
            .add_message::<RestartMission>()
            .add_message::<ToggleSimulationPause>()
            .add_message::<SetSpeed>()
            .add_message::<ToggleSigint>()
            .add_message::<ToggleResearchModal>()
            .add_message::<BuyResearch>()
            .add_message::<BuyUnit>()
            .add_message::<SetBudgetSplit>()
            .add_message::<ToggleBudgetPopup>()
            .add_message::<SelectSquad>()
            // Fixed-step simulation schedule. Systems use `TICK_DELTA_SECONDS`
            // so game time advances more slowly than wall-clock time.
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
                    economy::tick_income,
                    economy::advance_production,
                    research::advance_research,
                    advance_sim_clock,
                )
                    .chain()
                    .run_if(in_state(MissionStatus::InProgress))
                    .run_if(in_state(GameScreen::Playing)),
            )
            .add_systems(
                Startup,
                (
                    // Asset sets and generated terrain are built first:
                    // every spawn below reads them, so the chain guarantees order.
                    terrain::setup_terrain,
                    icons::build_icon_set,
                    effects::build_effect_assets,
                    overlay::build_overlay_assets,
                    world::setup_lighting,
                    world::spawn_sun,
                    camera::setup_camera,
                    world::spawn_map,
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
                    toggle_simulation_pause,
                    handle_simulation_pause,
                    handle_speed,
                    handle_budget_popup_toggle,
                )
                    .chain()
                    .in_set(GameSet::Input),
            )
            .add_systems(
                Update,
                (
                    sigint::toggle_sigint_view,
                    handle_sigint_toggle,
                    handle_research_toggle,
                    handle_buy_research,
                    handle_buy_unit,
                    handle_budget_split,
                    handle_select,
                    camera::camera_control,
                )
                    .chain()
                    .in_set(GameSet::Input)
                    .run_if(in_state(GameScreen::Playing)),
            )
            .add_systems(
                Update,
                (
                    research::toggle_research_modal.run_if(in_state(GameScreen::Playing)),
                    handle_escape_menu,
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
                    sync_unit_visibility,
                    tactical::update_roster,
                    tactical::despawn_dead,
                    check_mission_status.run_if(in_state(MissionStatus::InProgress)),
                )
                    .chain()
                    .in_set(GameSet::Lifecycle),
            )
            .add_systems(
                Update,
                (
                    terrain::anchor_to_terrain,
                    world::align_map_icons,
                    terrain::sync_fog_of_war,
                )
                    .chain()
                    .in_set(GameSet::Terrain),
            )
            .add_systems(
                Update,
                (
                    overlay::update_comms_overlay,
                    sigint::update_sigint_overlay,
                    effects::update_effects
                        .run_if(in_state(MissionStatus::InProgress))
                        .run_if(in_state(GameScreen::Playing)),
                )
                    .chain()
                    .in_set(GameSet::Overlay),
            )
            .add_systems(
                PostUpdate,
                player::handle_input
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(GameScreen::Playing)),
            )
            // HUD split into three sub-systems (each within Bevy's
            // 16-parameter cap): top bar, side panel, and floating panels.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    hud::hud_top_bar,
                    hud::hud_side_panel,
                    hud::hud_production_panel,
                    hud::hud_panels,
                )
                    .chain(),
            );
    }
}

/// Simulation tick counter, advanced once per active `FixedUpdate` step.
#[derive(Resource, Default)]
pub struct SimClock {
    pub tick: u64,
}

/// Simulation tick rate in Hz.
pub const TICK_HZ: f64 = 10.0;

/// Fraction of wall-clock time advanced by each fixed simulation tick.
pub const TICK_SCALE: f32 = 0.2;

/// Scaled simulation time represented by one fixed update, in seconds.
pub const TICK_DELTA_SECONDS: f32 = TICK_SCALE / TICK_HZ as f32;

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

/// Top-level menu state. The battlefield is prepared at startup, while
/// gameplay systems remain gated until the player starts the mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, States)]
pub enum GameScreen {
    #[default]
    MainMenu,
    Playing,
    Paused,
}

/// Available map choices. Finland is the only implemented map so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapId {
    #[default]
    Finland,
}

/// Map selected from the main menu. The player chooses before starting.
#[derive(Resource, Default)]
pub struct MapSelection(pub Option<MapId>);

/// Keep spawned unit symbols out of the startup menu while leaving the map
/// available as the menu background.
fn sync_unit_visibility(
    screen: Res<State<GameScreen>>,
    tactical: Res<tactical::TacticalState>,
    mut units: UnitVisibilityQuery,
) {
    for (is_enemy, transform, mut visibility) in &mut units {
        *visibility = if *screen.get() == GameScreen::MainMenu
            || (is_enemy && !tactical.is_sensed(transform.translation))
        {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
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

/// HUD or Space request to pause or resume the simulation without opening a menu.
#[derive(Debug, Clone, Copy, Message)]
pub struct ToggleSimulationPause;

/// HUD request to set the simulation speed (and unpause).
#[derive(Debug, Clone, Copy, Message)]
pub struct SetSpeed(pub f32);

/// HUD request to toggle the SIGINT view.
#[derive(Debug, Clone, Copy, Message)]
pub struct ToggleSigint;

/// HUD request to toggle the research-tree modal.
#[derive(Debug, Clone, Copy, Message)]
pub struct ToggleResearchModal;

/// A research item the player can start from the research tree.
#[derive(Debug, Clone, Copy)]
pub enum ResearchPurchase {
    Comms(research::CommsBranch),
    Service,
    Binoculars,
}

/// HUD request to start a research item.
#[derive(Debug, Clone, Copy, Message)]
pub struct BuyResearch(pub ResearchPurchase);

/// HUD request to purchase a friendly unit through production.
#[derive(Debug, Clone, Copy, Message)]
pub struct BuyUnit(pub world::UnitKind);

/// Set the production share of automatic income. Research receives the remainder.
#[derive(Debug, Clone, Copy, Message)]
pub struct SetBudgetSplit(pub u8);

/// HUD request to open or close the income-allocation popover.
#[derive(Debug, Clone, Copy, Message)]
pub struct ToggleBudgetPopup;

/// HUD request to select a squad (roster card click).
#[derive(Debug, Clone, Copy, Message)]
pub struct SelectSquad(pub Entity);

/// Apply a simulation-pause request without changing the visible game screen.
fn handle_simulation_pause(
    mut time: ResMut<Time<Virtual>>,
    mut messages: MessageReader<ToggleSimulationPause>,
) {
    for _ in messages.read() {
        time.toggle();
    }
}

/// Apply a `SetSpeed` message and resume gameplay.
fn handle_speed(
    mut time: ResMut<Time<Virtual>>,
    mut next_screen: ResMut<NextState<GameScreen>>,
    mut messages: MessageReader<SetSpeed>,
) {
    for speed in messages.read() {
        time.set_relative_speed(speed.0);
        time.unpause();
        next_screen.set(GameScreen::Playing);
    }
}

/// Apply a `ToggleSigint` message (gated on `EW_SENSORS` research).
fn handle_sigint_toggle(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    research: Res<research::ResearchState>,
    mut state: ResMut<sigint::SigintState>,
    mut messages: MessageReader<ToggleSigint>,
) {
    for _ in messages.read() {
        let was_open = state.open;
        if research.level(research::CommsBranch::EwSensors) > 0 {
            state.open = !state.open;
        } else {
            state.open = false;
        }
        if !was_open && state.open {
            audio::play(&mut commands, &sounds, audio::Sfx::DialogOpen);
        }
    }
}

/// Apply a `ToggleResearchModal` message.
fn handle_research_toggle(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    mut research: ResMut<research::ResearchState>,
    mut economy: ResMut<economy::EconomyState>,
    mut messages: MessageReader<ToggleResearchModal>,
) {
    for _ in messages.read() {
        let was_open = research.modal_open;
        research.modal_open = !research.modal_open;
        if research.modal_open {
            economy.budget_popup_open = false;
            if !was_open {
                audio::play(&mut commands, &sounds, audio::Sfx::DialogOpen);
            }
        }
    }
}

/// Start research when the queue is free and the research budget can cover it.
fn handle_buy_research(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    mut research: ResMut<research::ResearchState>,
    mut economy: ResMut<economy::EconomyState>,
    mut log: ResMut<EventLog>,
    mut messages: MessageReader<BuyResearch>,
) {
    for purchase in messages.read() {
        match purchase.0 {
            ResearchPurchase::Comms(branch) => {
                if research.start_comms_research(branch, &mut economy.research_funds) {
                    let level = research.level(branch);
                    audio::play(&mut commands, &sounds, audio::Sfx::ResearchStart);
                    log.push(format!(
                        "Research started: {} level {}",
                        branch.label(),
                        level + 1
                    ));
                }
            }
            ResearchPurchase::Service => {
                if research.start_service_research(&mut economy.research_funds) {
                    audio::play(&mut commands, &sounds, audio::Sfx::ResearchStart);
                    log.push(format!(
                        "Research started: {}",
                        research::SERVICES[research.services as usize]
                    ));
                }
            }
            ResearchPurchase::Binoculars => {
                if research.start_binoculars_research(&mut economy.research_funds) {
                    audio::play(&mut commands, &sounds, audio::Sfx::ResearchStart);
                    log.push(format!(
                        "Research started: Binoculars level {}",
                        research.binoculars + 1
                    ));
                }
            }
        }
    }
}

/// Start a unit build when production funds and the production slot are available.
fn handle_buy_unit(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    mut economy: ResMut<economy::EconomyState>,
    mut log: ResMut<EventLog>,
    mut messages: MessageReader<BuyUnit>,
) {
    for request in messages.read() {
        if economy.pending.is_some() {
            continue;
        }
        let cost = economy::unit_cost(request.0) as f32;
        if economy.production_funds < cost {
            continue;
        }
        economy.production_funds -= cost;
        economy.pending = Some(economy::ProductionOrder {
            kind: request.0,
            remaining_seconds: economy::UNIT_BUILD_TIME,
        });
        audio::play(&mut commands, &sounds, audio::Sfx::ProduceUnit);
        log.push(format!(
            "{} ordered — deploying in {:.0}s",
            request.0.label(),
            economy::UNIT_BUILD_TIME
        ));
    }
}

fn handle_budget_split(
    mut economy: ResMut<economy::EconomyState>,
    mut messages: MessageReader<SetBudgetSplit>,
) {
    for split in messages.read() {
        economy.allocate_income(split.0);
    }
}

fn handle_budget_popup_toggle(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    mut economy: ResMut<economy::EconomyState>,
    mut research: ResMut<research::ResearchState>,
    mut messages: MessageReader<ToggleBudgetPopup>,
) {
    for _ in messages.read() {
        let was_open = economy.budget_popup_open;
        economy.budget_popup_open = !economy.budget_popup_open;
        if economy.budget_popup_open {
            research.modal_open = false;
            if !was_open {
                audio::play(&mut commands, &sounds, audio::Sfx::DialogOpen);
            }
        }
    }
}

/// Apply a `SelectSquad` message.
fn handle_select(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    mut player: ResMut<player::PlayerState>,
    mut messages: MessageReader<SelectSquad>,
) {
    for selection in messages.read() {
        if player.selected != Some(selection.0) {
            player.selected = Some(selection.0);
            audio::play(&mut commands, &sounds, audio::Sfx::SelectUnit);
        }
    }
}

/// Space pauses or resumes the simulation without opening the pause menu.
fn toggle_simulation_pause(
    screen: Res<State<GameScreen>>,
    mut pause_writer: MessageWriter<ToggleSimulationPause>,
    keyboard: Res<ButtonInput<KeyCode>>,
) {
    if keyboard.just_pressed(KeyCode::Space) && *screen.get() == GameScreen::Playing {
        pause_writer.write(ToggleSimulationPause);
    }
}

/// Escape closes an open research modal first; otherwise it toggles the
/// pause menu while a mission is active.
fn handle_escape_menu(
    mut commands: Commands,
    sounds: Res<audio::GameSounds>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    research: Res<research::ResearchState>,
    mut economy: ResMut<economy::EconomyState>,
    screen: Res<State<GameScreen>>,
    mut next_screen: ResMut<NextState<GameScreen>>,
) {
    if !keyboard.just_pressed(KeyCode::Escape) {
        return;
    }
    if research.modal_open {
        return;
    }
    if economy.budget_popup_open {
        economy.budget_popup_open = false;
        keyboard.clear_just_pressed(KeyCode::Escape);
        return;
    }
    match screen.get() {
        GameScreen::Playing => {
            next_screen.set(GameScreen::Paused);
            audio::play(&mut commands, &sounds, audio::Sfx::DialogOpen);
        }
        GameScreen::Paused => next_screen.set(GameScreen::Playing),
        GameScreen::MainMenu => {}
    }
}

/// Reset every mission-scoped resource to its default. The single
/// enumeration of mission state, so a new resource is reset here
/// (and nowhere else).
#[allow(clippy::too_many_arguments)]
fn reset_mission_state(
    clock: &mut SimClock,
    mission: &mut MissionState,
    research: &mut research::ResearchState,
    economy: &mut economy::EconomyState,
    wave: &mut enemy::WaveState,
    player: &mut player::PlayerState,
    sigint: &mut sigint::SigintState,
    roster: &mut tactical::RosterState,
    log: &mut EventLog,
) {
    *clock = SimClock::default();
    *mission = MissionState::default();
    *research = research::ResearchState::default();
    *economy = economy::EconomyState::default();
    *wave = enemy::WaveState::default();
    *player = player::PlayerState::default();
    *sigint = sigint::SigintState::default();
    *roster = tactical::RosterState::default();
    log.entries.clear();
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
    mut economy: ResMut<economy::EconomyState>,
    mut wave: ResMut<enemy::WaveState>,
    mut player: ResMut<player::PlayerState>,
    mut sigint: ResMut<sigint::SigintState>,
    mut roster: ResMut<tactical::RosterState>,
    mut log: ResMut<EventLog>,
    mut next_state: ResMut<NextState<MissionStatus>>,
    icons: Res<icons::IconSet>,
    terrain: Res<terrain::TerrainData>,
    mission_entities: MissionEntitiesQuery,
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
    reset_mission_state(
        &mut clock,
        &mut mission,
        &mut research,
        &mut economy,
        &mut wave,
        &mut player,
        &mut sigint,
        &mut roster,
        &mut log,
    );
    log.push("Mission restarted — Wave 1 incoming".into());
    next_state.set_if_different(MissionStatus::InProgress);
    for ent in mission_entities.iter() {
        commands.entity(ent).despawn();
    }
    enemy::spawn_wave(&mut commands, &icons, &terrain, 1);
}

/// Evaluate win/lose conditions once per `Update`, gated on
/// `in_state(MissionStatus::InProgress)` so a finished mission is not
/// re-evaluated. State changes go through `NextState`, which applies
/// before `FixedUpdate`, so the simulation gate flips on the next frame.
#[allow(clippy::too_many_arguments)]
fn check_mission_status(
    mut mission: ResMut<MissionState>,
    mut log: ResMut<EventLog>,
    mut next_state: ResMut<NextState<MissionStatus>>,
    economy: Res<economy::EconomyState>,
    wave: Res<enemy::WaveState>,
    squads: Query<&world::Squad, Without<world::Dead>>,
    enemies: Query<&enemy::Enemy, Without<world::Dead>>,
) {
    // `Without<Dead>` excludes dead units; the economy's next unit ID
    // records how many production orders have completed this mission.
    let alive_squads = squads.iter().count();
    let alive_enemies = enemies.iter().count();
    mission.squads_alive = alive_squads;
    mission.enemies_alive = alive_enemies;

    mission.squads_total = economy.next_unit_id.saturating_sub(1) as usize;

    // Fail condition: all squads eliminated.
    if alive_squads == 0 && economy.next_unit_id > 1 && economy.pending.is_none() {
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
    }
}

/// Advance the tick counter once per active `FixedUpdate` step.
fn advance_sim_clock(mut clock: ResMut<SimClock>) {
    clock.tick += 1;
}
