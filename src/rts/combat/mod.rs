//! Combat systems.
//!
//! ## Component ownership
//!
//! | Component            | Owner                       |
//! |----------------------|-----------------------------|
//! | `Combat.target`      | `combat_target_handler`     |
//! | `Combat.is_attacking`| `combat_execution_system`   |
//! | `RTSHealth`          | `damage_resolution_system`, `apply_healing`, `health_regen_system` |
//! | `Dying`              | `damage_resolution_system`  |
//! | `CombatState`        | `update_combat_states`      |
//!
//! ## Unit combat state machine
//!
//! ```text
//!            ┌──────── target dies or escapes / CombatStopEvent ───────────┐
//!            │                                                             │
//!            ▼                                                             │
//!       ╔════════╗   enemy enters   ┌────────────────────┐  in range  ┌──────────┐
//!       ║  Idle  ║   VISION_RANGE   │  MovingToAttack /  │──────────▶ │ InCombat │──▶ DamageEvent
//!       ╚════════╝─────────────────▶│  MovingToCombat    │            │          │    per cooldown
//!                                   └────────────────────┘            └──────────┘
//!                                            ▲                              │
//!                                            └──────── target leaves range ─┘
//! ```
//!
//! ## System order each Update frame
//!
//! ```text
//! combat_target_handler    (CombatTargetEvent → Combat.target)
//! combat_stop_handler      (CombatStopEvent   → clear Combat)
//! target_management_system (validate + auto-acquire targets)
//! combat_execution_system  (attack + MovementTargetEvent / StopMovementEvent)
//! damage_resolution_system (DamageEvent → RTSHealth, DeathEvent)
//! retaliate_on_attack      (DamageEvent → CombatTargetEvent for the victim)
//! return_to_post           (idle helpers → MovementTargetEvent back to their Post)
//! call_for_help            (DamageEvent → CombatTargetEvent for its idle neighbours, spread over the enemies there)
//! apply_healing            (HealEvent → RTSHealth)
//! health_regen_system
//! count_kills              (DeathEvent → ProgressEvent for the killer's player)
//! death_system             (DeathEvent → corpse or despawn, clear targets)
//! ```

pub mod events;
pub mod garrison;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::utils::HashMap;
use rand::Rng;
use crate::core::components::*;
use crate::core::GameSet;
use crate::core::proximity_grid::ProximityGrid;
use crate::core::checkpoints::Feat;
use crate::rts::discovery::ProgressEvent;
use crate::rts::movement::events::{MovementTargetEvent, StopMovementEvent};
use crate::rts::resource::GatheringState;
use crate::world::fog_of_war::FogOfWar;
use self::events::{CombatStopEvent, CombatTargetEvent, DamageEvent, DeathEvent, HealEvent};

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct CombatSet;

