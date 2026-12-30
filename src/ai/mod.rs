//! AI player controller.
//!
//! ## System order (each Update frame)
//!
//! ```text
//! assign_workers, spend_nectar, command_armies   (every THINK_INTERVAL)
//!   ↓ GoalQueue
//! snapshot_goals (for the debug panel) → goal_executor (goals → events)
//! ```
//!
//! How hard the AI plays is data: see `AiProfile`, set per level.

pub mod goals;
mod strategy;

use std::time::Duration;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use crate::core::GameSet;
use goals::types::{GoalQueue, GoalQueueSnapshot};
use goals::goal_executor;
use strategy::{army::command_armies, economy::spend_nectar, workers::assign_workers};

const THINK_INTERVAL: Duration = Duration::from_secs(1);

/// The user. Every other player is an AI, and attacks only the user.
pub const USER_ID: u8 = 1;

/// How hard a level's AI players play.
#[derive(Debug, Clone, Copy)]
pub struct AiProfile {
    pub starting_nectar: f32,
    /// Workers to have before spending on an army, and to replace when lost. Each expansion adds more.
    pub workers: usize,
    /// Seconds between expansions: Nurseries built by distant nectar.
    pub expand_every: f32,
    /// Seconds before the first wave sets off.
    pub first_attack: f32,
    /// Units in the first wave, or more if the army is large.
    pub wave_size: usize,
    /// Extra units in each following wave.
    pub wave_growth: usize,
}

pub struct AIPlugin;

impl Plugin for AIPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GoalQueue>()
            .init_resource::<GoalQueueSnapshot>()
            .add_systems(
                Update,
                (
                    (assign_workers, spend_nectar, command_armies).run_if(on_timer(THINK_INTERVAL)),
                    snapshot_goals,
                    goal_executor,
                )
                    .chain()
                    .in_set(GameSet::AiGoals),
            );
    }
}

fn snapshot_goals(queue: Res<GoalQueue>, mut snapshot: ResMut<GoalQueueSnapshot>) {
    if !queue.0.is_empty() {
        snapshot.0 = queue.0.clone();
    }
}
