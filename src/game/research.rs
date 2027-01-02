//! Research tree and its money costs (GDD §6, §7). The tree has three areas:
//! communications tech (VHF/UHF/HF/Satcom/LTE/EW Sensors, 3 levels each
//! per GDD §7.1)
//! and services (Voice, BFT, Plans/Orders, Digital Fires, Digital ISR, 5
//! levels per GDD §7.2), plus optical binoculars research (issue #4).
//! Purchasing a node spends the research budget.

use bevy::prelude::*;

/// GDD §7.1 — communications branches. Level index == current level (0 = none).
pub const COMMS_BRANCHES: [&str; 6] = ["VHF", "UHF", "HF", "Satcom", "LTE", "EW Sensors"];
pub const COMMS_MAX_LEVEL: u8 = 3;

/// GDD §7.2 — services, indexed by level (1..=5).
pub const SERVICES: [&str; 5] = [
    "Voice",
    "BFT",
    "Plans / Orders",
    "Digital Fires",
    "Digital ISR",
];

/// Simulation time required for one research level to finish.
pub const RESEARCH_TIME_SECONDS: f32 = 5.0;
/// Number of binoculars research levels.
pub const BINOCULARS_MAX_LEVEL: u8 = 2;
/// Added spotting radius from binoculars, in map units.
pub const BINOCULARS_VISUAL_RANGE_BONUS: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResearchTarget {
    Comms { branch: CommsBranch, level: u8 },
    Service { level: u8 },
    Binoculars { level: u8 },
}

#[derive(Debug, Clone, Copy)]
pub struct ResearchOrder {
    pub target: ResearchTarget,
    pub remaining_seconds: f32,
}

impl ResearchOrder {
    pub fn progress(self) -> f32 {
        (1.0 - self.remaining_seconds / RESEARCH_TIME_SECONDS).clamp(0.0, 1.0)
    }
}

#[derive(Resource, Default)]
pub struct ResearchState {
    /// Purchased level per communications branch (0 means unresearched).
    pub comms: [u8; 6],
    /// Purchased service level (0 means no service research).
    pub services: u8,
    /// Purchased binoculars level (0 means unresearched; issue #4).
    pub binoculars: u8,
    /// Whether the research-tree modal (issue #2) is open. Reset on restart
    /// along with the rest of the state.
    pub modal_open: bool,
    /// Only one research order can run at a time.
    pub pending: Option<ResearchOrder>,
}

pub fn comms_cost(next_level: u8) -> u32 {
    match next_level {
        1 => 20,
        2 => 45,
        3 => 70,
        _ => u32::MAX,
    }
}

pub fn service_cost(next_level: u8) -> u32 {
    if next_level == 0 || next_level > 5 {
        u32::MAX
    } else {
        30 * u32::from(next_level)
    }
}

pub fn binoculars_cost(next_level: u8) -> u32 {
    match next_level {
        1 => 20,
        2 => 45,
        _ => u32::MAX,
    }
}

/// Communications branches (GDD §7.1). The enum is the single source of
/// truth for a branch; `COMMS_BRANCHES` labels are indexed by `index()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommsBranch {
    Vhf,
    Uhf,
    Hf,
    Satcom,
    Lte,
    /// Issue #1 — EW / SIGINT sensors branch.
    EwSensors,
}

impl CommsBranch {
    pub fn index(self) -> usize {
        match self {
            Self::Vhf => 0,
            Self::Uhf => 1,
            Self::Hf => 2,
            Self::Satcom => 3,
            Self::Lte => 4,
            Self::EwSensors => 5,
        }
    }

    pub fn label(self) -> &'static str {
        COMMS_BRANCHES[self.index()]
    }
}