/// Units that can still be hit: they have health and aren't dying.
type Alive = (With<RTSHealth>, Without<Dying>);
type CombatantData = (Entity, &'static mut Combat, &'static Transform, &'static RTSUnit, Option<&'static UnitState>);
type AttackerData = (Entity, &'static RTSUnit, &'static mut Combat, &'static Transform, &'static CollisionRadius, Option<&'static Movement>);
type CanFight = (With<Combat>, Without<Dying>);
type IsFighter = (With<Combat>, Without<ResourceGatherer>, Without<Dying>);
type DefenderData = (Entity, &'static RTSUnit, &'static UnitState, &'static Transform, Has<Post>, Has<Patrol>);
type CombatStateData = (&'static mut CombatState, &'static Combat, Option<&'static Movement>, &'static mut UnitState);

#[derive(SystemParam)]
pub(crate) struct AliveUnits<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Transform, &'static RTSUnit), Alive>,
    removed: RemovedComponents<'w, 's, RTSUnit>,
}

#[derive(SystemParam)]
pub(crate) struct CombatTargets<'w, 's> {
    query: Query<'w, 's, (&'static Transform, &'static CollisionRadius, Has<Movement>), Alive>,
}

/// Units that pick their own targets. Gatherers only fight when ordered to or hit.
#[derive(SystemParam)]
pub(crate) struct CombatUnits<'w, 's> {
    query: Query<'w, 's, CombatantData, Without<ResourceGatherer>>,
}

#[derive(SystemParam)]
pub(crate) struct AttackingUnits<'w, 's> {
    query: Query<'w, 's, AttackerData>,
}

#[derive(SystemParam)]
pub(crate) struct HealthyUnits<'w, 's> {
    query: Query<'w, 's, (Entity, &'static mut RTSHealth), Without<Dying>>,
}

#[derive(SystemParam)]
pub(crate) struct CombatStateUnits<'w, 's> {
    query: Query<'w, 's, CombatStateData, Without<Dying>>,
}

#[derive(SystemParam)]
pub(crate) struct AliveUnitTransforms<'w, 's> {
    query: Query<'w, 's, &'static Transform, Alive>,
}

/// Units that fight back when hit, and whether each is a gatherer.
#[derive(SystemParam)]
pub(crate) struct Retaliators<'w, 's> {
    query: Query<'w, 's, (&'static UnitState, Has<ResourceGatherer>), CanFight>,
}

/// Units that leave a corpse (buildings don't).
#[derive(SystemParam)]
pub(crate) struct MortalUnits<'w, 's> {
    query: Query<'w, 's, &'static RTSHealth, (With<RTSUnit>, Without<Building>)>,
}

/// Every living fighter and what it is doing.
#[derive(SystemParam)]
pub(crate) struct Defenders<'w, 's> {
    query: Query<'w, 's, DefenderData, IsFighter>,
    /// Everyone who can fight, on any side.
    combatants: Query<'w, 's, (Entity, &'static RTSUnit, &'static Transform, &'static Combat), CanFight>,
}

/// Fighters that went to help others.
#[derive(SystemParam)]
pub(crate) struct Helpers<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Post, &'static UnitState, &'static Movement, &'static Transform), Without<Dying>>,
}

/// Everything that makes a unit act alive. Removed on death, leaving just the model.
type LivingComponents = (
    RTSUnit, Position, Movement, Route, Climbing, ProximityCellTracker, Selectable,
    RTSHealth, Combat, CombatState, Post, Patrol, Entering, UnitState, (ResourceGatherer, GatheringState, Constructor),
);

/// Units that just gained a `Combat` component.
#[derive(SystemParam)]
pub(crate) struct NewFighters<'w, 's> {
    query: Query<'w, 's, Entity, Added<Combat>>,
}

/// Events the attack loop sends to other systems.
#[derive(SystemParam)]
pub(crate) struct CombatOrders<'w> {
    damage: EventWriter<'w, DamageEvent>,
    moves: EventWriter<'w, MovementTargetEvent>,
    stops: EventWriter<'w, StopMovementEvent>,
}

// ─── Constants ───────────────────────────────────────────────────────────────

pub(crate) mod cc {
    pub const REGEN_DELAY: f32 = 5.0;
    pub const ATTACK_RANGE_MARGIN: f32 = 0.8;
    pub const TARGET_POSITION_RATIO: f32 = 0.7;
    pub const GRID_CELL_SIZE: f32 = 150.0;
    pub const VISION_RANGE: f32 = 120.0;
    /// Units give up on a target that gets this much farther away than the closest they came to it.
    pub const PURSUIT_RANGE: f32 = 40.0;
    /// Units pass over a target for one this much farther away per unit already on it.
    pub const CROWDING: f32 = 40.0;
    /// Idle fighters this close to a unit or building under attack come to its aid.
    pub const HELP_RANGE: f32 = 500.0;
    /// Helpers this close to their post count as back.
    pub const POST_RADIUS: f32 = 60.0;
    /// Seconds before a unit may notice a target it gave up on again.
    pub const PURSUIT_REST: f32 = 4.0;
    /// Each hit deals its base damage times a random factor in this range.
    pub const DAMAGE_ROLL: std::ops::RangeInclusive<f32> = 0.85..=1.15;
    /// Chitin in a corpse per point of the unit's max health.
    pub const CHITIN_PER_HEALTH: f32 = 0.25;
    /// Seconds before a corpse disappears.
    pub const CORPSE_DURATION: f32 = 60.0;
}

// ─── Spatial target grid ─────────────────────────────────────────────────────

/// Proximity grid mapping Entity → (world position, player_id) for fast target queries.
pub type CombatTargetGrid = ProximityGrid<Entity, (Vec3, u8)>;

#[derive(Resource)]
pub struct TargetGrid(pub CombatTargetGrid);

impl Default for TargetGrid {
    fn default() -> Self {
        Self(CombatTargetGrid::new(cc::GRID_CELL_SIZE))
    }
}

impl TargetGrid {
    pub fn query_nearby(&self, position: Vec3, range: f32) -> Vec<(Entity, Vec3, u8)> {
        self.0
            .query_nearby_with_keys(position)
            .into_iter()
            .filter(|(_, (pos, _))| position.distance(*pos) <= range)
            .map(|(entity, (pos, pid))| (entity, *pos, *pid))
            .collect()
    }
}

/// How many units are on each target.
#[derive(Default)]
struct Crowds(HashMap<Entity, u32>);

impl Crowds {
    fn join(&mut self, target: Entity) {
        *self.0.entry(target).or_default() += 1;
    }

    /// Picks the nearest enemy, passing over those that already have units on them, and joins it.
    fn pick(&mut self, from: Vec3, enemies: impl Iterator<Item = (Entity, Vec3)>) -> Option<Entity> {
        let cost = |(entity, pos): &(Entity, Vec3)| {
            from.distance(*pos) + cc::CROWDING * self.0.get(entity).copied().unwrap_or(0) as f32
        };
        let (target, _) = enemies.min_by(|a, b| cost(a).total_cmp(&cost(b)))?;
        self.join(target);
        Some(target)
    }
}

// ─── Plugin ──────────────────────────────────────────────────────────────────

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TargetGrid>()
            .add_event::<DamageEvent>()
            .add_event::<DeathEvent>()
            .add_event::<HealEvent>()
            .add_event::<CombatTargetEvent>()
            .add_event::<CombatStopEvent>()
            .add_systems(
                Update,
                (
                    combat_target_handler,
                    combat_stop_handler,
                    target_management_system,
                    combat_execution_system,
                    damage_resolution_system,
                    retaliate_on_attack,
                    return_to_post, // Before the call, or new helpers would count as already back.
                    call_for_help,
                    apply_healing,
                    health_regen_system,
                    count_kills, // Before `death_system`, which strips killers that died too.
                    death_system,
                )
                    .chain()
                    .in_set(CombatSet)
                    .in_set(GameSet::RtsUpdate),
            )
            .add_systems(
                Update,
                (add_combat_state_to_fighters, update_combat_states)
                    .chain()
                    .after(CombatSet)
                    .in_set(GameSet::RtsUpdate),
            );
    }
}

