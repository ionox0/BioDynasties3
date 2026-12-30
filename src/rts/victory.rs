//! Ends the game when the user, or every AI player, has lost its last Queen.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::ai::USER_ID;
use crate::core::components::{Building, BuildingType, Dying};
use super::combat::events::DeathEvent;

#[derive(Event, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameOverEvent {
    Victory,
    Defeat,
}

pub struct VictoryPlugin;

impl Plugin for VictoryPlugin {
    fn build(&self, app: &mut App) {
        // After every Update system, so whatever just died is marked `Dying` or gone.
        app.add_event::<GameOverEvent>()
            .add_systems(PostUpdate, check_queens.run_if(on_event::<DeathEvent>));
    }
}

#[derive(SystemParam)]
struct StandingBuildings<'w, 's> {
    query: Query<'w, 's, &'static Building, Without<Dying>>,
}

fn check_queens(buildings: StandingBuildings, mut game_over: EventWriter<GameOverEvent>) {
    let queens = || buildings.query.iter().filter(|building| building.is_complete && building.building_type == BuildingType::Queen);
    if !queens().any(|queen| queen.player_id == USER_ID) {
        game_over.send(GameOverEvent::Defeat);
    } else if queens().all(|queen| queen.player_id == USER_ID) {
        game_over.send(GameOverEvent::Victory);
    }
}
