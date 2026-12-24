//! M2 — Research tree + XP + procurement (GDD §6, §7).
//!
//! XP is earned from kills and surviving squads (M2 scope: 1 mission,
//! research tree, XP earned, procurement). The tree has two branches:
//! communications tech (VHF/UHF/HF/Satcom/LTE, 3 levels each per GDD §7.1)
//! and services (Voice, BFT, Plans/Orders, Digital Fires, Digital ISR, 5
//! levels per GDD §7.2). Purchasing a node is "procurement" — it spends XP
//! and raises the level.

use bevy::prelude::*;

/// GDD §7.1 — communications branches. Level index == current level (0 = none).
pub const COMMS_BRANCHES: [&str; 5] = ["VHF", "UHF", "HF", "Satcom", "LTE"];
pub const COMMS_MAX_LEVEL: u8 = 3;

/// GDD §7.2 — services, indexed by level (1..=5).
pub const SERVICES: [&str; 5] = [
    "Voice",
    "BFT",
    "Plans / Orders",
    "Digital Fires",
    "Digital ISR",
];

#[derive(Resource)]
pub struct ResearchState {
    pub xp: u32,
    pub total_xp: u32,
    pub comms: [u8; 5],
    pub services: u8,
    /// Whether mission-end survival XP has been granted.
    pub end_xp_granted: bool,
}

impl Default for ResearchState {
    fn default() -> Self {
        Self {
            xp: 0,
            total_xp: 0,
            comms: [0; 5],
            services: 0,
            end_xp_granted: false,
        }
    }
}

pub const XP_PER_KILL: u32 = 10;
pub const XP_PER_SURVIVING_SQUAD: u32 = 5;

pub fn comms_cost(next_level: u8) -> u32 {
    match next_level {
        1 => 10,
        2 => 25,
        3 => 40,
        _ => u32::MAX,
    }
}

pub fn service_cost(next_level: u8) -> u32 {
    if next_level == 0 || next_level > 5 {
        u32::MAX
    } else {
        15 * u32::from(next_level)
    }
}

/// Branch indices (keep in sync with `COMMS_BRANCHES`).
pub const VHF: usize = 0;
pub const UHF: usize = 1;
pub const HF: usize = 2;
pub const SATCOM: usize = 3;
pub const LTE: usize = 4;

/// Human-readable effect of one level of a branch / service, for the HUD.
pub fn branch_effect(branch: usize, _level: u8) -> &'static str {
    match branch {
        VHF => "+4 link range",
        UHF => "+1.2 squad speed",
        HF => "jam resistance (Lv2: immune)",
        SATCOM => "+1.2 attack range, +1 damage",
        LTE => "+6 comms range (sensor sharing)",
        _ => "",
    }
}

pub fn service_effect(level: u8) -> &'static str {
    match level {
        1 => "Voice baseline",
        2 => "BFT: blue-force tracking (friendly positions)",
        3 => "Plans: +1 attack range",
        4 => "Digital Fires: +1 damage, faster fire",
        5 => "Digital ISR: +1 damage, +1 speed",
        _ => "",
    }
}

