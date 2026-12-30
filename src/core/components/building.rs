use bevy::prelude::*;
use super::types::{BuildingType, UnitType};

// Owned by: ConstructionPlugin (apply_construction_progress)
#[derive(Component, Debug, Clone)]
#[require(Garrison)]
pub struct Building {
    pub player_id: u8,
    pub building_type: BuildingType,
    pub construction_progress: f32,
    pub max_construction: f32,
    pub is_complete: bool,
}

// Owned by: ConstructionPlugin (construction_system)
#[derive(Component, Debug, Clone)]
pub struct Constructor {
    pub build_speed: f32,
    pub current_target: Option<Entity>,
}

/// Units hiding inside a building.
// Owned by: GarrisonPlugin (enter_buildings, empty_garrisons, convert_to_new_team)
#[derive(Component, Debug, Clone, Default)]
pub struct Garrison(pub Vec<Occupant>);

impl Garrison {
    pub const CAPACITY: usize = 10;

    pub fn is_full(&self) -> bool {
        self.0.len() >= Self::CAPACITY
    }
}

/// A unit inside a building.
#[derive(Debug, Clone)]
pub struct Occupant {
    pub unit_type: UnitType,
    /// Fraction of its max health, which it keeps while inside.
    pub health: f32,
}

/// Pending unit production queue for a building.
///
/// Field ownership:
/// - `queued`    — `ProductionPlugin` (apply_production_queue_events, via events)
/// - `progress`  — `ProductionPlugin` (production_queue_system, direct write)
#[derive(Component, Debug, Clone, Default)]
pub struct ProductionQueue {
    pub queued: Vec<UnitType>,
    pub progress: f32,
}
