//! Player unit command system.
//!
//! Translates right-clicks on the highlighted entity into attack, gather and movement events,
//! or into a rally point when only buildings are selected.
//! Does not mutate any component directly.
//!
//! For AI units: send the same events (SetTargetResourceEvent + MovementTargetEvent)
//! from the AI goal system — the gathering loop is identical.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::core::components::*;
use crate::core::GameSet;
use crate::rts::combat::events::{CombatStopEvent, CombatTargetEvent};
use crate::rts::combat::garrison::GarrisonEvent;
use crate::rts::construction::BuildEvent;
use crate::rts::cursor_manager::CursorState;
use crate::rts::production::SetRallyPointEvent;
use crate::ui::placement::{handle_placement_cancel, BuildingPlacement, PlacementMode};
use crate::world::static_terrain::StaticTerrainHeights;
use crate::rts::resource::events::{ClearTargetResourceEvent, ResetCargoEvent, SetTargetResourceEvent};
use super::events::{MovementTargetEvent, UnitArrivedEvent};

pub struct UnitCommandsPlugin;

impl Plugin for UnitCommandsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                right_click_command,
                rally_command.before(handle_placement_cancel), // The same click cancels placement.
                clear_move_activity_on_arrival,
            )
                .in_set(GameSet::RtsUpdate),
        );
    }
}

