use bevy::prelude::*;
use crate::core::components::{BuildingType, ResourceType, UnitType};

/// A single AI goal with all parameters embedded.
#[derive(Debug, Clone)]
pub enum UnifiedGoal {
    /// Assign an idle worker to gather from a specific resource node.
    AssignWorkerToResource {
        worker: Entity,
        resource_entity: Entity,
        resource_type: ResourceType,
        resource_pos: Vec3,
    },
    /// Queue a unit for production. The strategy system resolves the building entity
    /// so the executor only needs to fire an event — no query required.
    BuildUnit {
        building: Entity,
        unit_type: UnitType,
        player_id: u8,
    },
    /// Order an AI unit to attack a specific target.
    AttackTarget {
        attacker: Entity,
        target: Entity,
    },
    /// Send an idle unit to look at a part of the map. It stays idle, so it takes up anything it finds on the way.
    Explore {
        unit: Entity,
        destination: Vec3,
    },
    /// Hide a fighter in one of its own buildings.
    TakeCover {
        unit: Entity,
        building: Entity,
    },
    /// Bring out everyone hiding in a building.
    LeaveCover {
        building: Entity,
    },
    /// Spawn a new building at the given position.
    BuildBuilding {
        building_type: BuildingType,
        position: Vec3,
        player_id: u8,
    },
}

/// Snapshot of the last non-empty goal batch, persists until the next batch.
/// Written by `snapshot_goals` (between generation and execution); read by debug UI.
#[derive(Resource, Default, Debug)]
pub struct GoalQueueSnapshot(pub Vec<UnifiedGoal>);

/// This frame's goals. Strategy systems push; `goal_executor` drains.
#[derive(Resource, Default, Debug)]
pub struct GoalQueue(pub Vec<UnifiedGoal>);
