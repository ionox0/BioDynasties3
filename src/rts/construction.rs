//! Buildings: buying them, where they may stand, and the workers who construct them.
//!
//! ```text
//! SpawnBuildingEvent → spawn_building_sites (charges the owner, spawns an unfinished site)
//!   → call_builders (sends the nearest worker) or BuildEvent (a player's order)
//!   → construct_buildings (walks builders to the site, then raises it while they are there)
//! ```

use crate::ai::USER_ID;
use crate::core::components::*;
use crate::core::resources::Stockpiles;
use crate::core::GameSet;
use crate::entities::entity_factory::EntityFactory;
use crate::rts::combat::events::{CombatStopEvent, HealEvent};
use crate::rts::movement::events::{MovementTargetEvent, StopMovementEvent};
use crate::world::building_grid::BuildingGrid;
use crate::world::static_terrain::{StaticTerrainHeights, TerrainNormals};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// Nobody can build this close to an enemy building.
const TERRITORY_RADIUS: f32 = 900.0;
/// Gap to a site's edge within which workers build.
const BUILD_RANGE: f32 = 30.0;

pub struct ConstructionPlugin;

impl Plugin for ConstructionPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(BuildingGrid::new())
            .add_event::<SpawnBuildingEvent>()
            .add_event::<BuildEvent>()
            .add_event::<ConstructionCompletedEvent>()
            .add_systems(
                Update,
                (spawn_building_sites, call_builders, take_build_orders, construct_buildings).chain().in_set(GameSet::RtsUpdate),
            )
            .add_observer(apply_terrain_tilt_to_building)
            .add_observer(settle_resource_on_terrain);
    }
}

/// Buys a building, which starts out as an unfinished site.
#[derive(Event, Debug, Clone)]
pub struct SpawnBuildingEvent {
    pub building_type: BuildingType,
    pub position: Vec3,
    pub player_id: u8,
}

/// Orders a worker to construct one of its own unfinished buildings.
#[derive(Event, Debug, Clone)]
pub struct BuildEvent {
    pub worker: Entity,
    pub site: Entity,
}

/// Fired when a building is finished.
#[derive(Event, Debug, Clone)]
pub struct ConstructionCompletedEvent;

/// Where players may build.
#[derive(SystemParam)]
pub struct BuildRules<'w, 's> {
    terrain: Res<'w, StaticTerrainHeights>,
    buildings: Query<'w, 's, (&'static Building, &'static Transform)>,
}

impl BuildRules<'_, '_> {
    /// Whether the ground is passable and outside every enemy's territory.
    pub fn allow(&self, player_id: u8, position: Vec3) -> bool {
        self.terrain.is_passable(position.x, position.z)
            && self.buildings.iter()
                .filter(|(building, _)| building.player_id != player_id)
                .all(|(_, tf)| tf.translation.xz().distance(position.xz()) > TERRITORY_RADIUS)
    }
}

/// Charges the player and spawns the site, or ignores the order if it is against the rules or too expensive.
fn spawn_building_sites(
    mut events: EventReader<SpawnBuildingEvent>,
    mut commands: Commands,
    mut building_grid: ResMut<BuildingGrid>,
    mut stockpiles: ResMut<Stockpiles>,
    rules: BuildRules,
) {
    for SpawnBuildingEvent { building_type, position, player_id } in events.read() {
        let cost = building_type.build_cost_nectar();
        let stockpile = stockpiles.get_or_insert_mut(*player_id);
        if stockpile.nectar < cost || !rules.allow(*player_id, *position) {
            continue;
        }
        stockpile.nectar -= cost;
        EntityFactory::spawn_building(&mut commands, building_type.clone(), *position, *player_id, false);
        building_grid.mark_circle(*position, building_type.exclusion_radius());
    }
}

type IsLivingWorker = (With<ResourceGatherer>, Without<Dying>);

/// Workers, and the means to put them to work on a site.
#[derive(SystemParam)]
struct Builders<'w, 's> {
    commands: Commands<'w, 's>,
    workers: Query<'w, 's, (Entity, &'static RTSUnit, &'static Transform, Has<Constructor>), IsLivingWorker>,
    combat_stops: EventWriter<'w, CombatStopEvent>,
}

impl Builders<'_, '_> {
    fn assign(&mut self, worker: Entity, site: Entity) {
        self.combat_stops.send(CombatStopEvent { entity: worker });
        self.commands.entity(worker).insert((Constructor(site), UnitState::Constructing));
    }

