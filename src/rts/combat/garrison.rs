//! Garrisons: units hide inside their own buildings and burst out when anything nearby is attacked.
//!
//! Hidden units don't exist in the world, only as `Occupant`s, so nothing can see or hit them.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::core::components::*;
use crate::core::GameSet;
use crate::entities::entity_factory::EntityFactory;
use crate::rts::movement::events::{MovementTargetEvent, StopMovementEvent};
use crate::rts::teams::TeamSelectedEvent;
use crate::world::building_grid::BuildingGrid;
use crate::world::static_terrain::StaticTerrainHeights;
use super::cc::HELP_RANGE;
use super::events::{CombatStopEvent, DamageEvent};

/// Gap to a building's edge at which units step inside.
const ENTER_RANGE: f32 = 15.0;

/// Orders a unit into one of its own buildings.
#[derive(Event, Debug, Clone)]
pub struct GarrisonEvent {
    pub unit: Entity,
    pub building: Entity,
}

/// Brings out everyone inside a building.
#[derive(Event, Debug, Clone)]
pub struct ReleaseGarrisonEvent {
    pub building: Entity,
}

pub struct GarrisonPlugin;

impl Plugin for GarrisonPlugin {
    fn build(&self, app: &mut App) {
        app.add_event::<GarrisonEvent>()
            .add_event::<ReleaseGarrisonEvent>()
            .add_systems(Update, send_to_garrison.in_set(GameSet::RtsUpdate))
            // Before deaths, so units escape a building that falls to a single hit.
            .add_systems(Update, empty_garrisons.after(super::call_for_help).before(super::death_system))
            // After every Update system is done with the units going inside.
            .add_systems(PostUpdate, (enter_buildings, convert_to_new_team));
    }
}

type IsLivingUnit = (With<Combat>, Without<Dying>);

#[derive(SystemParam)]
struct LivingUnits<'w, 's> {
    query: Query<'w, 's, (), IsLivingUnit>,
}

/// Events that send a unit to a building.
#[derive(SystemParam)]
struct GarrisonOrders<'w> {
    combat_stops: EventWriter<'w, CombatStopEvent>,
    moves: EventWriter<'w, MovementTargetEvent>,
}

fn send_to_garrison(
    mut commands: Commands,
    mut events: EventReader<GarrisonEvent>,
    units: LivingUnits,
    buildings: Query<(&Building, &Transform)>,
    mut orders: GarrisonOrders,
) {
    for &GarrisonEvent { unit, building } in events.read() {
        let Ok((building_data, tf)) = buildings.get(building) else { continue };
        if !building_data.is_complete || !units.query.contains(unit) {
            continue;
        }
        orders.combat_stops.send(CombatStopEvent { entity: unit });
        orders.moves.send(MovementTargetEvent::new(unit, tf.translation));
        commands.entity(unit).insert((UnitState::Moving, Entering(building)));
    }
}

type EnteringData = (Entity, &'static Entering, &'static RTSUnit, &'static UnitState, &'static RTSHealth, &'static Transform, &'static CollisionRadius);

#[derive(SystemParam)]
struct EnteringUnits<'w, 's> {
    query: Query<'w, 's, EnteringData>,
}

#[derive(SystemParam)]
struct Entrances<'w, 's> {
    query: Query<'w, 's, (&'static Transform, &'static CollisionRadius, &'static mut Garrison)>,
}

/// Takes units inside once they reach their building. Those that were stopped, drawn into a fight,
/// or find it full or gone stay outside.
fn enter_buildings(
    mut commands: Commands,
    units: EnteringUnits,
    mut entrances: Entrances,
    mut stops: EventWriter<StopMovementEvent>,
) {
    for (entity, entering, unit, state, health, tf, radius) in &units.query {
        if *state != UnitState::Moving {
            commands.entity(entity).remove::<Entering>();
            continue;
        }
        let entrance = entrances.query.get_mut(entering.0).ok().filter(|(.., garrison)| !garrison.is_full());
        let (Some((building_tf, building_radius, mut garrison)), Some(unit_type)) = (entrance, unit.unit_type) else {
            commands.entity(entity).remove::<Entering>();
            stops.send(StopMovementEvent { entity });
            continue;
        };
        let distance = tf.translation.xz().distance(building_tf.translation.xz());
        if distance - radius.radius - building_radius.radius > ENTER_RANGE {
            continue;
        }
        garrison.0.push(Occupant { unit_type, health: health.current / health.max });
        commands.entity(entity).despawn_recursive();
    }
}

type OccupiedData = (Entity, &'static Building, &'static Transform, &'static mut Garrison);

#[derive(SystemParam)]
struct Garrisons<'w, 's> {
    query: Query<'w, 's, OccupiedData>,
}

/// What it takes to put units back into the world.
#[derive(SystemParam)]
struct Exits<'w, 's> {
    commands: Commands<'w, 's>,
    asset_server: Res<'w, AssetServer>,
    terrain: Res<'w, StaticTerrainHeights>,
    building_grid: Res<'w, BuildingGrid>,
}

/// Empties buildings on request, and those near a unit or building of the same side that is hit.
/// From there `call_for_help` sends the units after the attackers.
fn empty_garrisons(
    mut hits: EventReader<DamageEvent>,
    mut releases: EventReader<ReleaseGarrisonEvent>,
    victims: Query<(&RTSUnit, &Transform)>,
    mut garrisons: Garrisons,
    mut exits: Exits,
) {
    let victims: Vec<_> = hits.read().filter_map(|hit| victims.get(hit.target).ok()).collect();
    let released: Vec<_> = releases.read().map(|release| release.building).collect();
    for (entity, building, tf, mut garrison) in garrisons.query.iter_mut().filter(|(.., garrison)| !garrison.0.is_empty()) {
        let is_alarmed = victims.iter().any(|(victim, victim_tf)| {
            victim.player_id == building.player_id && victim_tf.translation.distance(tf.translation) <= HELP_RANGE
        });
        if is_alarmed || released.contains(&entity) {
            exits.burst_out(building, tf.translation, std::mem::take(&mut garrison.0));
        }
    }
}

impl Exits<'_, '_> {
    /// Spawns `occupants` in a ring around their building.
    fn burst_out(&mut self, building: &Building, center: Vec3, occupants: Vec<Occupant>) {
        let spacing = std::f32::consts::TAU / occupants.len() as f32;
        for (i, Occupant { unit_type, health }) in occupants.into_iter().enumerate() {
            let edge = center + Quat::from_rotation_y(i as f32 * spacing) * Vec3::X * building.building_type.exclusion_radius();
            let position = self.building_grid.find_clear_position(edge, &self.terrain).unwrap_or(edge);
            let unit = EntityFactory::spawn_unit(&mut self.commands, &self.asset_server, unit_type, position, building.player_id);
            self.commands.entity(unit).entry::<RTSHealth>().and_modify(move |mut full| full.current *= health);
        }
    }
}

/// Swaps hidden units for the new team's equivalents when a player switches team.
fn convert_to_new_team(mut events: EventReader<TeamSelectedEvent>, mut garrisons: Query<(&Building, &mut Garrison)>) {
    for ev in events.read() {
        for (_, mut garrison) in garrisons.iter_mut().filter(|(building, _)| building.player_id == ev.player_id) {
            for occupant in &mut garrison.0 {
                occupant.unit_type = ev.team.counterpart(occupant.unit_type);
            }
        }
    }
}