// ─── Event handlers ──────────────────────────────────────────────────────────

/// Handles `CombatTargetEvent` — assigns `Combat.target`, sets `UnitState::MovingToAttack`,
/// and optionally triggers movement.
fn combat_target_handler(
    mut commands: Commands,
    mut target_events: EventReader<CombatTargetEvent>,
    mut move_events: EventWriter<MovementTargetEvent>,
    mut combat_q: Query<&mut Combat>,
    transform_q: Query<&Transform>,
) {
    for ev in target_events.read() {
        let Ok(mut combat) = combat_q.get_mut(ev.attacker) else { continue };
        combat.target = Some(ev.target);
        combat.closest_approach = f32::INFINITY;
        combat.auto_attack = true;
        commands.entity(ev.attacker).insert(UnitState::MovingToAttack);
        if ev.move_to_range {
            if let Ok(target_tf) = transform_q.get(ev.target) {
                move_events.send(MovementTargetEvent::new(ev.attacker, target_tf.translation));
            }
        }
    }
}

/// Handles `CombatStopEvent` — clears combat state only.
/// Does NOT send StopMovementEvent: every caller also issues a MovementTargetEvent,
/// so stopping movement here would race with that command and leave the unit stuck.
fn combat_stop_handler(
    mut stop_events: EventReader<CombatStopEvent>,
    mut combat_q: Query<&mut Combat>,
) {
    for ev in stop_events.read() {
        let Ok(mut combat) = combat_q.get_mut(ev.entity) else { continue };
        combat.target = None;
        combat.is_attacking = false;
        combat.auto_attack = false;
    }
}

