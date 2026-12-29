//! Automatic income, budget allocation, and unit production.

use super::TICK_DELTA_SECONDS;
use super::world::UnitKind;
use bevy::prelude::*;

pub const INCOME_PER_SECOND: f32 = 8.0;
pub const UNIT_BUILD_TIME: f32 = 8.0;
pub const STARTING_FUNDS: u32 = 1_000;

pub fn unit_cost(kind: UnitKind) -> u32 {
    match kind {
        UnitKind::Infantry => 35,
        UnitKind::Mortar => 55,
        UnitKind::Artillery => 85,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ProductionOrder {
    pub kind: UnitKind,
    pub remaining_seconds: f32,
}

#[derive(Resource)]
pub struct EconomyState {
    pub research_funds: f32,
    pub production_funds: f32,
    /// Share of automatic income assigned to production. Research receives
    /// the remainder, so the two buckets always add up to 100%.
    pub production_percent: u8,
    pub total_earned: f32,
    pub budget_popup_open: bool,
    pub pending: Option<ProductionOrder>,
    pub next_unit_id: u32,
}

impl Default for EconomyState {
    fn default() -> Self {
        // The opening grant uses the same split as automatic income.
        let production_percent = 60;
        let starting_funds = STARTING_FUNDS as f32;
        let production_funds = starting_funds * f32::from(production_percent) / 100.0;
        Self {
            research_funds: starting_funds - production_funds,
            production_funds,
            production_percent,
            total_earned: 0.0,
            budget_popup_open: false,
            pending: None,
            next_unit_id: 1,
        }
    }
}

impl EconomyState {
    pub fn research_percent(&self) -> u8 {
        100 - self.production_percent
    }

    pub fn allocate_income(&mut self, production_percent: u8) {
        self.production_percent = production_percent.min(100);
    }
}

/// Add automatic income to the two budget buckets once per simulation tick.
pub fn tick_income(mut economy: ResMut<EconomyState>) {
    let income = INCOME_PER_SECOND * TICK_DELTA_SECONDS;
    let production_share = f32::from(economy.production_percent) / 100.0;
    economy.production_funds += income * production_share;
    economy.research_funds += income * (1.0 - production_share);
    economy.total_earned += income;
}

/// Advance the one-slot production queue and deploy completed units at HQ.
pub fn advance_production(
    mut commands: Commands,
    mut economy: ResMut<EconomyState>,
    icons: Res<super::icons::IconSet>,
    terrain: Res<super::terrain::TerrainData>,
    mut log: ResMut<super::EventLog>,
) {
    let Some(order) = economy.pending.as_mut() else {
        return;
    };
    order.remaining_seconds -= TICK_DELTA_SECONDS;
    if order.remaining_seconds > 0.0 {
        return;
    }

    let order = economy.pending.take().expect("completed production order");
    let id = economy.next_unit_id;
    economy.next_unit_id += 1;
    super::world::spawn_squad(&mut commands, &icons, &terrain, id, order.kind);
    log.push(format!("{} {} deployed at HQ", order.kind.label(), id));
}
