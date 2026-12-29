//! Which team each player fields, and switching teams mid-game.

use bevy::prelude::*;
use crate::core::components::{RTSUnit, Team};
use crate::core::resources::PlayerTeams;
use crate::entities::entity_factory::EntityFactory;

/// Fired to give a player a different team.
#[derive(Event, Debug, Clone)]
pub struct TeamSelectedEvent {
    pub player_id: u8,
    pub team: Team,
}

pub struct TeamsPlugin;

impl Plugin for TeamsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerTeams>()
            .add_event::<TeamSelectedEvent>()
            // After every Update system is done with the units being replaced.
            .add_systems(PostUpdate, change_teams);
    }
}

/// Sole writer of `PlayerTeams`. Swaps the player's living units for the new team's species.
fn change_teams(
    mut commands: Commands,
    mut events: EventReader<TeamSelectedEvent>,
    mut teams: ResMut<PlayerTeams>,
    units: Query<(Entity, &RTSUnit, &Transform)>,
    asset_server: Res<AssetServer>,
) {
    for &TeamSelectedEvent { player_id, team } in events.read() {
        if teams.0.insert(player_id, team) == Some(team) {
            continue;
        }
        for (entity, unit, transform) in units.iter().filter(|(_, unit, _)| unit.player_id == player_id) {
            let Some(unit_type) = unit.unit_type else { continue };
            commands.entity(entity).despawn_recursive();
            EntityFactory::spawn_unit(&mut commands, &asset_server, team.counterpart(unit_type), transform.translation, player_id);
        }
    }
}