// ─── Target management ───────────────────────────────────────────────────────

/// Refreshes the target proximity grid, validates existing targets, and auto-acquires new ones.
fn target_management_system(
    mut combatants: CombatUnits,
    mut alive: AliveUnits,
    mut target_events: EventWriter<CombatTargetEvent>,
    mut target_grid: ResMut<TargetGrid>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs();
    for entity in alive.removed.read() {
        target_grid.0.remove_item(entity);
    }
    for (entity, transform, unit) in alive.query.iter() {
        target_grid.0.update_item(entity, transform.translation, (transform.translation, unit.player_id));
    }

    // Idle units choose again below, so only the others count.
    let mut crowds = Crowds::default();
    for (_, combat, _, _, activity) in combatants.query.iter() {
        let Some(target) = combat.target.filter(|_| !is_idle(activity)) else { continue };
        crowds.join(target);
    }

    for (attacker, mut combat, transform, unit, activity) in combatants.query.iter_mut() {
        if let Some(target) = combat.target {
            if alive.query.get(target).is_err() {
                combat.target = None;
            }
        }
        if combat.target.is_some() && !combat.auto_attack {
            continue;
        }
        // Only auto-acquire from idle or on patrol — respect active player move orders.
        let is_patrolling = activity == Some(&UnitState::Patrolling);
        if !is_idle(activity) && !is_patrolling {
            continue;
        }
        let nearby = target_grid.query_nearby(transform.translation, cc::VISION_RANGE);
        let escaped = combat.escaped.filter(|(_, when)| now - when < cc::PURSUIT_REST).map(|(entity, _)| entity);
        combat.closest_approach = f32::INFINITY;
        let enemies = nearby
            .into_iter()
            .filter(|(entity, _, pid)| *pid != unit.player_id && Some(*entity) != escaped)
            .map(|(entity, pos, _)| (entity, pos));
        let target = crowds.pick(transform.translation, enemies);
        if !is_patrolling {
            combat.target = target;
        } else if let Some(target) = target {
            // Patrollers are on the move, so they need a new destination too.
            target_events.send(CombatTargetEvent { attacker, target, move_to_range: true });
        }
    }
}

fn is_idle(activity: Option<&UnitState>) -> bool {
    activity.is_none_or(|state| *state == UnitState::Idle)
}

// ─── Execution & damage ──────────────────────────────────────────────────────

