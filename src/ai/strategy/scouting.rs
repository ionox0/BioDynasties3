//! Where AI players look for what they have yet to see.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::seq::IteratorRandom;
use rand::Rng;
use crate::levels::Level;
use crate::scene::BASE_SPAWNS;
use crate::world::fog_of_war::FogOfWar;
use crate::world::static_terrain::StaticTerrainHeights;

/// Unexplored ground up to this many times farther than the nearest may be picked, so explorers spread out.
const WANDER: f32 = 1.5;

#[derive(SystemParam)]
pub(crate) struct Scouting<'w> {
    pub fog: Res<'w, FogOfWar>,
    terrain: Res<'w, StaticTerrainHeights>,
    level: Res<'w, Level>,
}

impl Scouting<'_> {
    /// A starting position the player has yet to visit. Everyone knows where bases start, but not whose is where.
    pub fn unexplored_base(&self, player_id: u8) -> Option<Vec3> {
        BASE_SPAWNS.into_iter()
            .take(self.level.teams.len())
            .filter(|base| !self.fog.is_explored(player_id, *base))
            .choose(&mut rand::thread_rng())
    }

    /// Open ground near `from` that the player has yet to explore.
    pub fn unexplored_ground(&self, player_id: u8, from: Vec3) -> Option<Vec3> {
        let mut rng = rand::thread_rng();
        FogOfWar::cell_centers()
            .filter(|spot| !self.fog.is_explored(player_id, *spot) && self.terrain.is_passable(spot.x, spot.z))
            .map(|spot| (spot, spot.xz().distance(from.xz()) * rng.gen_range(1.0..WANDER)))
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(spot, _)| spot)
    }
}
