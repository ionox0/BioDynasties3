//! Unit production system — player and AI agnostic.
//!
//! Any system fires `QueueProductionEvent { building, unit_type }` to schedule
//! a unit, paid for from its owner's stockpile. A per-building timer counts down and spawns the unit when ready.
//!
//! ## Component ownership
//!
//! | Field                     | Owner                          | Mechanism     |
//! |---------------------------|--------------------------------|---------------|
//! | `ProductionQueue.queued`  | `apply_production_queue_events`| Event         |
//! | `ProductionQueue.progress`| `production_queue_system`      | Direct write  |

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::Rng;
use crate::core::components::*;
use crate::core::resources::Stockpiles;
use crate::entities::entity_factory::EntityFactory;
use crate::rts::movement::events::MovementTargetEvent;
use crate::rts::teams::TeamSelectedEvent;
use crate::world::building_grid::BuildingGrid;
use crate::world::static_terrain::StaticTerrainHeights;

const RALLY_RADIUS: f32 = 480.0;

#[derive(SystemParam)]
struct SpawnAccess<'w> {
    terrain: Res<'w, StaticTerrainHeights>,
    building_grid: Res<'w, BuildingGrid>,
    move_events: EventWriter<'w, MovementTargetEvent>,
}

pub struct ProductionPlugin;

impl Plugin for ProductionPlugin {
    fn build(&self, app: &mut App) {
        app.add_event::<QueueProductionEvent>()
            .add_systems(
                Update,
                (apply_production_queue_events, convert_queues_to_new_team, production_queue_system).chain(),
            );
    }
}

/// Fired by any system (AI executor, player UI) to enqueue a unit for production.
#[derive(Event, Debug, Clone)]
pub struct QueueProductionEvent {
    pub building: Entity,
    pub unit_type: UnitType,
}

/// Applies `QueueProductionEvent`: charges the building's owner and queues the unit. Ignores it if they can't
/// afford it or the building is unfinished.
fn apply_production_queue_events(
    mut events: EventReader<QueueProductionEvent>,
    mut buildings: Query<(&Building, &mut ProductionQueue)>,
    mut stockpiles: ResMut<Stockpiles>,
) {
    for ev in events.read() {
        let Ok((building, mut queue)) = buildings.get_mut(ev.building) else { continue };
        if !building.is_complete {
            continue;
        }
        let stockpile = stockpiles.get_or_insert_mut(building.player_id);
        let (nectar, chitin) = (ev.unit_type.build_cost_nectar(), ev.unit_type.build_cost_chitin());
        if stockpile.nectar < nectar || stockpile.chitin < chitin {
            continue;
        }
        stockpile.nectar -= nectar;
        stockpile.chitin -= chitin;
        queue.queued.push(ev.unit_type);
    }
}

/// Replaces queued units with the new team's equivalents when a player switches team.
fn convert_queues_to_new_team(mut events: EventReader<TeamSelectedEvent>, mut queues: Query<(&Building, &mut ProductionQueue)>) {
    for ev in events.read() {
        for (_, mut queue) in queues.iter_mut().filter(|(building, _)| building.player_id == ev.player_id) {
            for unit_type in queue.queued.iter_mut().filter(|unit_type| !ev.team.units().contains(unit_type)) {
                *unit_type = ev.team.counterpart(*unit_type);
            }
        }
    }
}

/// Advances each building's production timer and spawns the next queued unit when ready.
fn production_queue_system(
    time: Res<Time>,
    mut buildings: Query<(&Building, &Transform, &mut ProductionQueue)>,
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut spawn: SpawnAccess,
) {
    for (building, tf, mut queue) in buildings.iter_mut() {
        let Some(unit_type) = queue.queued.first().cloned() else { continue };
        queue.progress += time.delta_secs();
        let unit_time = unit_type.build_time();
        if queue.progress < unit_time { continue; }
        queue.progress -= unit_time;
        queue.queued.remove(0);
        let clearance = building.building_type.exclusion_radius();
        let raw = tf.translation + Vec3::X * clearance;
        let pos = spawn.building_grid
            .find_clear_position(raw, &spawn.terrain)
            .unwrap_or_else(|| {
                let p = spawn.terrain.find_passable_near(raw.xz());
                Vec3::new(p.x, spawn.terrain.get_height(p.x, p.y), p.y)
            });
        let spawned = EntityFactory::spawn_unit(&mut commands, &asset_server, unit_type, pos, building.player_id);
        let mut rng = rand::thread_rng();
        let angle = rng.gen_range(0.0..std::f32::consts::TAU);
        let dist = rng.gen_range(clearance..RALLY_RADIUS);
        let rally_xz = spawn.terrain.find_passable_near((tf.translation + Vec3::new(angle.cos() * dist, 0.0, angle.sin() * dist)).xz());
        let rally = Vec3::new(rally_xz.x, spawn.terrain.get_height(rally_xz.x, rally_xz.y), rally_xz.y);
        spawn.move_events.send(MovementTargetEvent::new(spawned, rally));
    }
}
