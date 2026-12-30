//! Goal executors — consume `GoalQueue` and fire events.
//! No direct component mutations; all changes go through existing events.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::core::components::ResourceSource;
use crate::core::resources::Stockpiles;
use crate::rts::resource::events::SetTargetResourceEvent;
use crate::rts::movement::events::MovementTargetEvent;
use crate::rts::production::QueueProductionEvent;
use crate::rts::combat::events::CombatTargetEvent;
use crate::rts::combat::garrison::{GarrisonEvent, ReleaseGarrisonEvent};
use crate::rts::construction::SpawnBuildingEvent;
use super::types::{GoalQueue, UnifiedGoal};

/// Grouped event writers used by executor helpers.
#[derive(SystemParam)]
pub struct AiGoalWriters<'w> {
    pub set_target: EventWriter<'w, SetTargetResourceEvent>,
    pub move_events: EventWriter<'w, MovementTargetEvent>,
    pub queue_production: EventWriter<'w, QueueProductionEvent>,
    pub combat_target: EventWriter<'w, CombatTargetEvent>,
    pub garrison: EventWriter<'w, GarrisonEvent>,
    pub release_garrison: EventWriter<'w, ReleaseGarrisonEvent>,
    pub spawn_building: EventWriter<'w, SpawnBuildingEvent>,
}

/// Drains `GoalQueue` each frame and executes every goal via events.
pub fn goal_executor(
    mut goals: ResMut<GoalQueue>,
    mut writers: AiGoalWriters,
    mut stockpiles: ResMut<Stockpiles>,
    resources: Query<&ResourceSource>,
) {
    for goal in goals.0.drain(..) {
        match &goal {
            UnifiedGoal::AssignWorkerToResource { .. } => {
                execute_assign_worker(&goal, &mut writers, &resources);
            }
            UnifiedGoal::BuildUnit { building, unit_type, .. } => {
                writers.queue_production.send(QueueProductionEvent { building: *building, unit_type: *unit_type });
            }
            UnifiedGoal::AttackTarget { attacker, target } => {
                writers.combat_target.send(CombatTargetEvent {
                    attacker: *attacker,
                    target: *target,
                    move_to_range: true,
                });
            }
            UnifiedGoal::TakeCover { unit, building } => {
                writers.garrison.send(GarrisonEvent { unit: *unit, building: *building });
            }
            UnifiedGoal::LeaveCover { building } => {
                writers.release_garrison.send(ReleaseGarrisonEvent { building: *building });
            }
            UnifiedGoal::BuildBuilding { building_type, position, player_id } => {
                let cost = building_type.build_cost_nectar();
                let stockpile = stockpiles.get_or_insert_mut(*player_id);
                if stockpile.nectar >= cost {
                    stockpile.nectar -= cost;
                    writers.spawn_building.send(SpawnBuildingEvent {
                        building_type: building_type.clone(),
                        position: *position,
                        player_id: *player_id,
                    });
                }
            }
        }
    }
}

fn execute_assign_worker(
    goal: &UnifiedGoal,
    writers: &mut AiGoalWriters,
    resources: &Query<&ResourceSource>,
) {
    let UnifiedGoal::AssignWorkerToResource {
        worker,
        resource_entity,
        resource_type,
        resource_pos,
    } = goal
    else {
        return;
    };
    let is_available = resources
        .get(*resource_entity)
        .map(|r| r.amount > 0.0)
        .unwrap_or(false);
    if !is_available {
        return;
    }
    writers.set_target.send(SetTargetResourceEvent {
        gatherer: *worker,
        target_resource: *resource_entity,
        resource_type: resource_type.clone(),
    });
    writers.move_events.send(MovementTargetEvent::new(*worker, *resource_pos));
}
