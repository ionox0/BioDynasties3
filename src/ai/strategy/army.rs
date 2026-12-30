//! Commands each AI player's army: hides fighters in its buildings and sends them at the user in waves.
//! Fighters at home attack anyone who comes near, and answer hits without orders: see `call_for_help` in `rts/combat`.

use std::collections::HashMap;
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
        let own: Vec<_> = fighters.query.iter().filter(|(_, unit, ..)| unit.player_id == player_id).collect();
        match &mut army.state {
            ArmyState::Massing => {
                let hidden: usize = buildings.hidden(player_id).map(|(_, count)| count).sum();
                let total = own.len() + hidden;
                let size = (level.ai.wave_size + army.waves_sent * level.ai.wave_growth).max(total / WAVE_SHARE);
                if now < level.ai.first_attack || total < size {
                    buildings.guard(&mut goals, player_id, own.iter(), &mobile);
                    continue;
                }
                if own.len() < size {
                    goals.0.extend(buildings.hidden(player_id).map(|(building, _)| UnifiedGoal::LeaveCover { building }));
                    continue;
                }
                let Some(wave) = Wave::launch(&own[..size], &buildings, now) else { continue };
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
    fn launch(members: &[FighterItem], buildings: &StandingBuildings, now: f32) -> Option<Self> {
        let (.., tf) = members.first()?;
        let (target, destination) = buildings.nearest_user_building(tf.translation)?;
        let travel_time = |(_, _, _, movement, tf): &FighterItem| tf.translation.distance(destination) / movement.max_speed;
        let slowest = members.iter().map(travel_time).fold(0.0, f32::max);
        let departures = members.iter().map(|member| (member.0, now + slowest - travel_time(member))).collect();
        Some(Self { size: members.len(), target, departures })
    }

    /// Orders idle fighters that are due to leave onto the target, choosing a new one once it falls.
    fn press_on(&mut self, goals: &mut GoalQueue, fighters: &Fighters, buildings: &StandingBuildings, now: f32) {
        for (attacker, _, state, _, tf) in fighters.query.iter_many(self.departures.keys()) {
            if *state != UnitState::Idle || now < self.departures[&attacker] { continue }
            if !buildings.query.contains(self.target) {
                let Some((target, _)) = buildings.nearest_user_building(tf.translation) else { return };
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

    /// The user's unit nearest to any of a player's buildings, if it is within `GUARD_RANGE`.
    fn intruder(&self, player_id: u8, mobile: &MobileUnits) -> Option<Entity> {
        let own: Vec<_> = self.query.iter().filter(|(_, building, ..)| building.player_id == player_id).map(|(.., tf)| tf.translation).collect();
        mobile.query.iter()
            .filter(|(_, unit, _)| unit.player_id == USER_ID)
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

    fn nearest_user_building(&self, from: Vec3) -> Option<(Entity, Vec3)> {
        self.query.iter()
            .filter(|(_, building, ..)| building.player_id == USER_ID)
            .map(|(entity, .., tf)| (entity, tf.translation))
            .min_by(|(_, a), (_, b)| a.distance(from).total_cmp(&b.distance(from)))
    }
}