impl ResearchState {
    pub fn level(&self, branch: usize) -> u8 {
        self.comms.get(branch).copied().unwrap_or(0)
    }
    /// How far a comms link can reach before it degrades. VHF and LTE both
    /// widen it (LTE is a data link, so it helps more per level). This range
    /// gates sensor sharing: a squad can only use a contact spotted by
    /// another squad if the two are within link range. No comms upgrade
    /// changes squad HP.
    pub fn link_range(&self) -> f32 {
        18.0 + 4.0 * f32::from(self.level(VHF)) + 6.0 * f32::from(self.level(LTE))
    }
    /// Extra squad movement speed (UHF + Digital ISR).
    pub fn squad_speed_bonus(&self) -> f32 {
        1.2 * f32::from(self.level(UHF)) + if self.services >= 5 { 1.0 } else { 0.0 }
    }
    /// How far squads can fire (Satcom + Plans).
    pub fn squad_attack_range(&self) -> f32 {
        6.0 + 1.2 * f32::from(self.level(SATCOM)) + if self.services >= 3 { 1.0 } else { 0.0 }
    }
    /// Base damage per squad shot (Satcom + Digital Fires / ISR).
    pub fn squad_damage(&self) -> i32 {
        2 + i32::from(self.level(SATCOM))
            + if self.services >= 4 { 1 } else { 0 }
            + if self.services >= 5 { 1 } else { 0 }
    }
    /// Fire interval in seconds (Digital Fires speeds it up).
    pub fn attack_cooldown(&self) -> f32 {
        if self.services >= 4 { 1.1 } else { 1.6 }
    }
    pub fn jam_resistant(&self) -> bool {
        self.level(HF) >= 1
    }
    pub fn jam_immune(&self) -> bool {
        self.level(HF) >= 2
    }
    /// Damage a squad deals into a jam field, before the shared-sensor bonus.
    pub fn jammed_damage(&self, base: i32, jammed: bool) -> i32 {
        if !jammed || self.jam_immune() {
            return base;
        }
        if self.jam_resistant() {
            (base - 1).max(1)
        } else {
            (base / 2).max(1)
        }
    }
    pub fn grant_xp(&mut self, amount: u32) {
        self.xp += amount;
        self.total_xp += amount;
    }

    pub fn max_comms_level(&self) -> u8 {
        self.comms.iter().copied().max().unwrap_or(0)
    }

    pub fn buy_comms(&mut self, branch: usize) -> bool {
        let cur = self.comms[branch];
        if cur >= COMMS_MAX_LEVEL {
            return false;
        }
        let cost = comms_cost(cur + 1);
        if self.xp < cost {
            return false;
        }
        self.xp -= cost;
        self.comms[branch] += 1;
        true
    }

    pub fn buy_service(&mut self) -> bool {
        let next = self.services + 1;
        let cost = service_cost(next);
        if self.xp < cost {
            return false;
        }
        self.xp -= cost;
        self.services = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_xp(xp: u32) -> ResearchState {
        ResearchState {
            xp,
            total_xp: xp,
            ..Default::default()
        }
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
        let mut r = with_xp(100);
        assert!(r.buy_comms(VHF));
        assert!(r.buy_comms(SATCOM));
        assert_eq!(r.link_range(), 22.0);
        assert!((r.squad_attack_range() - 7.2).abs() < 1e-6);
        assert_eq!(r.squad_damage(), 3);
    }

    #[test]
    fn lte_widens_comms_range() {
        // LTE is a communications upgrade: it widens link range so sensor
        // contacts can be shared farther. It must not touch squad HP (there
        // is no HP bonus to assert — link_range is the only LTE effect).
        let mut r = with_xp(100);
        assert!(r.buy_comms(LTE));
        assert_eq!(r.link_range(), 24.0);
        assert!(r.buy_comms(LTE));
        assert!(r.buy_comms(LTE));
        assert_eq!(r.link_range(), 36.0);
        // VHF and LTE stack.
        let mut r = with_xp(100);
        assert!(r.buy_comms(VHF));
        assert!(r.buy_comms(LTE));
        assert_eq!(r.link_range(), 28.0);
    }

    #[test]
    fn hf_jam_resistance_steps() {
        let mut r = with_xp(100);
        assert_eq!(r.jammed_damage(4, true), 2); // no HF: halved
        assert!(r.buy_comms(HF));
        assert_eq!(r.jammed_damage(4, true), 3); // Lv1: -1
        assert!(r.buy_comms(HF));
        assert_eq!(r.jammed_damage(4, true), 4); // Lv2: immune
    }

    #[test]
    fn services_stack() {
        let mut r = with_xp(200);
        assert!(r.buy_service()); // Voice
        assert!(r.buy_service()); // BFT (friendly positions; no fire bonus)
        assert!(r.buy_service()); // Plans
        assert_eq!(r.squad_attack_range(), 7.0);
        assert!(r.buy_service()); // Digital Fires
        assert_eq!(r.squad_damage(), 3);
        assert_eq!(r.attack_cooldown(), 1.1);
    }
}
