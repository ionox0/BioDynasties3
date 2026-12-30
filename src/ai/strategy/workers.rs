//! Sends idle AI workers to gather nectar, and chitin for advanced fighters.

use std::collections::HashMap;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::ai::goals::types::{GoalQueue, UnifiedGoal};
use crate::ai::USER_ID;
use crate::core::components::{Building, BuildingType, ResourceGatherer, ResourceSource, ResourceType, RTSUnit, UnitState};

#[derive(SystemParam)]
pub(crate) struct Workers<'w, 's> {
    query: Query<'w, 's, (Entity, &'static RTSUnit, &'static UnitState, &'static ResourceGatherer)>,
}

#[derive(SystemParam)]
pub(crate) struct Sources<'w, 's> {
    query: Query<'w, 's, (Entity, &'static ResourceSource, &'static Transform)>,
}

/// One in this many of a player's workers gathers chitin from corpses whenever there are any.
const CHITIN_SHARE: usize = 4;

/// Sends each idle worker to the source nearest its Queen, which makes for the shortest trips.
/// Chitin gatherers also leave the nectar when a corpse turns up, once their hands are empty.
pub(crate) fn assign_workers(
    mut goals: ResMut<GoalQueue>,
    workers: Workers,
    sources: Sources,
    buildings: Query<(&Building, &Transform)>,
) {
    let mut counts: HashMap<u8, usize> = HashMap::new();
    // Sorted, so the same workers keep the same job.
    for (worker, unit, state, gatherer) in workers.query.iter().sort::<Entity>() {
        if unit.player_id == USER_ID {
            continue;
        }
        let count = counts.entry(unit.player_id).or_default();
        *count += 1;
        let queen = buildings.iter().find(|(b, _)| b.player_id == unit.player_id && b.building_type == BuildingType::Queen);
        let Some((_, queen_tf)) = queen else { continue };
        let corpse = if count.is_multiple_of(CHITIN_SHARE) { sources.nearest(ResourceType::Chitin, queen_tf.translation) } else { None };
        let can_switch = corpse.is_some() && gatherer.carried_amount == 0.0 && !sources.is_chitin(gatherer.target_resource);
        if *state != UnitState::Idle && !can_switch {
            continue;
        }
        let Some((resource_entity, source, tf)) = corpse.or_else(|| sources.nearest(ResourceType::Nectar, queen_tf.translation)) else { continue };
        goals.0.push(UnifiedGoal::AssignWorkerToResource {
            worker,
            resource_entity,
            resource_type: source.resource_type.clone(),
            resource_pos: tf.translation,
        });
    }
}

impl Sources<'_, '_> {
    fn nearest(&self, wanted: ResourceType, position: Vec3) -> Option<(Entity, &ResourceSource, &Transform)> {
        self.query.iter()
            .filter(|(_, source, _)| source.resource_type == wanted && source.amount > 0.0)
            .min_by(|(_, _, a), (_, _, b)| a.translation.distance(position).total_cmp(&b.translation.distance(position)))
    }

    fn is_chitin(&self, target: Option<Entity>) -> bool {
        target.and_then(|target| self.query.get(target).ok()).is_some_and(|(_, source, _)| source.resource_type == ResourceType::Chitin)
    }
}