/// Human-readable effect of one level of a branch / service, for the HUD.
/// The canonical wording; the HUD's short variants are derived from it.
pub fn branch_effect(branch: CommsBranch, level: u8) -> &'static str {
    match branch {
        CommsBranch::Vhf if level == 1 => "Range 10",
        CommsBranch::Vhf if level == 2 => "Range 12 · frequency hopping halves jamming",
        CommsBranch::Vhf if level >= 3 => "Range 12 · frequency hopping prevents jamming",
        CommsBranch::Vhf => "Range 10",
        CommsBranch::Uhf if level == 1 => "Range 2",
        CommsBranch::Uhf if level == 2 => "Range 3",
        CommsBranch::Uhf if level >= 3 => "Range 4 · frequency hopping halves jamming",
        CommsBranch::Uhf => "Range 2",
        CommsBranch::Hf if level == 1 => "Range 100",
        CommsBranch::Hf if level == 2 => "Range 100 · frequency hopping halves jamming",
        CommsBranch::Hf if level >= 3 => "Range 100 · frequency hopping prevents jamming",
        CommsBranch::Hf => "Range 100",
        CommsBranch::Satcom if level == 1 => "Range 100",
        CommsBranch::Satcom if level == 2 => "Range 120",
        CommsBranch::Satcom if level >= 3 => "Range 140",
        CommsBranch::Satcom => "Range 100",
        CommsBranch::Lte if level == 1 => "Range 50",
        CommsBranch::Lte if level == 2 => "Range 60",
        CommsBranch::Lte if level >= 3 => "Range 70",
        CommsBranch::Lte => "Range 50",
        CommsBranch::EwSensors => "+6 sensor range (SIGINT view)",
    }
}

/// Communication device branches (excluding EW Sensors, which is a sensor).
const COMMS_DEVICES: [CommsBranch; 5] = [
    CommsBranch::Vhf,
    CommsBranch::Uhf,
    CommsBranch::Hf,
    CommsBranch::Satcom,
    CommsBranch::Lte,
];

/// Absolute comms link range for one branch at `level` (0 when unresearched).
pub fn branch_link_range(branch: CommsBranch, level: u8) -> f32 {
    if level == 0 {
        return 0.0;
    }
    match (branch, level) {
        (CommsBranch::Vhf, 1) => 10.0,
        (CommsBranch::Vhf, _) => 12.0,
        (CommsBranch::Uhf, 1) => 2.0,
        (CommsBranch::Uhf, 2) => 3.0,
        (CommsBranch::Uhf, _) => 4.0,
        (CommsBranch::Hf, _) => 100.0,
        (CommsBranch::Satcom, 1) => 100.0,
        (CommsBranch::Satcom, 2) => 120.0,
        (CommsBranch::Satcom, _) => 140.0,
        (CommsBranch::Lte, 1) => 50.0,
        (CommsBranch::Lte, 2) => 60.0,
        (CommsBranch::Lte, _) => 70.0,
        (CommsBranch::EwSensors, _) => 0.0,
    }
}

/// Canonical service effect wording; HUD short variants derive from it.
pub fn service_effect(level: u8) -> &'static str {
    match level {
        1 => "Voice baseline",
        2 => "BFT: blue-force tracking (friendly positions)",
        3 => "Plans: +1 attack range",
        4 => "Digital Fires: +1 damage, faster fire",
        5 => "Digital ISR: +1 damage, +0.2 speed",
        _ => "",
    }
}

impl ResearchState {
    pub fn progress_for(&self, target: ResearchTarget) -> Option<f32> {
        self.pending
            .filter(|order| order.target == target)
            .map(ResearchOrder::progress)
    }

    pub fn progress(&self) -> Option<f32> {
        self.pending.map(ResearchOrder::progress)
    }

    /// Queue an order, spending `cost` from `funds`. The single queue gate:
    /// one order at a time, and only when funds cover the cost.
    fn begin_order(&mut self, target: ResearchTarget, cost: u32, funds: &mut f32) -> bool {
        if self.pending.is_some() || *funds < cost as f32 {
            return false;
        }
        *funds -= cost as f32;
        self.pending = Some(ResearchOrder {
            target,
            remaining_seconds: RESEARCH_TIME_SECONDS,
        });
        true
    }

    /// Spend the research budget and begin the next communications level.
    pub fn start_comms_research(&mut self, branch: CommsBranch, funds: &mut f32) -> bool {
        let Some(cur) = self.comms.get(branch.index()).copied() else {
            return false;
        };
        if cur >= COMMS_MAX_LEVEL {
            return false;
        }
        let level = cur + 1;
        self.begin_order(
            ResearchTarget::Comms { branch, level },
            comms_cost(level),
            funds,
        )
    }

    /// Spend the research budget and begin the next service level.
    pub fn start_service_research(&mut self, funds: &mut f32) -> bool {
        if self.services >= SERVICES.len() as u8 {
            return false;
        }
        let level = self.services + 1;
        self.begin_order(ResearchTarget::Service { level }, service_cost(level), funds)
    }

    /// Spend the research budget and begin the next binoculars level.
    pub fn start_binoculars_research(&mut self, funds: &mut f32) -> bool {
        if self.binoculars >= BINOCULARS_MAX_LEVEL {
            return false;
        }
        let level = self.binoculars + 1;
        self.begin_order(
            ResearchTarget::Binoculars { level },
            binoculars_cost(level),
            funds,
        )
    }

