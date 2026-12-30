//! Commands each AI player's army: hides fighters in its buildings and sends them at the user in waves.
//! It acts only on what the player can see, so a scout has to find the user's buildings first.
//! Fighters at home attack anyone who comes near, and answer hits without orders: see `call_for_help` in `rts/combat`.

use std::collections::HashMap;
use super::scouting::Scouting;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::ai::goals::types::{GoalQueue, UnifiedGoal};
use crate::ai::USER_ID;
use crate::core::components::{Building, Combat, Dying, Entering, Garrison, Movement, ResourceGatherer, RTSUnit, UnitState};
use crate::levels::Level;

/// Fighters attack units of the user that come this close to one of their buildings.
const GUARD_RANGE: f32 = 700.0;
/// A wave takes at least one in this many of the army, so a richer AI attacks harder.
const WAVE_SHARE: usize = 3;

type FighterData = (Entity, &'static RTSUnit, &'static UnitState, &'static Movement, &'static Transform);
type FighterItem<'a> = (Entity, &'a RTSUnit, &'a UnitState, &'a Movement, &'a Transform);
type IsFighter = (With<Combat>, Without<ResourceGatherer>, Without<Entering>, Without<Dying>);
type IsMobile = (With<Movement>, Without<Dying>);

#[derive(SystemParam)]
pub(crate) struct Fighters<'w, 's> {
    query: Query<'w, 's, FighterData, IsFighter>,
}

#[derive(SystemParam)]
pub(crate) struct StandingBuildings<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Building, &'static Garrison, &'static Transform), Without<Dying>>,
    scouting: Scouting<'w>,
}

/// Units that could be raiding a base.
#[derive(SystemParam)]
pub(crate) struct MobileUnits<'w, 's> {
    query: Query<'w, 's, (Entity, &'static RTSUnit, &'static Transform), IsMobile>,
}

#[derive(Default)]
enum ArmyState {
    /// Building up at home until there are enough fighters for a wave.
    #[default]
    Massing,
    Attacking(Wave),
}

/// Fighters sent at the user.
struct Wave {
    /// How many set out.
    size: usize,
    target: Entity,
    /// When each fighter sets off. Slower ones go first, so that all arrive together.
    departures: HashMap<Entity, f32>,
}

#[derive(Default)]
pub(crate) struct Army {
    state: ArmyState,
    waves_sent: usize,
    /// Fighter looking for the user's buildings while none are known.
    scout: Option<Entity>,
}

impl Army {
    /// Keeps one of `own` exploring until a building of the user is known, then calls it home. Takes it out of the army meanwhile.
    fn send_scout(&mut self, goals: &mut GoalQueue, player_id: u8, own: &mut Vec<FighterItem>, buildings: &StandingBuildings) {
        if buildings.nearest_user_building(player_id, Vec3::ZERO).is_some() {
            let home = buildings.query.iter().find(|(_, building, ..)| building.player_id == player_id);
            let retreat = self.scout.take().zip(home).map(|(unit, (.., tf))| UnifiedGoal::Explore { unit, destination: tf.translation });
            goals.0.extend(retreat);
            return;
        }
        if own.is_empty() {
            goals.0.extend(buildings.hidden(player_id).next().map(|(building, _)| UnifiedGoal::LeaveCover { building }));
        }
        let fastest_idle = || own.iter().filter(|(_, _, state, ..)| **state == UnitState::Idle).max_by(|a, b| a.3.max_speed.total_cmp(&b.3.max_speed));
        self.scout = self.scout.filter(|scout| own.iter().any(|(entity, ..)| entity == scout)).or_else(|| fastest_idle().map(|fighter| fighter.0));
        let Some(index) = own.iter().position(|(entity, ..)| Some(*entity) == self.scout) else { return };
        let (unit, _, state, movement, tf) = own.swap_remove(index);
        if *state == UnitState::Idle && movement.target_position.is_none() {
            let scouting = &buildings.scouting;
            let destination = scouting.unexplored_base(player_id).or_else(|| scouting.unexplored_ground(player_id, tf.translation));
            goals.0.extend(destination.map(|destination| UnifiedGoal::Explore { unit, destination }));
        }
    }
}

/// Sole writer of `Army`. Launches waves and keeps them on their target.
pub(crate) fn command_armies(
    mut goals: ResMut<GoalQueue>,
    mut armies: Local<HashMap<u8, Army>>,
    fighters: Fighters,
    buildings: StandingBuildings,
    (level, time, mobile): (Res<Level>, Res<Time>, MobileUnits),
) {
    let now = time.elapsed_secs();
    for player_id in (1..).take(level.teams.len()).filter(|id| *id != USER_ID) {
        let army = armies.entry(player_id).or_default();
        let mut own: Vec<_> = fighters.query.iter().filter(|(_, unit, ..)| unit.player_id == player_id).collect();
        army.send_scout(&mut goals, player_id, &mut own, &buildings);
        match &mut army.state {
            ArmyState::Massing => {
                let hidden: usize = buildings.hidden(player_id).map(|(_, count)| count).sum();
                let total = own.len() + hidden;
                let size = (level.ai.wave_size + army.waves_sent * level.ai.wave_growth).max(total / WAVE_SHARE);
                if now < level.ai.first_attack || total < size || army.scout.is_some() {
                    buildings.guard(&mut goals, player_id, own.iter(), &mobile);
                    continue;
                }
                if own.len() < size {
                    goals.0.extend(buildings.hidden(player_id).map(|(building, _)| UnifiedGoal::LeaveCover { building }));
                    continue;
                }
                let Some(wave) = Wave::launch(player_id, &own[..size], &buildings, now) else { continue };
                army.state = ArmyState::Attacking(wave);
                army.waves_sent += 1;
            }
            ArmyState::Attacking(wave) => {
                wave.departures.retain(|member, _| fighters.query.contains(*member));
                // Don't wait for the last one: a single straggler would hold up every later wave.
                if wave.departures.len() * 2 < wave.size {
                    army.state = ArmyState::Massing;
                    continue;
                }
                wave.press_on(&mut goals, &fighters, &buildings, now);
                let spare = own.iter().filter(|(entity, ..)| !wave.departures.contains_key(entity));
                buildings.guard(&mut goals, player_id, spare, &mobile);
            }
        }
    }
}

