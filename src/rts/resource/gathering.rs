//! Resource gathering subsystem.
//!
//! ## Component ownership
//!
//! | Component field                    | Owner                     | Mutation mechanism       |
//! |------------------------------------|---------------------------|--------------------------|
//! | `ResourceGatherer.target_resource` | `resource_state_system`   | Events (Set/ClearTarget) |
//! | `ResourceGatherer.carried_amount`  | `gathering_system`        | Direct write             |
//! | `ResourceGatherer.resource_type`   | `gathering_system`        | Direct write             |
//! | `GatheringState`                   | `update_gathering_states` | Derived each frame       |
//! | `ResourceSource.amount`            | `gathering_system`        | Direct write             |
//!
//! ## Gather cycle
//!
//! The trigger is the only player/AI difference — the loop below is shared.
//!
//! ```text
//!  [unit_commands right-click  OR  AI goal system]
//!  SetTargetResourceEvent + MovementTargetEvent(resource_pos)
//!                    │
//!                    ▼
//!          ┌──────────────────┐ ◄─────────────────────────────────────────┐
//!          │ MovingToResource │                                           │
//!          └────────┬─────────┘                                           │
//!                   │ movement cleared on arrival                         │
//!                   ▼                                                     │
//!            ┌────────────┐                                               │
//!            │  Gathering │  carried_amount += gather_rate * dt           │
//!            └──────┬─────┘  resource.amount  -= amount                   │
//!                   │                                                     │
//!           ┌───────┴────────────┐                                        │
//!     at capacity             depleted                                    │
//!           │                    └──► ClearTargetResourceEvent            │
//!           │                                  │                          │
//!           │                                  ▼                          │
//!           │                              ┌──────┐                       │
//!           │                              │ Idle │                       │
//!           │                              └──────┘                       │
//!           │ MovementTargetEvent(building_pos)                           │
//!           ▼                                                             │
//!  ┌─────────────────┐                                                    │
//!  │ ReturningToBase │                                                    │
//!  └────────┬────────┘                                                    │
//!           │ movement cleared on arrival                                 │
//!           ▼                                                             │
//!  ┌──────────────────────┐                                               │
//!  │  DeliveringResources │  Stockpiles += carried_amount                 │
//!  └──────────┬───────────┘  ResetCargoEvent  (cargo → 0)                 │
//!             │              target_resource preserved                    │
//!             │ MovementTargetEvent(resource_pos)                         │
//!             └───────────────────────────────────────────────────────────┘
//! ```
//!
//! `GatheringState` is **derived each frame** from `ResourceGatherer` + `Movement` —
//! never written directly. The state drives which branch of `gathering_system` runs.
//!
//! ## System order (each Update frame)
//!
//! ```text
//! add_gathering_state_to_gatherers
//!   → resource_state_system      (applies Set/Clear/Reset events → writes ResourceGatherer)
//!   → update_gathering_states    (derives GatheringState from ResourceGatherer + Movement)
//!   → gathering_system           (reads GatheringState, accumulates cargo, sends movement events)
//! ```

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::core::components::*;
use super::GatheringState;
use crate::core::checkpoints::Feat;
use crate::core::constants::resource_interaction::GATHERING_DISTANCE;
use crate::core::resources::Stockpiles;
use super::events::{CargoPickedUpEvent, ClearTargetResourceEvent, ResetCargoEvent, ResourceDepletedEvent};
use crate::rts::discovery::ProgressEvent;
use crate::rts::movement::events::{MovementTargetEvent, StopMovementEvent};

type GathererQuery<'w, 's> = Query<
    'w, 's,
    (Entity, &'static mut ResourceGatherer, &'static UnitState, &'static Transform, &'static RTSUnit),
    With<GatheringState>,
>;

type ResourceQuery<'w, 's> = Query<
    'w, 's,
    (&'static mut ResourceSource, &'static Transform),
    Without<RTSUnit>,
>;

#[derive(SystemParam)]
pub(super) struct GatheringCtx<'w, 's> {
    stockpiles: ResMut<'w, Stockpiles>,
    time: Res<'w, Time>,
    buildings: Query<'w, 's, (Entity, &'static Transform, &'static Building)>,
    movements: Query<'w, 's, &'static Movement>,
    move_events: EventWriter<'w, MovementTargetEvent>,
    stop_events: EventWriter<'w, StopMovementEvent>,
    clear_target_events: EventWriter<'w, ClearTargetResourceEvent>,
    reset_cargo_events: EventWriter<'w, ResetCargoEvent>,
    resource_depleted_events: EventWriter<'w, ResourceDepletedEvent>,
    cargo_picked_up_events: EventWriter<'w, CargoPickedUpEvent>,
    progress_events: EventWriter<'w, ProgressEvent>,
}

