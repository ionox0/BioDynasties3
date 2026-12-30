use bevy::prelude::*;
use super::types::UnitType;

/// Authoritative top-level activity state. Each owning system writes only its variants.
// Owned by: UnitCommandsPlugin (Moving), ResourceStatePlugin (gathering variants),
//           ConstructionPlugin (Constructing), CombatPlugin (combat variants). All may write Idle.
#[derive(Component, Debug, Clone, PartialEq, Copy, Default)]
pub enum UnitState {
    #[default]
    Idle,
    // Movement-owned
    Moving,
    // Resource-owned
    MovingToResource,
    Gathering,
    ReturningToBase,
    DeliveringResources,
    // Construction-owned
    Constructing,
    // Combat-owned
    InCombat,
    MovingToAttack,
    MovingToCombat,
}

/// Core identity component present on every RTS unit.
// Owned by: spawn sites (scene setup, AI spawner)
#[derive(Component, Debug, Clone)]
pub struct RTSUnit {
    pub player_id: u8,
    pub unit_type: Option<UnitType>,
}

/// Marker for non-interactive decoration entities.
// Owned by: ScenePlugin (world setup)
#[derive(Component, Debug, Clone)]
pub struct EnvironmentObject;
