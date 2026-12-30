//! Spreads idle AI workers over the known nectar near their buildings, and sends some for chitin for advanced fighters.

use std::collections::HashMap;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::ai::goals::types::{GoalQueue, UnifiedGoal};
use crate::ai::USER_ID;
use super::scouting::Scouting;
use crate::core::components::{Building, BuildingType, Movement, ResourceGatherer, ResourceSource, ResourceType, RTSUnit, UnitState};

type WorkerData = (Entity, &'static RTSUnit, &'static UnitState, &'static Movement, &'static Transform, &'static ResourceGatherer);

#[derive(SystemParam)]
pub(crate) struct Workers<'w, 's> {
    query: Query<'w, 's, WorkerData>,
}

#[derive(SystemParam)]
pub(crate) struct Sources<'w, 's> {
    scouting: Scouting<'w>,
    query: Query<'w, 's, (Entity, &'static ResourceSource, &'static Transform)>,
}

/// One in this many of a player's workers gathers chitin from corpses whenever there are any.
const CHITIN_SHARE: usize = 4;
/// Extra distance a worker will go to avoid each worker already at a nectar source.
const CROWDING: f32 = 15.0;

/// Sends each idle worker to nectar near one of its dropoff buildings, preferring uncrowded sources.
/// Chitin gatherers also leave the nectar when a corpse turns up, once their hands are empty.
/// Workers who know of no nectar go looking for some.
pub(crate) fn assign_workers(
    mut goals: ResMut<GoalQueue>,
    workers: Workers,
    sources: Sources,
    buildings: Query<(&Building, &Transform)>,
) {
    let mut counts: HashMap<u8, usize> = HashMap::new();
    let mut crowds: HashMap<Entity, usize> = HashMap::new();
    for target in workers.query.iter().filter_map(|(.., gatherer)| gatherer.target_resource) {
        *crowds.entry(target).or_default() += 1;
    }
    // Sorted, so the same workers keep the same job.
    for (worker, unit, state, movement, worker_tf, gatherer) in workers.query.iter().sort::<Entity>() {
        if unit.player_id == USER_ID {
            continue;
        }
        let count = counts.entry(unit.player_id).or_default();
        *count += 1;
        let queen = buildings.iter().find(|(b, _)| b.player_id == unit.player_id && b.building_type == BuildingType::Queen);
        let Some((_, queen_tf)) = queen else { continue };
        let corpse = if count.is_multiple_of(CHITIN_SHARE) { sources.nearest_corpse(unit.player_id, queen_tf.translation) } else { None };
        let can_switch = corpse.is_some() && gatherer.carried_amount == 0.0 && !sources.is_chitin(gatherer.target_resource);
        if *state != UnitState::Idle && !can_switch {
            continue;
        }
        let Some((resource_entity, source, tf)) = corpse.or_else(|| sources.best_nectar(unit.player_id, &buildings, &crowds)) else {
            if movement.target_position.is_none() {
                let destination = sources.scouting.unexplored_ground(unit.player_id, worker_tf.translation);
                goals.0.extend(destination.map(|destination| UnifiedGoal::Explore { unit: worker, destination }));
            }
            continue;
        };
        *crowds.entry(resource_entity).or_default() += 1;
        goals.0.push(UnifiedGoal::AssignWorkerToResource {
            worker,
            resource_entity,
            resource_type: source.resource_type.clone(),
            resource_pos: tf.translation,
        });
    }
}

impl Sources<'_, '_> {
    /// Every source of `wanted` that a player has seen.
    fn known(&self, player_id: u8, wanted: ResourceType) -> impl Iterator<Item = (Entity, &ResourceSource, &Transform)> {
        self.query.iter().filter(move |(entity, source, _)| {
            source.resource_type == wanted && source.amount > 0.0 && self.scouting.fog.has_seen(player_id, *entity)
        })
    }

    fn nearest_corpse(&self, player_id: u8, position: Vec3) -> Option<(Entity, &ResourceSource, &Transform)> {
        self.known(player_id, ResourceType::Chitin)
            .min_by(|(_, _, a), (_, _, b)| a.translation.distance(position).total_cmp(&b.translation.distance(position)))
    }

    /// The known nectar with the shortest trips from any of a player's dropoff buildings, avoiding `crowds` of workers.
    fn best_nectar(
        &self,
        player_id: u8,
        buildings: &Query<(&Building, &Transform)>,
        crowds: &HashMap<Entity, usize>,
    ) -> Option<(Entity, &ResourceSource, &Transform)> {
        let dropoffs: Vec<_> = buildings.iter()
            .filter(|(b, _)| b.player_id == player_id && b.is_complete && b.building_type != BuildingType::WarriorChamber)
            .map(|(_, tf)| tf.translation)
            .collect();
        let effort = |entity: Entity, position: Vec3| {
            let trip = dropoffs.iter().map(|dropoff| dropoff.distance(position)).fold(f32::INFINITY, f32::min);
            trip + crowds.get(&entity).map_or(0.0, |&workers| workers as f32 * CROWDING)
        };
        self.known(player_id, ResourceType::Nectar)
            .min_by(|(a, _, a_tf), (b, _, b_tf)| effort(*a, a_tf.translation).total_cmp(&effort(*b, b_tf.translation)))
    }

    fn is_chitin(&self, target: Option<Entity>) -> bool {
        target.and_then(|target| self.query.get(target).ok()).is_some_and(|(_, source, _)| source.resource_type == ResourceType::Chitin)
    }
}
