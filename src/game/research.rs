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

impl ResearchState {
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
