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
//! | `ProductionQueue.rally`   | `set_rally_points`             | Event         |

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::Rng;
use crate::core::checkpoints::Progress;
use crate::core::components::*;
use crate::core::resources::Stockpiles;
use crate::entities::entity_factory::EntityFactory;
use crate::rts::movement::events::MovementTargetEvent;
use crate::rts::teams::TeamSelectedEvent;
use crate::world::building_grid::BuildingGrid;
use crate::world::static_terrain::StaticTerrainHeights;

/// How far new units scatter from a building without a rally point.
const SCATTER_RADIUS: f32 = 480.0;
const RALLY_COLOR: Color = Color::srgb(0.3, 0.6, 1.0);
/// Height of the drawn rally point above the ground.
const RALLY_HEIGHT: f32 = 3.0;
/// Length of the pieces its line is drawn in, to follow the terrain.
const RALLY_LINE_PIECE: f32 = 15.0;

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
            .add_event::<SetRallyPointEvent>()
            .add_systems(
                Update,
                (apply_production_queue_events, convert_queues_to_new_team, set_rally_points, production_queue_system, show_rally_points).chain(),
            );
    }
}

/// Fired by any system (AI executor, player UI) to enqueue a unit for production.
#[derive(Event, Debug, Clone)]
pub struct QueueProductionEvent {
    pub building: Entity,
    pub unit_type: UnitType,
}

/// Fired to change where a building's new units gather, or to clear it with `None`.
#[derive(Event, Debug, Clone)]
pub struct SetRallyPointEvent {
    pub building: Entity,
    pub rally: Option<Vec3>,
}

/// Applies `QueueProductionEvent`: charges the building's owner and queues the unit. Ignores it if they can't
/// afford it, have yet to discover the unit, or the building is unfinished.
fn apply_production_queue_events(
    mut events: EventReader<QueueProductionEvent>,
    mut buildings: Query<(&Building, &mut ProductionQueue)>,
    mut stockpiles: ResMut<Stockpiles>,
    discoveries: Res<Progress>,
) {
    for ev in events.read() {
        let Ok((building, mut queue)) = buildings.get_mut(ev.building) else { continue };
        if !building.is_complete || !discoveries.is_discovered(building.player_id, ev.unit_type) {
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

fn set_rally_points(mut events: EventReader<SetRallyPointEvent>, mut queues: Query<&mut ProductionQueue>) {
    for event in events.read() {
        if let Ok(mut queue) = queues.get_mut(event.building) {
            queue.rally = event.rally;
        }
    }
}

/// Marks the rally points of selected buildings, with a line from each building.
fn show_rally_points(mut gizmos: Gizmos, buildings: Query<(&ProductionQueue, &Selectable, &Transform)>, terrain: Res<StaticTerrainHeights>) {
    for (queue, selectable, tf) in &buildings {
        let Some(rally) = queue.rally.filter(|_| selectable.is_selected) else { continue };
        let mark = rally + Vec3::Y * RALLY_HEIGHT;
        let pieces = (tf.translation.distance(rally) / RALLY_LINE_PIECE).ceil().max(1.0);
        let line = (0..=pieces as usize).map(|i| tf.translation.lerp(rally, i as f32 / pieces));
        gizmos.linestrip(line.map(|pos| pos.with_y(terrain.get_height(pos.x, pos.z) + RALLY_HEIGHT)), RALLY_COLOR);
        gizmos.circle(Isometry3d::new(mark, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 12.0, RALLY_COLOR);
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
        let destination = queue.rally.unwrap_or_else(|| scatter(tf.translation, clearance, &spawn.terrain));
        spawn.move_events.send(MovementTargetEvent::new(spawned, destination));
    }
}

/// A random open spot around a building.
fn scatter(building: Vec3, clearance: f32, terrain: &StaticTerrainHeights) -> Vec3 {
    let mut rng = rand::thread_rng();
    let offset = Vec2::from_angle(rng.gen_range(0.0..std::f32::consts::TAU)) * rng.gen_range(clearance..SCATTER_RADIUS);
    let spot = terrain.find_passable_near(building.xz() + offset);
    Vec3::new(spot.x, terrain.get_height(spot.x, spot.y), spot.y)
}
