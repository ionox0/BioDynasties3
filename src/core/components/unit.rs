use std::sync::Arc;
use bevy::prelude::*;
use super::types::UnitType;

/// Authoritative top-level activity state. Each owning system writes only its variants.
// Owned by: UnitCommandsPlugin (Moving), ResourceStatePlugin (gathering variants),
//           ConstructionPlugin (Constructing), PatrolPlugin (Patrolling), CombatPlugin (combat variants). All may write Idle.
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
    // Patrol-owned
    Patrolling,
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

/// A trail the unit walks back and forth along whenever it isn't fighting.
// Owned by: PatrolPlugin (start_patrols, walk_patrols). Player orders other than attacks remove it.
#[derive(Component, Debug, Clone)]
pub struct Patrol {
    pub trail: Arc<[Vec3]>,
    /// Index of the point the unit is heading for.
    pub next: usize,
    pub is_returning: bool,
}

impl Patrol {
    pub fn new(trail: Arc<[Vec3]>) -> Self {
        Self { trail, next: 0, is_returning: false }
    }

    pub fn point(&self) -> Vec3 {
        self.trail[self.next]
    }

    /// Heads for the next point, turning back at either end.
    pub fn advance(&mut self) {
        if self.next == 0 {
            self.is_returning = false;
        } else if self.next + 1 == self.trail.len() {
            self.is_returning = true;
        }
        self.next = if self.is_returning { self.next - 1 } else { self.next + 1 };
    }
}

/// Marker for non-interactive decoration entities.
// Owned by: ScenePlugin (world setup)
#[derive(Component, Debug, Clone)]
pub struct EnvironmentObject;
