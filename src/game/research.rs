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
        CommsBranch::Vhf if level == 1 => "+4 link range",
        CommsBranch::Vhf if level == 2 => "+4 link range · frequency hopping halves jamming",
        CommsBranch::Vhf if level >= 3 => "+4 link range · frequency hopping prevents jamming",
        CommsBranch::Vhf => "+4 link range",
        CommsBranch::Uhf if level == 1 => "+0.24 squad speed",
        CommsBranch::Uhf if level == 2 => "+0.24 squad speed · frequency hopping halves jamming",
        CommsBranch::Uhf if level >= 3 => "+0.24 squad speed · frequency hopping prevents jamming",
        CommsBranch::Uhf => "+0.24 squad speed",
        CommsBranch::Hf => "frequency hopping protects comms from jamming (Lv2: immune)",
        CommsBranch::Satcom => "+1.2 attack range, +1 damage",
        CommsBranch::Lte => "+6 comms range (sensor sharing)",
        CommsBranch::EwSensors => "+6 sensor range (SIGINT view)",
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
    /// How far a comms link can reach before it degrades. VHF and LTE both
    /// widen it (LTE is a data link, so it helps more per level). This range
    /// gates sensor sharing: a squad can only use a contact spotted by
    /// another squad if the two are within link range. No comms upgrade
    /// changes squad HP.
    pub fn link_range(&self) -> f32 {
        18.0 + 4.0 * f32::from(self.level(CommsBranch::Vhf)) + 6.0 * f32::from(self.level(CommsBranch::Lte))
    }
    /// Nominal squad movement bonus (UHF + Digital ISR), applied through the scaled tick delta.
    pub fn squad_speed_bonus(&self) -> f32 {
        1.2 * f32::from(self.level(CommsBranch::Uhf)) + if self.services >= 5 { 1.0 } else { 0.0 }
    }
    /// How far squads can fire (Satcom + Plans).
    pub fn squad_attack_range(&self) -> f32 {
        6.0 + 1.2 * f32::from(self.level(CommsBranch::Satcom)) + if self.services >= 3 { 1.0 } else { 0.0 }
    }
    /// Base damage per squad shot (Satcom + Digital Fires / ISR).
    pub fn squad_damage(&self) -> i32 {
        2 + i32::from(self.level(CommsBranch::Satcom))
            + if self.services >= 4 { 1 } else { 0 }
            + if self.services >= 5 { 1 } else { 0 }
    }
    /// Fire interval in seconds (Digital Fires speeds it up).
    pub fn attack_cooldown(&self) -> f32 {
        if self.services >= 4 { 1.1 } else { 1.6 }
    }
    /// HF level 1 or VHF/UHF level 2 frequency hopping halves the radius in
    /// which enemy EW disrupts comms.
    pub fn jam_resistant(&self) -> bool {
        self.level(CommsBranch::Hf) >= 1 || self.level(CommsBranch::Vhf) >= 2 || self.level(CommsBranch::Uhf) >= 2
    }
    /// HF level 2 or VHF/UHF level 3 frequency hopping makes friendly comms
    /// immune to enemy EW disruption.
    pub fn jam_immune(&self) -> bool {
        self.level(CommsBranch::Hf) >= 2 || self.level(CommsBranch::Vhf) >= 3 || self.level(CommsBranch::Uhf) >= 3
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
        [CommsBranch::Vhf, CommsBranch::Uhf, CommsBranch::Hf, CommsBranch::Satcom, CommsBranch::Lte]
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
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    mut research: ResMut<ResearchState>,
    mut economy: ResMut<super::economy::EconomyState>,
) {
    if keyboard.just_pressed(KeyCode::KeyT) {
        research.modal_open = !research.modal_open;
        if research.modal_open {
            economy.budget_popup_open = false;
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
        assert_eq!(r.link_range(), 18.0);
        assert_eq!(r.squad_attack_range(), 6.0);
        assert_eq!(r.squad_damage(), 2);
        assert_eq!(r.attack_cooldown(), 1.6);
        assert!(!r.jam_resistant());
    }

    #[test]
    fn vhf_widens_links_and_satcom_improves_fire() {
        let mut r = ResearchState::default();
        let mut funds = 100.0;
        research_comms(&mut r, &mut funds, CommsBranch::Vhf);
        research_comms(&mut r, &mut funds, CommsBranch::Satcom);
        assert_eq!(r.link_range(), 22.0);
        assert!((r.squad_attack_range() - 7.2).abs() < 1e-6);
        assert_eq!(r.squad_damage(), 3);
    }

    #[test]
    fn lte_widens_comms_range() {
        // LTE is a communications upgrade: it widens link range so sensor
        // contacts can be shared farther. It must not touch squad HP (there
        // is no HP bonus to assert — link_range is the only LTE effect).
        let mut r = ResearchState::default();
        let mut funds = 200.0;
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        assert_eq!(r.link_range(), 24.0);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        assert_eq!(r.link_range(), 36.0);
        // VHF and LTE stack.
        let mut r = ResearchState::default();
        let mut funds = 100.0;
        research_comms(&mut r, &mut funds, CommsBranch::Vhf);
        research_comms(&mut r, &mut funds, CommsBranch::Lte);
        assert_eq!(r.link_range(), 28.0);
    }

    #[test]
    fn hf_jam_resistance_steps() {
        let mut r = ResearchState::default();
        let mut funds = 100.0;
        assert!(!r.jam_resistant());
        assert!(!r.jam_immune());
        research_comms(&mut r, &mut funds, CommsBranch::Hf);
        assert!(r.jam_resistant()); // Lv1 reduces comms disruption.
        assert!(!r.jam_immune());
        research_comms(&mut r, &mut funds, CommsBranch::Hf);
        assert!(r.jam_immune()); // Lv2 prevents comms disruption.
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
        assert_eq!(r.link_range(), 18.0);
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
