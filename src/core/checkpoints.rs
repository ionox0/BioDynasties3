//! What players must achieve to discover new units.

use std::collections::{HashMap, HashSet};
use bevy::prelude::*;
use crate::core::components::UnitType;

/// Something a player makes progress on. To add one, send `ProgressEvent`s for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Feat {
    ChitinDelivered,
    Kills,
    FossilsFound,
}

/// Reached once a player's count of `feat` hits `target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Checkpoint {
    pub feat: Feat,
    pub target: u32,
}

pub const CHITIN: Checkpoint = Checkpoint { feat: Feat::ChitinDelivered, target: 50 };
pub const KILLS: Checkpoint = Checkpoint { feat: Feat::Kills, target: 10 };
pub const FOSSIL: Checkpoint = Checkpoint { feat: Feat::FossilsFound, target: 1 };

impl Checkpoint {
    pub const ALL: [Checkpoint; 3] = [CHITIN, KILLS, FOSSIL];
}

/// Every player's progress this match. Kept per feat, not per unit, so it survives a change of team.
// Owned by: DiscoveryPlugin (record_progress)
#[derive(Resource, Debug, Default)]
pub struct Progress {
    pub counts: HashMap<(u8, Feat), f32>,
    pub reached: HashSet<(u8, Checkpoint)>,
}

impl Progress {
    /// Whether a player has reached every checkpoint of `unit_type`.
    pub fn is_discovered(&self, player_id: u8, unit_type: UnitType) -> bool {
        self.missing(player_id, unit_type).next().is_none()
    }

    /// Checkpoints of `unit_type` that a player has yet to reach.
    pub fn missing(&self, player_id: u8, unit_type: UnitType) -> impl Iterator<Item = Checkpoint> + '_ {
        unit_type.checkpoints().iter().copied().filter(move |checkpoint| !self.reached.contains(&(player_id, *checkpoint)))
    }

    /// How to reach `checkpoint`, and how far along a player is.
    pub fn hint(&self, player_id: u8, Checkpoint { feat, target }: Checkpoint) -> String {
        let count = self.counts.get(&(player_id, feat)).copied().unwrap_or(0.0).floor();
        let goal = match feat {
            Feat::ChitinDelivered => "Deliver chitin",
            Feat::Kills => "Kill enemies",
            Feat::FossilsFound => "Find a fossil",
        };
        format!("{goal}\n{count}/{target}")
    }
}