/// Moves units toward their target, gives up on ones that escape or leave their player's sight, and fires `DamageEvent` when in range.
fn combat_execution_system(
    mut attackers: AttackingUnits,
    targets: CombatTargets,
    mut orders: CombatOrders,
    fog: Res<FogOfWar>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs();
    for (attacker, unit, mut combat, atf, acol, movement) in attackers.query.iter_mut() {
        let Some(target) = combat.target else {
            combat.is_attacking = false;
            continue;
        };
        let Ok((ttf, tcol, can_flee)) = targets.query.get(target) else {
            combat.target = None;
            combat.is_attacking = false;
            continue;
        };
        let edge_dist = atf.translation.distance(ttf.translation) - acol.radius - tcol.radius;
        if can_flee && (has_escaped(&combat, edge_dist) || !fog.is_in_sight(unit.player_id, ttf.translation)) {
            combat.target = None;
            combat.escaped = Some((target, now));
            combat.is_attacking = false;
            orders.stops.send(StopMovementEvent { entity: attacker });
            continue;
        }
        combat.closest_approach = combat.closest_approach.min(edge_dist);
        if edge_dist > combat.attack_range * cc::ATTACK_RANGE_MARGIN {
            let dir = (ttf.translation - atf.translation).normalize();
            let dest = ttf.translation - dir * (combat.attack_range * cc::TARGET_POSITION_RATIO);
            if movement.is_none_or(|m| m.target_position.is_none()) {
                orders.moves.send(MovementTargetEvent::new(attacker, dest));
            }
            combat.is_attacking = false;
            continue;
        }
        orders.stops.send(StopMovementEvent { entity: attacker });
        strike_if_ready(&mut combat, attacker, target, now, &mut orders.damage);
    }
}

/// Whether a target the unit had got close to has pulled away again.
/// Targets out of sight don't count: units ordered onto them may have to take a detour.
fn has_escaped(combat: &Combat, distance: f32) -> bool {
    combat.closest_approach <= cc::VISION_RANGE && distance > combat.closest_approach.max(0.0) + cc::PURSUIT_RANGE
}

/// In range: lands a hit once the attack cooldown has elapsed.
fn strike_if_ready(combat: &mut Combat, attacker: Entity, target: Entity, now: f32, damage: &mut EventWriter<DamageEvent>) {
    if now - combat.last_attack_time < combat.attack_cooldown {
        return;
    }
    combat.last_attack_time = now;
    combat.is_attacking = true;
    damage.send(DamageEvent {
        attacker,
        target,
        damage: combat.attack_damage * rand::thread_rng().gen_range(cc::DAMAGE_ROLL),
        damage_type: damage_type_for(&combat.attack_type),
    });
}

/// Applies `DamageEvent` to `RTSHealth`, then emits `DeathEvent` if health reaches zero.
fn damage_resolution_system(
    mut commands: Commands,
    mut damage_events: EventReader<DamageEvent>,
    mut living: HealthyUnits,
    mut death_events: EventWriter<DeathEvent>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs();
    for ev in damage_events.read() {
        let Ok((target_entity, mut health)) = living.query.get_mut(ev.target) else { continue };
        let actual = apply_armor(ev.damage, health.armor, &ev.damage_type);
        health.current = (health.current - actual).max(0.0);
        health.last_damage_time = now;
        if health.current <= 0.0 {
            commands.entity(target_entity).insert(Dying);
            death_events.send(DeathEvent { entity: target_entity, killer: ev.attacker });
        }
    }
}

// ─── Regeneration & death ────────────────────────────────────────────────────

fn apply_healing(mut events: EventReader<HealEvent>, mut living: HealthyUnits) {
    for event in events.read() {
        let Ok((_, mut health)) = living.query.get_mut(event.entity) else { continue };
        health.current = (health.current + health.max * event.fraction).min(health.max);
    }
}

/// Regenerates health for units not in active combat after a delay.
fn health_regen_system(
    mut health_q: Query<(&mut RTSHealth, Option<&UnitState>)>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs();
    for (mut health, unit_state) in health_q.iter_mut() {
        let in_active_combat = unit_state.is_some_and(|us| matches!(
            us,
            UnitState::InCombat | UnitState::MovingToAttack | UnitState::MovingToCombat
        ));
        if in_active_combat { continue; }
        if health.current < health.max
            && now - health.last_damage_time >= cc::REGEN_DELAY
            && health.regeneration_rate > 0.0
        {
            health.current = (health.current + health.regeneration_rate * time.delta_secs()).min(health.max);
        }
    }
}