/// A unit that can receive orders, plus whether it can gather and fight.
type OrderableUnitData = (Entity, &'static Selectable, Option<&'static ResourceGatherer>, Option<&'static Combat>);

type IsUnit = (With<RTSUnit>, Without<Building>);

#[derive(SystemParam)]
pub(crate) struct CommandTargets<'w, 's> {
    selectables: Query<'w, 's, OrderableUnitData, IsUnit>,
    units: Query<'w, 's, &'static RTSUnit>,
    buildings: Query<'w, 's, &'static Building>,
    resources: Query<'w, 's, (Entity, &'static Transform, &'static ResourceSource)>,
    move_events: EventWriter<'w, MovementTargetEvent>,
    set_target_events: EventWriter<'w, SetTargetResourceEvent>,
    clear_target_events: EventWriter<'w, ClearTargetResourceEvent>,
    reset_cargo_events: EventWriter<'w, ResetCargoEvent>,
    combat_target_events: EventWriter<'w, CombatTargetEvent>,
    combat_stop_events: EventWriter<'w, CombatStopEvent>,
    build_events: EventWriter<'w, BuildEvent>,
    garrison_events: EventWriter<'w, GarrisonEvent>,
    commands: Commands<'w, 's>,
}

/// Orders all selected units to act on the highlighted entity on right-click: attack an enemy,
/// construct or hide in their own building, gather a resource, or otherwise move to the clicked ground.
pub(crate) fn right_click_command(
    mouse_button: Res<ButtonInput<MouseButton>>,
    cursor: Res<CursorState>,
    mut targets: CommandTargets,
    terrain: Res<StaticTerrainHeights>,
) {
    if !mouse_button.just_pressed(MouseButton::Right) || cursor.is_over_ui {
        return;
    }

    let enemy = cursor.hovered.filter(|&entity| targets.units.get(entity).is_ok_and(|unit| unit.player_id != 1));
    let own_building = cursor.hovered
        .and_then(|entity| Some((entity, targets.buildings.get(entity).ok()?.is_complete)))
        .filter(|_| enemy.is_none());
    let resource_click = cursor.hovered
        .and_then(|entity| targets.resources.get(entity).ok())
        .map(|(entity, tf, source)| (entity, tf.translation, source.resource_type.clone()));
    let open = terrain.find_passable_near(cursor.world_position.xz());
    let ground_destination = Vec3::new(open.x, 0.0, open.y);

    let selected: Vec<(Entity, bool, bool, bool)> = targets.selectables.iter()
        .filter(|(_, sel, _, _)| sel.is_selected)
        .map(|(entity, _, gatherer, combat)| (entity, gatherer.is_some(), combat.is_some(), must_deliver_first(gatherer, &resource_click)))
        .collect();

    // Per-entity: state, resource target, combat stop, movement.
    for &(entity, has_gatherer, has_combat, must_deliver) in &selected {
        targets.commands.entity(entity).remove::<Entering>();
        // Attacks only interrupt a unit's job (gathering, patrolling); any other order replaces it.
        if let (Some(target), true) = (enemy, has_combat) {
            targets.combat_target_events.send(CombatTargetEvent { attacker: entity, target, move_to_range: true });
            continue;
        }
        targets.commands.entity(entity).remove::<Patrol>();
        if let (Some((site, false)), true) = (own_building, has_gatherer) {
            targets.build_events.send(BuildEvent { worker: entity, site });
            continue;
        }
        if has_gatherer {
            issue_gather_order(&mut targets, entity, &resource_click);
        }
        if let (Some((building, true)), true) = (own_building, has_combat) {
            targets.garrison_events.send(GarrisonEvent { unit: entity, building });
            continue;
        }
        if has_combat {
            targets.combat_stop_events.send(CombatStopEvent { entity });
        }
        if must_deliver {
            targets.commands.entity(entity).insert(UnitState::Idle); // Lets the gather cycle take over.
            continue;
        }
        targets.commands.entity(entity).insert(UnitState::Moving);
        // Only gatherers snap to resources, so corpses don't hijack army move orders.
        let destination = resource_click
            .as_ref()
            .filter(|_| has_gatherer)
            .map_or(ground_destination, |(_, pos, _)| *pos);
        targets.move_events.send(MovementTargetEvent::new(entity, destination));
    }
}

/// Sets the rally point of the selected buildings on right-click, unless units are selected too.
/// Right-clicking a building itself clears its rally point.
fn rally_command(
    mouse_button: Res<ButtonInput<MouseButton>>,
    (cursor, placement): (Res<CursorState>, Res<BuildingPlacement>),
    selectables: Query<(Entity, &Selectable, Has<Building>)>,
    terrain: Res<StaticTerrainHeights>,
    mut rallies: EventWriter<SetRallyPointEvent>,
) {
    if !mouse_button.just_pressed(MouseButton::Right) || cursor.is_over_ui || placement.mode != PlacementMode::None {
        return;
    }
    let selected = || selectables.iter().filter(|(_, selectable, _)| selectable.is_selected);
    if !selected().all(|(.., is_building)| is_building) {
        return;
    }
    let open = terrain.find_passable_near(cursor.world_position.xz());
    let point = Vec3::new(open.x, terrain.get_height(open.x, open.y), open.y);
    rallies.send_batch(selected().map(|(building, ..)| SetRallyPointEvent {
        building,
        rally: (cursor.hovered != Some(building)).then_some(point),
    }));
}

/// True for a full gatherer sent to more of what it already carries: it drops that off on the way.
fn must_deliver_first(gatherer: Option<&ResourceGatherer>, resource_click: &Option<(Entity, Vec3, ResourceType)>) -> bool {
    let (Some(gatherer), Some((_, _, clicked_type))) = (gatherer, resource_click) else { return false };
    gatherer.carried_amount >= gatherer.capacity && gatherer.resource_type.as_ref() == Some(clicked_type)
}

/// Points a gatherer at the clicked resource, or abandons its gather cycle (dropping cargo)
/// when ordered anywhere else so it doesn't drift back to gathering on arrival.
fn issue_gather_order(targets: &mut CommandTargets, gatherer: Entity, resource_click: &Option<(Entity, Vec3, ResourceType)>) {
    let Some((resource_entity, _, resource_type)) = resource_click else {
        targets.clear_target_events.send(ClearTargetResourceEvent { gatherer, clear_resource_type: true });
        targets.reset_cargo_events.send(ResetCargoEvent { gatherer });
        return;
    };
    targets.set_target_events.send(SetTargetResourceEvent {
        gatherer,
        target_resource: *resource_entity,
        resource_type: resource_type.clone(),
    });
}

/// Clears `UnitState::Moving` when a unit reaches its destination.
fn clear_move_activity_on_arrival(
    mut commands: Commands,
    mut arrived: EventReader<UnitArrivedEvent>,
    activity_q: Query<&UnitState>,
) {
    for ev in arrived.read() {
        if activity_q.get(ev.entity).is_ok_and(|a| *a == UnitState::Moving) {
            commands.entity(ev.entity).insert(UnitState::Idle);
        }
    }
}
