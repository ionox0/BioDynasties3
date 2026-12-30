use bevy::prelude::*;
use super::types::{BuildingType, UnitType};

// Owned by: ConstructionPlugin (construct_buildings)
#[derive(Component, Debug, Clone)]
#[require(Garrison)]
pub struct Building {
    pub player_id: u8,
    pub building_type: BuildingType,
    /// How much of it is built, from 0 to 1.
    pub progress: f32,
    /// Unfinished buildings can't do anything.
    pub is_complete: bool,
}

impl Building {
    /// Fraction of its max health that a new site has. The rest comes with construction.
    pub const SITE_HEALTH: f32 = 0.1;

    /// Model scale, which grows during construction.
    pub fn scale(&self) -> f32 {
        const SITE_SCALE: f32 = 0.35;
        self.building_type.scale() * SITE_SCALE.lerp(1.0, self.progress)
    }
}

/// The site a worker is constructing, or on its way to.
// Owned by: ConstructionPlugin (call_builders, take_build_orders, construct_buildings)
#[derive(Component, Debug, Clone, Copy)]
pub struct Constructor(pub Entity);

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
/// - `rally`     — `ProductionPlugin` (set_rally_points, via events)
#[derive(Component, Debug, Clone, Default)]
pub struct ProductionQueue {
    pub queued: Vec<UnitType>,
    pub progress: f32,
    /// Where new units gather. Without one, they scatter around the building.
    pub rally: Option<Vec3>,
}