fn count_kills(mut deaths: EventReader<DeathEvent>, units: Query<&RTSUnit>, mut progress: EventWriter<ProgressEvent>) {
    let killers = deaths.read().filter_map(|death| units.get(death.killer).ok());
    progress.send_batch(killers.map(|unit| ProgressEvent { player_id: unit.player_id, feat: Feat::Kills, amount: 1.0 }));
}

/// Clears dead entities as combat targets. Units become corpses holding chitin; buildings despawn.
fn death_system(
    mut commands: Commands,
    mut death_events: EventReader<DeathEvent>,
    mut combat_q: Query<&mut Combat>,
    units: MortalUnits,
) {
    for ev in death_events.read() {
        for mut combat in combat_q.iter_mut() {
            if combat.target == Some(ev.entity) {
                combat.target = None;
                combat.is_attacking = false;
            }
        }
        let Some(mut ec) = commands.get_entity(ev.entity) else { continue };
        let Ok(health) = units.query.get(ev.entity) else {
            ec.despawn_recursive();
            continue;
        };
        ec.remove::<LivingComponents>().insert((
            ResourceSource { resource_type: ResourceType::Chitin, amount: health.max * cc::CHITIN_PER_HEALTH },
            Decay(Timer::from_seconds(cc::CORPSE_DURATION, TimerMode::Once)),
        ));
    }
}

// ─── Damage math ─────────────────────────────────────────────────────────────

fn damage_type_for(attack_type: &AttackType) -> DamageType {
    match attack_type {
        AttackType::Melee => DamageType::Physical,
        AttackType::Siege => DamageType::Siege,
    }
}

fn apply_armor(base: f32, armor: f32, damage_type: &DamageType) -> f32 {
    let reduction = match damage_type {
        DamageType::Physical => armor / (armor + 100.0),
        DamageType::Siege => (armor * 0.1) / (armor * 0.1 + 100.0),
    };
    base * (1.0 - reduction)
}


/// When a unit takes damage, immediately retarget the attacker. Gatherers go back to work afterwards,
/// and keep going if they are on the move or building, so they can be pulled out of danger.
/// Units already in combat don't step toward it; the attack loop moves them if it's out of range.
fn retaliate_on_attack(
    mut damage_events: EventReader<DamageEvent>,
    retaliators: Retaliators,
    mut target_events: EventWriter<CombatTargetEvent>,
) {
    for ev in damage_events.read() {
        let Ok((state, is_gatherer)) = retaliators.query.get(ev.target) else { continue };
        if is_gatherer && matches!(state, UnitState::Moving | UnitState::Constructing) {
            continue;
        }
        let move_to_range = *state != UnitState::InCombat;
        target_events.send(CombatTargetEvent { attacker: ev.target, target: ev.attacker, move_to_range });
    }
}

/// Sends idle and patrolling fighters near a unit or building under attack to fight its attacker and the enemies around it.
/// Answers one hit per frame: helpers only count as busy once their orders are carried out.
fn call_for_help(
    mut damage_events: EventReader<DamageEvent>,
    victims: Query<(&RTSUnit, &Transform)>,
    defenders: Defenders,
    mut target_events: EventWriter<CombatTargetEvent>,
    mut commands: Commands,
) {
    let call = damage_events.read().find_map(|ev| Some((victims.get(ev.attacker).ok()?, victims.get(ev.target).ok()?)));
    let Some(((_, attacker_tf), (victim, victim_tf))) = call else { return };
    let enemies: Vec<_> = defenders.combatants.iter()
        .filter(|(_, unit, tf, _)| unit.player_id != victim.player_id && tf.translation.distance(attacker_tf.translation) <= cc::VISION_RANGE)
        .map(|(entity, _, tf, _)| (entity, tf.translation))
        .collect();
    let mut crowds = Crowds::default();
    defenders.combatants.iter().filter_map(|(_, _, _, combat)| combat.target).for_each(|target| crowds.join(target));

    for (helper, unit, state, tf, has_post, has_patrol) in &defenders.query {
        let is_near = tf.translation.distance(victim_tf.translation) <= cc::HELP_RANGE;
        let has_target = defenders.combatants.get(helper).is_ok_and(|(_, _, _, combat)| combat.target.is_some());
        let is_free = matches!(state, UnitState::Idle | UnitState::Patrolling) && !has_target;
        if unit.player_id != victim.player_id || !is_near || !is_free {
            continue;
        }
        let Some(target) = crowds.pick(tf.translation, enemies.iter().copied()) else { return };
        target_events.send(CombatTargetEvent { attacker: helper, target, move_to_range: true });
        if !has_post && !has_patrol {
            commands.entity(helper).insert(Post(tf.translation));
        }
    }
}

