//! Discovering new units by reaching checkpoints.
//!
//! ```text
//! deliveries, kills, collect_fossils → ProgressEvent → record_progress → CheckpointReachedEvent (banner)
//! ```

use std::time::Duration;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::common_conditions::once_after_delay;
use crate::ai::USER_ID;
use crate::core::checkpoints::{Checkpoint, Feat, Progress};
use crate::core::components::{Building, Fossil, RTSUnit};
use crate::core::resources::PlayerTeams;

/// Units this close to a fossil collect it.
const COLLECT_RADIUS: f32 = 45.0;
/// AI players don't look for fossils, so they are given one after this long.
const AI_FOSSIL_DELAY: Duration = Duration::from_secs(300);

/// Fired when a player does something that counts towards a checkpoint.
#[derive(Event, Debug, Clone)]
pub struct ProgressEvent {
    pub player_id: u8,
    pub feat: Feat,
    pub amount: f32,
}

/// Fired once per player and checkpoint.
#[derive(Event, Debug, Clone)]
pub struct CheckpointReachedEvent {
    pub player_id: u8,
    pub checkpoint: Checkpoint,
}

pub struct DiscoveryPlugin;

impl Plugin for DiscoveryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Progress>()
            .add_event::<ProgressEvent>()
            .add_event::<CheckpointReachedEvent>()
            .add_systems(
                Update,
                (collect_fossils, give_ai_fossils.run_if(once_after_delay(AI_FOSSIL_DELAY)), record_progress).chain(),
            );
    }
}

/// Units that can pick things up.
#[derive(SystemParam)]
struct Collectors<'w, 's> {
    query: Query<'w, 's, (&'static RTSUnit, &'static Transform), Without<Building>>,
}

#[derive(SystemParam)]
struct Fossils<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Transform), With<Fossil>>,
}

fn collect_fossils(mut commands: Commands, fossils: Fossils, collectors: Collectors, mut progress: EventWriter<ProgressEvent>) {
    for (fossil, fossil_tf) in &fossils.query {
        let is_close = |tf: &Transform| tf.translation.xz().distance(fossil_tf.translation.xz()) < COLLECT_RADIUS;
        let Some((unit, _)) = collectors.query.iter().find(|(_, tf)| is_close(tf)) else { continue };
        progress.send(ProgressEvent { player_id: unit.player_id, feat: Feat::FossilsFound, amount: 1.0 });
        commands.entity(fossil).despawn_recursive();
    }
}

fn give_ai_fossils(teams: Res<PlayerTeams>, mut progress: EventWriter<ProgressEvent>) {
    let ai_players = teams.0.keys().filter(|id| **id != USER_ID);
    progress.send_batch(ai_players.map(|&player_id| ProgressEvent { player_id, feat: Feat::FossilsFound, amount: 1.0 }));
}

/// Sole writer of `Progress`.
fn record_progress(
    mut events: EventReader<ProgressEvent>,
    mut progress: ResMut<Progress>,
    mut reached_events: EventWriter<CheckpointReachedEvent>,
) {
    for &ProgressEvent { player_id, feat, amount } in events.read() {
        let count = progress.counts.entry((player_id, feat)).or_default();
        *count += amount;
        let count = *count;
        for checkpoint in Checkpoint::ALL {
            if checkpoint.feat == feat && count >= checkpoint.target as f32 && progress.reached.insert((player_id, checkpoint)) {
                reached_events.send(CheckpointReachedEvent { player_id, checkpoint });
            }
        }
    }
}