    pub fn level(&self, branch: CommsBranch) -> u8 {
        self.comms.get(branch.index()).copied().unwrap_or(0)
    }
    /// How far a comms link can reach, determined by the longest-range
    /// researched comms device (0 when no comms device is researched). This
    /// range gates sensor sharing: a squad can only use a contact spotted by
    /// another squad if the two are within link range. Comms research only
    /// affects communication (link range and anti-jam).
    pub fn link_range(&self) -> f32 {
        COMMS_DEVICES
            .into_iter()
            .map(|branch| branch_link_range(branch, self.level(branch)))
            .fold(0.0, f32::max)
    }
    /// Nominal squad movement bonus (Digital ISR), applied through the scaled tick delta.
    pub fn squad_speed_bonus(&self) -> f32 {
        if self.services >= 5 { 1.0 } else { 0.0 }
    }
    /// How far squads can fire (Plans).
    pub fn squad_attack_range(&self) -> f32 {
        6.0 + if self.services >= 3 { 1.0 } else { 0.0 }
    }
    /// Base damage per squad shot (Digital Fires / ISR).
    pub fn squad_damage(&self) -> i32 {
        2 + if self.services >= 4 { 1 } else { 0 } + if self.services >= 5 { 1 } else { 0 }
    }
    /// Fire interval in seconds (Digital Fires speeds it up).
    pub fn attack_cooldown(&self) -> f32 {
        if self.services >= 4 { 1.1 } else { 1.6 }
    }
    /// Frequency hopping (VHF Lv2, UHF Lv3, or HF Lv2) halves the radius in
    /// which enemy EW disrupts comms.
    pub fn jam_resistant(&self) -> bool {
        self.level(CommsBranch::Vhf) >= 2
            || self.level(CommsBranch::Uhf) >= 3
            || self.level(CommsBranch::Hf) >= 2
    }
    /// Fast frequency hopping (VHF Lv3 or HF Lv3) makes friendly comms immune
    /// to enemy EW disruption.
    pub fn jam_immune(&self) -> bool {
        self.level(CommsBranch::Vhf) >= 3 || self.level(CommsBranch::Hf) >= 3
    }
    /// How far a squad's EW sensor can detect an emitter (issue #1).
    /// 0 without EW Sensors; +6 per level (6 / 12 / 18). Detection beyond
    /// `squad_attack_range` lets a squad engage a contact it cannot itself
    /// see with its weapon, and unlocks the SIGINT view.
    pub fn sensor_range(&self) -> f32 {
        6.0 * f32::from(self.level(CommsBranch::EwSensors))
    }
    /// Added optical spotting radius from binoculars. This is separate from
    /// combat and SIGINT sensor ranges.
    pub fn binoculars_visual_range_bonus(&self) -> f32 {
        BINOCULARS_VISUAL_RANGE_BONUS * f32::from(self.binoculars.min(BINOCULARS_MAX_LEVEL))
    }

    /// Sensors a friendly unit is equipped with: the base contact sensor
    /// every unit carries, plus the researched sensor upgrades (issue #50).
    pub fn sensor_equipment(&self) -> Vec<String> {
        let mut equipment = vec!["SENSOR".to_owned()];
        if self.level(CommsBranch::EwSensors) > 0 {
            equipment.push(format!("EW SENSORS · LV {}", self.level(CommsBranch::EwSensors)));
        }
        if self.binoculars > 0 {
            equipment.push(format!("BINOCULARS · LV {}", self.binoculars));
        }
        equipment
    }

    /// Communication devices a friendly unit is equipped with: the
    /// researched comms branches other than EW Sensors (a sensor, not a
    /// comms device). Unresearched branches are not equipped.
    pub fn communication_devices(&self) -> Vec<String> {
        COMMS_DEVICES
            .into_iter()
            .filter_map(|branch| {
                let level = self.level(branch);
                (level > 0).then(|| {
                    format!(
                        "{} · LV {}",
                        branch.label().to_ascii_uppercase(),
                        level
                    )
                })
            })
            .collect()
    }

}