/// Walks helpers back once the fight is over, so attackers can't lure a whole army away from its base.
/// A move order from the player replaces the post.
fn return_to_post(mut commands: Commands, helpers: Helpers, mut move_events: EventWriter<MovementTargetEvent>) {
    for (entity, post, state, movement, tf) in &helpers.query {
        let is_idle = *state == UnitState::Idle;
        if *state == UnitState::Moving || (is_idle && tf.translation.distance(post.0) < cc::POST_RADIUS) {
            commands.entity(entity).remove::<Post>();
        } else if is_idle && movement.target_position.is_none() {
            move_events.send(MovementTargetEvent::new(entity, post.0));
        }
    }
}

fn add_combat_state_to_fighters(
    mut commands: Commands,
    new_fighters: NewFighters,
) {
    for entity in new_fighters.query.iter() {
        commands.entity(entity).insert((CombatState::default(), UnitState::Idle));
    }
}

fn update_combat_states(
    mut units: CombatStateUnits,
    alive_transforms: AliveUnitTransforms,
    time: Res<Time>,
) {
    let now = time.elapsed_secs();
    for (mut state, combat, movement, mut unit_state) in units.query.iter_mut() {
        let is_on_patrol = *unit_state == UnitState::Patrolling && combat.target.is_none();
        if is_on_patrol || is_busy_elsewhere(&unit_state) {
            continue;
        }
        let new_state = derive_combat_state(combat, movement, &alive_transforms.query);
        if new_state != *unit_state {
            state.last_state_change = now;
            *unit_state = new_state;
        }
        update_target_refs(&mut state, combat, &alive_transforms.query);
    }
}

fn is_busy_elsewhere(state: &UnitState) -> bool {
    matches!(
        state,
        UnitState::Moving
            | UnitState::MovingToResource
            | UnitState::Gathering
            | UnitState::ReturningToBase
            | UnitState::DeliveringResources
            | UnitState::Constructing
    )
}

fn derive_combat_state(
    combat: &Combat,
    movement: Option<&Movement>,
    targets: &Query<&Transform, (With<RTSHealth>, Without<Dying>)>,
) -> UnitState {
    let Some(target) = combat.target else { return UnitState::Idle };
    if targets.get(target).is_err() {
        return UnitState::Idle;
    }
    // `is_attacking` is set by the attack loop using the same edge-distance range check it strikes with.
    if combat.is_attacking {
        return UnitState::InCombat;
    }
    if movement.is_some_and(|m| m.target_position.is_some()) {
        UnitState::MovingToAttack
    } else {
        UnitState::MovingToCombat
    }
}

fn update_target_refs(
    state: &mut CombatState,
    combat: &Combat,
    targets: &Query<&Transform, (With<RTSHealth>, Without<Dying>)>,
) {
    let resolved = combat.target
        .and_then(|t| targets.get(t).ok().map(|tf| (t, tf.translation)));
    state.target_entity = resolved.map(|(e, _)| e);
    state.target_position = resolved.map(|(_, p)| p);
}
