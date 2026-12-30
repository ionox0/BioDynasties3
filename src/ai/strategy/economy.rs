//! Decides what each AI player buys next.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::seq::IteratorRandom;
use rand::Rng;
use crate::ai::goals::types::{GoalQueue, UnifiedGoal};
use crate::ai::USER_ID;
use crate::core::components::{Building, BuildingType, ProductionQueue, ResourceGatherer, RTSUnit, Team};
use crate::core::constants::movement::TERRAIN_SIZE;
use crate::core::resources::{PlayerTeams, Stockpile, Stockpiles};
use crate::levels::Level;
use crate::world::building_grid::BuildingGrid;
use crate::world::static_terrain::StaticTerrainHeights;

/// Distance from the Queen at which new buildings are placed.
const BUILDING_DISTANCE: f32 = 280.0;
/// A building with this many units queued has enough to do.
const FULL_QUEUE: usize = 2;

#[derive(SystemParam)]
pub(crate) struct Economy<'w, 's> {
    level: Res<'w, Level>,
    teams: Res<'w, PlayerTeams>,
    stockpiles: Res<'w, Stockpiles>,
    terrain: Res<'w, StaticTerrainHeights>,
    building_grid: Res<'w, BuildingGrid>,
    buildings: Query<'w, 's, (Entity, &'static Building, &'static ProductionQueue, &'static Transform)>,
    workers: Query<'w, 's, &'static RTSUnit, With<ResourceGatherer>>,
}

/// A player's building with the shortest queue.
struct Producer {
    entity: Entity,
    position: Vec3,
    queued: usize,
}

/// Buys at most one thing per AI player, so purchases never compete for the same nectar.
pub(crate) fn spend_nectar(mut goals: ResMut<GoalQueue>, economy: Economy) {
    for (&player_id, &team) in economy.teams.0.iter().filter(|(id, _)| **id != USER_ID) {
        goals.0.extend(economy.next_purchase(player_id, team));
    }
}

impl Economy<'_, '_> {
    /// Workers first, then somewhere to raise fighters, then fighters, adding buildings when all are busy.
    /// Returns `None` to save up.
    fn next_purchase(&self, player_id: u8, team: Team) -> Option<UnifiedGoal> {
        let &Stockpile { nectar, chitin, .. } = self.stockpiles.0.get(&player_id)?;
        let queen = self.least_busy(player_id, BuildingType::Queen)?;
        let workers = self.workers.iter().filter(|unit| unit.player_id == player_id).count();
        if workers + queen.queued < self.level.ai.workers {
            let unit_type = team.workers().choose(&mut rand::thread_rng())?;
            let can_buy = queen.queued < FULL_QUEUE && nectar >= unit_type.build_cost_nectar();
            return can_buy.then_some(UnifiedGoal::BuildUnit { building: queen.entity, unit_type, player_id });
        }

        let options = team.military().filter(|unit| chitin >= unit.build_cost_chitin());
        let unit_type = options.clone().choose(&mut rand::thread_rng())?;
        let building_type = unit_type.required_building();
        match self.least_busy(player_id, building_type.clone()) {
            Some(producer) if producer.queued < FULL_QUEUE => {
                // Wait until any fighter is affordable, or the cheap ones would always win.
                let dearest = options.map(|unit| unit.build_cost_nectar()).fold(0.0, f32::max);
                (nectar >= dearest).then_some(UnifiedGoal::BuildUnit { building: producer.entity, unit_type, player_id })
            }
            _ if nectar >= building_type.build_cost_nectar() => {
                let position = self.building_site(queen.position)?;
                Some(UnifiedGoal::BuildBuilding { building_type, position, player_id })
            }
            _ => None,
        }
    }

    fn least_busy(&self, player_id: u8, building_type: BuildingType) -> Option<Producer> {
        self.buildings.iter()
            .filter(|(_, b, ..)| b.player_id == player_id && b.is_complete && b.building_type == building_type)
            .map(|(entity, _, queue, tf)| Producer { entity, position: tf.translation, queued: queue.queued.len() })
            .min_by_key(|producer| producer.queued)
    }

    /// A clear spot in a random direction from the Queen.
    fn building_site(&self, queen: Vec3) -> Option<Vec3> {
        const LIMIT: f32 = TERRAIN_SIZE - 100.0;
        let angle = rand::thread_rng().gen_range(0.0..std::f32::consts::TAU);
        let spot = queen + Quat::from_rotation_y(angle) * Vec3::X * BUILDING_DISTANCE;
        self.building_grid.find_clear_position(spot.clamp(Vec3::splat(-LIMIT), Vec3::splat(LIMIT)), &self.terrain)
    }
}