impl Wave {
    fn launch(player_id: u8, members: &[FighterItem], buildings: &StandingBuildings, now: f32) -> Option<Self> {
        let (.., tf) = members.first()?;
        let (target, destination) = buildings.nearest_user_building(player_id, tf.translation)?;
        let travel_time = |(_, _, _, movement, tf): &FighterItem| tf.translation.distance(destination) / movement.max_speed;
        let slowest = members.iter().map(travel_time).fold(0.0, f32::max);
        let departures = members.iter().map(|member| (member.0, now + slowest - travel_time(member))).collect();
        Some(Self { size: members.len(), target, departures })
    }

    /// Orders idle fighters that are due to leave onto the target, choosing a new one once it falls.
    fn press_on(&mut self, goals: &mut GoalQueue, fighters: &Fighters, buildings: &StandingBuildings, now: f32) {
        for (attacker, unit, state, _, tf) in fighters.query.iter_many(self.departures.keys()) {
            if *state != UnitState::Idle || now < self.departures[&attacker] { continue }
            if !buildings.query.contains(self.target) {
                let Some((target, _)) = buildings.nearest_user_building(unit.player_id, tf.translation) else { return };
                self.target = target;
            }
            goals.0.push(UnifiedGoal::AttackTarget { attacker, target: self.target });
        }
    }
}

/// Sends each idle fighter to the nearest of `shelters`.
fn take_cover<'a>(goals: &mut GoalQueue, fighters: impl Iterator<Item = &'a FighterItem<'a>>, shelters: &[(Entity, Vec3)]) {
    for &(unit, .., tf) in fighters.filter(|(_, _, state, ..)| **state == UnitState::Idle) {
        let distance = |(_, position): &&(Entity, Vec3)| position.distance(tf.translation);
        let Some(&(building, _)) = shelters.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))) else { return };
        goals.0.push(UnifiedGoal::TakeCover { unit, building });
    }
}

impl StandingBuildings<'_, '_> {
    /// Sends idle `fighters`, and any in hiding, at the nearest intruder. Without one, they hide.
    fn guard<'a>(&self, goals: &mut GoalQueue, player_id: u8, fighters: impl Iterator<Item = &'a FighterItem<'a>>, mobile: &MobileUnits) {
        let Some(target) = self.intruder(player_id, mobile) else {
            take_cover(goals, fighters, &self.shelters(player_id));
            return;
        };
        goals.0.extend(self.hidden(player_id).map(|(building, _)| UnifiedGoal::LeaveCover { building }));
        let idle = fighters.filter(|(_, _, state, ..)| **state == UnitState::Idle);
        goals.0.extend(idle.map(|&(attacker, ..)| UnifiedGoal::AttackTarget { attacker, target }));
    }

    /// The user's unit nearest to any of a player's buildings, if it is in sight and within `GUARD_RANGE`.
    fn intruder(&self, player_id: u8, mobile: &MobileUnits) -> Option<Entity> {
        let own: Vec<_> = self.query.iter().filter(|(_, building, ..)| building.player_id == player_id).map(|(.., tf)| tf.translation).collect();
        mobile.query.iter()
            .filter(|(_, unit, tf)| unit.player_id == USER_ID && self.scouting.fog.is_in_sight(player_id, tf.translation))
            .map(|(entity, _, tf)| (entity, own.iter().map(|building| building.distance(tf.translation)).fold(f32::INFINITY, f32::min)))
            .filter(|(_, distance)| *distance < GUARD_RANGE)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(entity, _)| entity)
    }

    /// Buildings of a player with fighters inside, and how many.
    fn hidden(&self, player_id: u8) -> impl Iterator<Item = (Entity, usize)> + '_ {
        self.query.iter()
            .filter(move |(_, building, garrison, _)| building.player_id == player_id && !garrison.0.is_empty())
            .map(|(entity, _, garrison, _)| (entity, garrison.0.len()))
    }

    /// Finished buildings of a player with room inside.
    fn shelters(&self, player_id: u8) -> Vec<(Entity, Vec3)> {
        self.query.iter()
            .filter(|(_, building, garrison, _)| building.player_id == player_id && building.is_complete && !garrison.is_full())
            .map(|(entity, .., tf)| (entity, tf.translation))
            .collect()
    }

    /// The nearest of the user's buildings that a player has seen.
    fn nearest_user_building(&self, player_id: u8, from: Vec3) -> Option<(Entity, Vec3)> {
        self.query.iter()
            .filter(|(entity, building, ..)| building.player_id == USER_ID && self.scouting.fog.has_seen(player_id, *entity))
            .map(|(entity, .., tf)| (entity, tf.translation))
            .min_by(|(_, a), (_, b)| a.distance(from).total_cmp(&b.distance(from)))
    }
}