/// Advance the active research order and apply its upgrade when it completes.
pub fn advance_research(mut research: ResMut<ResearchState>, mut log: ResMut<super::EventLog>) {
    let Some(order) = research.pending.as_mut() else {
        return;
    };
    order.remaining_seconds -= super::TICK_DELTA_SECONDS;
    if order.remaining_seconds > 0.0 {
        return;
    }

    let order = research.pending.take().expect("completed research order");
    match order.target {
        ResearchTarget::Comms { branch, level } => {
            research.comms[branch.index()] = level;
            log.push(format!(
                "Research complete: {} level {level}",
                branch.label()
            ));
        }
        ResearchTarget::Service { level } => {
            research.services = level;
            log.push(format!(
                "Research complete: {}",
                SERVICES[level as usize - 1]
            ));
        }
        ResearchTarget::Binoculars { level } => {
            research.binoculars = level;
            log.push(format!("Research complete: Binoculars level {level}"));
        }
    }
}

/// Toggle the research-tree modal: `T` opens/closes it, `Esc` closes it.
/// The HUD's Research button toggles it too; while it is open, ground
/// clicks are ignored so the modal behaves like a modal.
/// When `Esc` closes the modal, `clear_just_pressed` consumes it so the
/// pause-menu handler does not also open the pause screen.
pub fn toggle_research_modal(
    mut commands: Commands,
    sounds: Res<super::audio::GameSounds>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    mut research: ResMut<ResearchState>,
    mut economy: ResMut<super::economy::EconomyState>,
) {
    if keyboard.just_pressed(KeyCode::KeyT) {
        let was_open = research.modal_open;
        research.modal_open = !research.modal_open;
        if research.modal_open {
            economy.budget_popup_open = false;
            if !was_open {
                super::audio::play(&mut commands, &sounds, super::audio::Sfx::DialogOpen);
            }
        }
    } else if keyboard.just_pressed(KeyCode::Escape) && research.modal_open {
        research.modal_open = false;
        keyboard.clear_just_pressed(KeyCode::Escape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the real queued path: start an order, expire it, and let
    /// `advance_research` apply it. No instant-purchase shortcut exists.
    fn complete_pending(research: &mut ResearchState) {
        if let Some(order) = research.pending.as_mut() {
            order.remaining_seconds = 0.0;
        }
        let mut world = World::new();
        world.insert_resource(std::mem::take(research));
        world.init_resource::<crate::game::EventLog>();
        let mut schedule = Schedule::default();
        schedule.add_systems(advance_research);
        schedule.run(&mut world);
        *research = world
            .remove_resource::<ResearchState>()
            .expect("research resource");
    }

    fn research_comms(research: &mut ResearchState, funds: &mut f32, branch: CommsBranch) {
        assert!(research.start_comms_research(branch, funds));
        complete_pending(research);
    }

    fn research_service(research: &mut ResearchState, funds: &mut f32) {
        assert!(research.start_service_research(funds));
        complete_pending(research);
    }

    fn research_binoculars(research: &mut ResearchState, funds: &mut f32) {
        assert!(research.start_binoculars_research(funds));
        complete_pending(research);
    }

    #[test]
    fn research_modal_starts_closed() {
        // The modal is closed until the player opens it (issue #2).
        assert!(!ResearchState::default().modal_open);
    }

    #[test]
    fn base_stats() {
        let r = ResearchState::default();
        assert_eq!(r.link_range(), 0.0);
        assert_eq!(r.squad_speed_bonus(), 0.0);
        assert_eq!(r.squad_attack_range(), 6.0);
        assert_eq!(r.squad_damage(), 2);
        assert_eq!(r.attack_cooldown(), 1.6);
        assert!(!r.jam_resistant());
        assert!(!r.jam_immune());
    }

    #[test]
    fn comms_branches_match_range_and_anti_jam_tree() {
        let cases = [
            (
                CommsBranch::Vhf,
                [(10.0, false, false), (12.0, true, false), (12.0, true, true)],
            ),
            (
                CommsBranch::Uhf,
                [(2.0, false, false), (3.0, false, false), (4.0, true, false)],
            ),
            (
                CommsBranch::Hf,
                [
                    (100.0, false, false),
                    (100.0, true, false),
                    (100.0, true, true),
                ],
            ),
            (
                CommsBranch::Satcom,
                [
                    (100.0, false, false),
                    (120.0, false, false),
                    (140.0, false, false),
                ],
            ),
            (
                CommsBranch::Lte,
                [
                    (50.0, false, false),
                    (60.0, false, false),
                    (70.0, false, false),
                ],
            ),
        ];

        for (branch, expected_levels) in cases {
            let mut r = ResearchState::default();
            let mut funds = 500.0;
            for (expected_range, expected_resistant, expected_immune) in expected_levels {
                research_comms(&mut r, &mut funds, branch);
                assert_eq!(r.link_range(), expected_range, "{branch:?}");
                assert_eq!(r.jam_resistant(), expected_resistant, "{branch:?}");
                assert_eq!(r.jam_immune(), expected_immune, "{branch:?}");
                // Comms research must only affect communication stats.
                assert_eq!(r.squad_speed_bonus(), 0.0, "{branch:?}");
                assert_eq!(r.squad_attack_range(), 6.0, "{branch:?}");
                assert_eq!(r.squad_damage(), 2, "{branch:?}");
                assert_eq!(r.attack_cooldown(), 1.6, "{branch:?}");
                assert_eq!(r.sensor_range(), 0.0, "{branch:?}");
            }
        }

        // Multiple comms devices use the longest available link range.
        let mut r = ResearchState::default();
        let mut funds = 500.0;
        research_comms(&mut r, &mut funds, CommsBranch::Uhf);
        assert_eq!(r.link_range(), 2.0);
        research_comms(&mut r, &mut funds, CommsBranch::Vhf);
        assert_eq!(r.link_range(), 10.0);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        assert_eq!(r.link_range(), 50.0);
        research_comms(&mut r, &mut funds, CommsBranch::Satcom);
        assert_eq!(r.link_range(), 100.0);
    }

    #[test]
    fn ew_sensors_widen_detection_and_unlock_sigint() {
        // No EW Sensors: no sensor range, SIGINT view locked.
        let r = ResearchState::default();
        assert_eq!(r.sensor_range(), 0.0);
        assert_eq!(r.level(CommsBranch::EwSensors), 0);
        let mut r = ResearchState::default();
        let mut funds = 200.0;
        research_comms(&mut r, &mut funds, CommsBranch::EwSensors);
        assert_eq!(r.sensor_range(), 6.0);
        research_comms(&mut r, &mut funds, CommsBranch::EwSensors);
        assert_eq!(r.sensor_range(), 12.0);
        research_comms(&mut r, &mut funds, CommsBranch::EwSensors);
        assert_eq!(r.sensor_range(), 18.0);
        // EW Sensors do not touch link range or fire stats.
        assert_eq!(r.link_range(), 0.0);
        assert_eq!(r.squad_attack_range(), 6.0);
        assert_eq!(r.squad_damage(), 2);
    }

    #[test]
    fn equipment_lists_base_sensor_and_researched_devices() {
        // Every unit carries the base sensor, and no comms devices are
        // equipped before research (issue #50).
        let r = ResearchState::default();
        assert_eq!(r.sensor_equipment(), vec!["SENSOR"]);
        assert!(r.communication_devices().is_empty());

        let mut r = ResearchState::default();
        let mut funds = 200.0;
        research_comms(&mut r, &mut funds, CommsBranch::EwSensors);
        research_comms(&mut r, &mut funds, CommsBranch::EwSensors);
        research_comms(&mut r, &mut funds, CommsBranch::Vhf);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        research_binoculars(&mut r, &mut funds);
        assert_eq!(
            r.sensor_equipment(),
            vec!["SENSOR", "EW SENSORS · LV 2", "BINOCULARS · LV 1"]
        );
        // EW Sensors is a sensor, not a comms device.
        assert_eq!(r.communication_devices(), vec!["VHF · LV 1", "LTE · LV 1"]);
    }

    #[test]
    fn research_queue_gates_second_order_and_insufficient_funds() {
        let mut r = ResearchState::default();
        let mut funds = 500.0;
        assert!(r.start_comms_research(CommsBranch::Vhf, &mut funds));
        // A second order cannot start while one is pending.
        assert!(!r.start_service_research(&mut funds));
        assert!(!r.start_comms_research(CommsBranch::Lte, &mut funds));
        complete_pending(&mut r);
        // Insufficient funds reject the order without spending.
        let mut poor = 10.0;
        assert!(!r.start_comms_research(CommsBranch::Lte, &mut poor));
        assert_eq!(poor, 10.0);
        // Maxed branches reject further orders.
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        assert!(!r.start_comms_research(CommsBranch::Lte, &mut funds));
    }

    #[test]
    fn services_stack() {
        let mut r = ResearchState::default();
        let mut funds = 500.0;
        research_service(&mut r, &mut funds); // Voice
        research_service(&mut r, &mut funds); // BFT (friendly positions; no fire bonus)
        research_service(&mut r, &mut funds); // Plans
        assert_eq!(r.squad_attack_range(), 7.0);
        research_service(&mut r, &mut funds); // Digital Fires
        assert_eq!(r.squad_damage(), 3);
        assert_eq!(r.attack_cooldown(), 1.1);
    }
}