    fn nearest_free(&self, player_id: u8, position: Vec3) -> Option<Entity> {
        self.workers.iter()
            .filter(|(_, unit, _, is_building)| unit.player_id == player_id && !is_building)
            .min_by(|(_, _, a, _), (_, _, b, _)| a.translation.distance(position).total_cmp(&b.translation.distance(position)))
            .map(|(worker, ..)| worker)
    }
}

/// Sends the nearest worker to each new site. AI players also replace builders that are lost;
/// the user does so by right-clicking the site.
fn call_builders(sites: Query<(Entity, Ref<Building>, &Transform)>, constructors: Query<&Constructor>, mut builders: Builders) {
    for (site, building, tf) in &sites {
        let is_user_in_charge = building.player_id == USER_ID && !building.is_added();
        if building.is_complete || is_user_in_charge || constructors.iter().any(|constructor| constructor.0 == site) {
            continue;
        }
        if let Some(worker) = builders.nearest_free(building.player_id, tf.translation) {
            builders.assign(worker, site);
        }
    }
}

fn take_build_orders(mut events: EventReader<BuildEvent>, mut builders: Builders) {
    for &BuildEvent { worker, site } in events.read() {
        if builders.workers.contains(worker) {
            builders.assign(worker, site);
        }
    }
}

#[derive(SystemParam)]
struct WorkingBuilders<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Constructor, &'static UnitState, &'static Movement, &'static Transform), Without<Building>>,
}

/// Events that carry out construction.
#[derive(SystemParam)]
struct ConstructionEvents<'w> {
    moves: EventWriter<'w, MovementTargetEvent>,
    stops: EventWriter<'w, StopMovementEvent>,
    heals: EventWriter<'w, HealEvent>,
    completed: EventWriter<'w, ConstructionCompletedEvent>,
}

/// Walks builders to their sites and raises the buildings while they are there; more builders work faster.
/// Afterwards they go back to whatever they were gathering. Any other order takes them off the job.
fn construct_buildings(
    mut commands: Commands,
    builders: WorkingBuilders,
    mut sites: Query<(&mut Building, &mut Transform)>,
    mut events: ConstructionEvents,
    time: Res<Time>,
) {
    for (worker, &Constructor(site), state, movement, worker_tf) in &builders.query {
        if *state != UnitState::Constructing {
            commands.entity(worker).remove::<Constructor>();
            continue;
        }
        let Some((mut building, mut tf)) = sites.get_mut(site).ok().filter(|(building, _)| !building.is_complete) else {
            commands.entity(worker).remove::<Constructor>().insert(UnitState::Idle);
            events.stops.send(StopMovementEvent { entity: worker });
            continue;
        };
        let reach = building.building_type.collision_radius() + BUILD_RANGE;
        if worker_tf.translation.xz().distance(tf.translation.xz()) > reach {
            if movement.target_position.is_none_or(|target| target.xz().distance(tf.translation.xz()) > reach) {
                events.moves.send(MovementTargetEvent::new(worker, tf.translation));
            }
            continue;
        }
        if movement.target_position.is_some() {
            events.stops.send(StopMovementEvent { entity: worker });
        }
        let step = (time.delta_secs() / building.building_type.construction_time()).min(1.0 - building.progress);
        building.progress += step;
        building.is_complete = building.progress >= 1.0;
        tf.scale = Vec3::splat(building.scale());
        events.heals.send(HealEvent { entity: site, fraction: step * (1.0 - Building::SITE_HEALTH) });
        if building.is_complete {
            events.completed.send(ConstructionCompletedEvent);
        }
    }
}

fn apply_terrain_tilt_to_building(
    trigger: Trigger<OnAdd, Building>,
    mut transforms: Query<&mut Transform>,
    normals: Res<TerrainNormals>,
) {
    let Ok(mut tf) = transforms.get_mut(trigger.entity()) else { return };
    let normal = normals.get_normal(tf.translation.x, tf.translation.z);
    tf.rotation = Quat::from_rotation_arc(Vec3::Y, normal);
}

/// Rests a new resource on the ground, tilted to the slope and keeping its facing.
fn settle_resource_on_terrain(
    trigger: Trigger<OnAdd, ResourceSource>,
    mut transforms: Query<&mut Transform>,
    normals: Res<TerrainNormals>,
    heights: Res<StaticTerrainHeights>,
) {
    let Ok(mut tf) = transforms.get_mut(trigger.entity()) else { return };
    tf.translation.y = heights.get_height(tf.translation.x, tf.translation.z);
    let normal = normals.get_normal(tf.translation.x, tf.translation.z);
    tf.rotation = Quat::from_rotation_arc(tf.rotation * Vec3::Y, normal) * tf.rotation;
}
