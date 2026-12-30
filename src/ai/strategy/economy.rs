//! Decides what each AI player buys next.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::seq::IteratorRandom;
use rand::Rng;
use crate::ai::goals::types::{GoalQueue, UnifiedGoal};
use crate::ai::USER_ID;
use crate::core::checkpoints::Progress;
use crate::core::components::{Building, BuildingType, ProductionQueue, ResourceGatherer, ResourceSource, ResourceType, RTSUnit, Team};
use crate::core::constants::movement::TERRAIN_SIZE;
use crate::core::resources::{PlayerTeams, Stockpile, Stockpiles};
use crate::levels::Level;
use crate::rts::construction::BuildRules;
use crate::world::building_grid::BuildingGrid;
use crate::world::fog_of_war::FogOfWar;
use crate::world::static_terrain::StaticTerrainHeights;

/// Distance from the Queen at which new buildings are placed.
const BUILDING_DISTANCE: f32 = 280.0;
/// Nurseries farther than this from the Queen are expansions.
const HOME_RADIUS: f32 = 420.0;
/// An expansion goes to nectar this far from every other Nursery and Queen, and stands this close to it.
const EXPANSION_SPACING: f32 = 550.0;
const EXPANSION_GAP: f32 = 80.0;
/// Extra workers each expansion supports.
const EXPANSION_WORKERS: usize = 4;
/// A building with this many units queued has enough to do.
const FULL_QUEUE: usize = 2;

#[derive(SystemParam)]
pub(crate) struct Economy<'w, 's> {
    level: Res<'w, Level>,
    progress: Res<'w, Progress>,
    time: Res<'w, Time>,
    rules: BuildRules<'w, 's>,
    sources: Query<'w, 's, (Entity, &'static ResourceSource, &'static Transform)>,
    fog: Res<'w, FogOfWar>,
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
    /// Workers first, then any expansion that is due, then the army. Returns `None` to save up.
    fn next_purchase(&self, player_id: u8, team: Team) -> Option<UnifiedGoal> {
        let &Stockpile { nectar, .. } = self.stockpiles.0.get(&player_id)?;
        let queen = self.least_busy(player_id, BuildingType::Queen)?;
        let workers = self.workers.iter().filter(|unit| unit.player_id == player_id).count();
        let expansions = self.expansions(player_id, queen.position);
        if workers + queen.queued < self.level.ai.workers + expansions * EXPANSION_WORKERS {
            let unit_type = team.workers().choose(&mut rand::thread_rng())?;
            let can_buy = queen.queued < FULL_QUEUE && nectar >= unit_type.build_cost_nectar();
            return can_buy.then_some(UnifiedGoal::BuildUnit { building: queen.entity, unit_type, player_id });
        }

        let is_due = (expansions + 1) as f32 * self.level.ai.expand_every <= self.time.elapsed_secs();
        if let Some(position) = self.expansion_site(player_id, queen.position).filter(|_| is_due) {
            let building_type = BuildingType::Nursery;
            let can_buy = nectar >= building_type.build_cost_nectar();
            return can_buy.then_some(UnifiedGoal::BuildBuilding { building_type, position, player_id });
        }

        self.next_army_purchase(player_id, team, queen.position)
    }

    /// Somewhere to raise fighters, then fighters, adding buildings when all are busy.
    fn next_army_purchase(&self, player_id: u8, team: Team, queen: Vec3) -> Option<UnifiedGoal> {
        let &Stockpile { nectar, chitin, .. } = self.stockpiles.0.get(&player_id)?;
        let options = team.military()
            .filter(|unit| chitin >= unit.build_cost_chitin() && self.progress.is_discovered(player_id, *unit));
        // Advanced fighters when possible: they are the best value for nectar.
        let advanced = options.clone().filter(|unit| unit.build_cost_chitin() > 0.0);
        let mut rng = rand::thread_rng();
        let unit_type = advanced.choose(&mut rng).or_else(|| options.clone().choose(&mut rng))?;
        let building_type = unit_type.required_building();
        match self.least_busy(player_id, building_type.clone()) {
            Some(producer) if producer.queued < FULL_QUEUE => {
                // Wait until any fighter is affordable, or the cheap ones would always win.
                let dearest = options.map(|unit| unit.build_cost_nectar()).fold(0.0, f32::max);
                (nectar >= dearest).then_some(UnifiedGoal::BuildUnit { building: producer.entity, unit_type, player_id })
            }
            _ if nectar >= building_type.build_cost_nectar() && !self.is_constructing(player_id, &building_type) => {
                let position = self.building_site(queen).filter(|site| self.rules.allow(player_id, *site))?;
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

    fn is_constructing(&self, player_id: u8, building_type: &BuildingType) -> bool {
        self.buildings.iter().any(|(_, b, ..)| b.player_id == player_id && !b.is_complete && b.building_type == *building_type)
    }

    /// Where workers of a player can deliver, now or once construction ends.
    fn dropoffs(&self, player_id: u8) -> impl Iterator<Item = Vec3> + '_ {
        self.buildings.iter()
            .filter(move |(_, b, ..)| b.player_id == player_id && b.building_type != BuildingType::WarriorChamber)
            .map(|(.., tf)| tf.translation)
    }

    /// How many expansions a player has.
    fn expansions(&self, player_id: u8, queen: Vec3) -> usize {
        self.dropoffs(player_id).filter(|dropoff| dropoff.distance(queen) > HOME_RADIUS).count()
    }

    /// A spot beside the known nectar nearest the Queen that is out of reach of the player's other buildings.
    fn expansion_site(&self, player_id: u8, queen: Vec3) -> Option<Vec3> {
        self.sources.iter()
            .filter(|(entity, source, _)| source.resource_type == ResourceType::Nectar && self.fog.has_seen(player_id, *entity))
            .map(|(.., tf)| tf.translation)
            .filter(|nectar| self.dropoffs(player_id).all(|dropoff| dropoff.distance(*nectar) > EXPANSION_SPACING))
            .filter_map(|nectar| self.building_grid.find_clear_position(nectar + (queen - nectar).normalize() * EXPANSION_GAP, &self.terrain))
            .filter(|site| self.rules.allow(player_id, *site))
            .min_by(|a, b| a.distance(queen).total_cmp(&b.distance(queen)))
    }

    /// A clear spot in a random direction from the Queen.
    fn building_site(&self, queen: Vec3) -> Option<Vec3> {
        const LIMIT: f32 = TERRAIN_SIZE - 100.0;
        let angle = rand::thread_rng().gen_range(0.0..std::f32::consts::TAU);
        let spot = queen + Quat::from_rotation_y(angle) * Vec3::X * BUILDING_DISTANCE;
        self.building_grid.find_clear_position(spot.clamp(Vec3::splat(-LIMIT), Vec3::splat(LIMIT)), &self.terrain)
    }
}
