use bevy::prelude::*;

/// Fired to assign a movement destination to a unit.
/// Units sent to the same destination share one flow field and settle in a crowd around it.
/// Consumed by MovementPlugin (apply_movement_targets).
// Owned by: MovementPlugin (apply_movement_targets)
#[derive(Event, Debug, Clone)]
pub struct MovementTargetEvent {
    pub entity: Entity,
    pub target_position: Vec3,
}

impl MovementTargetEvent {
    pub fn new(entity: Entity, target_position: Vec3) -> Self {
        Self { entity, target_position }
    }
}

/// Fired to halt a unit in place (clear target_position and velocity).
/// Consumed by MovementPlugin (stop_unit_movement).
// Owned by: MovementPlugin (stop_unit_movement)
#[derive(Event, Debug, Clone)]
pub struct StopMovementEvent {
    pub entity: Entity,
}

/// Fired by MovementPlugin when a unit exhausts its path and clears its target_position.
/// Signals arrival at the intended destination.
#[derive(Event, Debug, Clone)]
pub struct UnitArrivedEvent {
    pub entity: Entity,
}