/// Core gathering loop — runs each frame for all active gatherers.
pub(super) fn gathering_system(
    mut gatherers: GathererQuery,
    mut resources: ResourceQuery,
    mut ctx: GatheringCtx,
) {
    for (entity, mut gatherer, unit_state, transform, unit) in gatherers.iter_mut() {
        match unit_state {
            UnitState::Gathering => {
                tick_gathering(entity, &mut gatherer, transform, &mut resources, &mut ctx);
            }
            UnitState::ReturningToBase | UnitState::DeliveringResources => {
                if tick_delivery(entity, &gatherer, unit, transform, &mut ctx) {
                    let next = gatherer.target_resource.and_then(|resource| resources.get(resource).ok());
                    if let Some((_, resource_tf)) = next {
                        ctx.move_events.send(MovementTargetEvent::new(entity, resource_tf.translation));
                    } else {
                        ctx.stop_events.send(StopMovementEvent { entity }); // Or it would push against the building forever.
                    }
                }
            }
            _ => {}
        }
    }
}

/// Accumulates cargo from the target resource each frame.
/// If the worker is too far away, sends a MovementTargetEvent to approach.
fn tick_gathering(
    entity: Entity,
    gatherer: &mut ResourceGatherer,
    transform: &Transform,
    resources: &mut ResourceQuery,
    ctx: &mut GatheringCtx,
) {
    let Some(resource_entity) = gatherer.target_resource else { return };
    let Ok((mut resource, resource_tf)) = resources.get_mut(resource_entity) else {
        ctx.clear_target_events.send(ClearTargetResourceEvent {
            gatherer: entity,
            clear_resource_type: gatherer.carried_amount == 0.0,
        });
        return;
    };

    let dist = (transform.translation.xz() - resource_tf.translation.xz()).length();
    if dist > GATHERING_DISTANCE {
        // Not at resource yet — send move command (handles post-delivery return too).
        ctx.move_events.send(MovementTargetEvent::new(entity, resource_tf.translation));
        return;
    }
    // Another worker may have emptied it earlier this frame.
    if gatherer.carried_amount >= gatherer.capacity || resource.amount <= 0.0 { return; }

    let dt = ctx.time.delta_secs();
    let gather_amt = (gatherer.gather_rate * dt)
        .min(gatherer.capacity - gatherer.carried_amount)
        .min(resource.amount);

    if gatherer.carried_amount == 0.0 && gather_amt > 0.0 {
        ctx.cargo_picked_up_events.send(CargoPickedUpEvent { gatherer: entity, source: resource_entity });
    }
    gatherer.carried_amount += gather_amt;
    gatherer.resource_type = Some(resource.resource_type.clone());
    resource.amount -= gather_amt;

    if resource.amount <= 0.0 {
        resource.amount = 0.0;
        ctx.resource_depleted_events.send(ResourceDepletedEvent { resource_entity });
    }
}

/// Deposits cargo into the player's stockpile when the worker reaches a dropoff building.
/// If not yet at the building, sends a MovementTargetEvent to travel there.
/// Returns `true` if the unit deposited this frame (caller should send it back to the resource).
fn tick_delivery(
    entity: Entity,
    gatherer: &ResourceGatherer,
    unit: &RTSUnit,
    transform: &Transform,
    ctx: &mut GatheringCtx,
) -> bool {
    let dropoffs = dropoffs(unit.player_id, &ctx.buildings);
    let nearest = dropoffs.iter().copied()
        .min_by(|(a, _), (b, _)| a.distance(transform.translation).total_cmp(&b.distance(transform.translation)));
    let Some((building_pos, dropoff_radius)) = nearest else {
        return false; // No valid building yet — worker waits.
    };

    let dist = (transform.translation.xz() - building_pos.xz()).length();
    if dist > dropoff_radius {
        // Any other destination is left over from before the worker loaded up.
        let is_heading_to_dropoff = ctx.movements.get(entity)
            .is_ok_and(|movement| movement.target_position.is_some_and(|target| dropoffs.iter().any(|(pos, _)| *pos == target)));
        if !is_heading_to_dropoff {
            ctx.move_events.send(MovementTargetEvent::new(entity, building_pos));
        }
        return false;
    }

    // At building — deposit and reset cargo.
    if let Some(resource_type) = &gatherer.resource_type {
        ctx.stockpiles
            .get_or_insert_mut(unit.player_id)
            .add(resource_type, gatherer.carried_amount);
        if *resource_type == ResourceType::Chitin {
            ctx.progress_events.send(ProgressEvent { player_id: unit.player_id, feat: Feat::ChitinDelivered, amount: gatherer.carried_amount });
        }
    }
    ctx.reset_cargo_events.send(ResetCargoEvent { gatherer: entity });
    true
}

/// Position and dropoff radius of each of `player_id`'s complete dropoff buildings.
fn dropoffs(player_id: u8, buildings: &Query<(Entity, &Transform, &Building)>) -> Vec<(Vec3, f32)> {
    buildings
        .iter()
        .filter(|(_, _, b)| {
            b.player_id == player_id
                && b.is_complete
                && matches!(b.building_type, BuildingType::Queen | BuildingType::Nursery)
        })
        .map(|(_, tf, b)| (tf.translation, b.building_type.dropoff_radius()))
        .collect()
}
