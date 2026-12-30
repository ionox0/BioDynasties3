//! Combat events.
//!
//! All cross-system combat state changes flow through these events.

use bevy::prelude::*;
use crate::core::components::DamageType;

/// Fired by `combat_execution_system` when an attacker lands a hit.
/// Consumed by `damage_resolution_system`.
#[derive(Event, Debug, Clone)]
pub struct DamageEvent {
    pub attacker: Entity,
    pub target: Entity,
    pub damage: f32,
    pub damage_type: DamageType,
}

/// Fired by `damage_resolution_system` when a unit's health reaches zero.
/// Consumed by `death_system` (clear targets, leave corpse or despawn).
#[derive(Event, Debug, Clone)]
pub struct DeathEvent {
    pub entity: Entity,
    pub killer: Entity,
}

/// Fired as a building is constructed to restore a fraction of its max health.
/// Consumed by `apply_healing`.
#[derive(Event, Debug, Clone)]
pub struct HealEvent {
    pub entity: Entity,
    pub fraction: f32,
}

/// Fired by external systems (AI, UI) to assign a combat target.
/// Consumed by `combat_target_handler`.
#[derive(Event, Debug, Clone)]
pub struct CombatTargetEvent {
    pub attacker: Entity,
    pub target: Entity,
    /// If true, also send a movement event to get in range.
    pub move_to_range: bool,
}

/// Fired to clear a unit's combat target and halt movement.
/// Consumed by `combat_stop_handler`.
#[derive(Event, Debug, Clone)]
pub struct CombatStopEvent {
    pub entity: Entity,
}
