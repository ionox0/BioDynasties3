//! Pre-configured levels: ground textures, who plays which team, and the user's starting resources. Pick one with `cargo run -- <number>`.

use bevy::prelude::*;
use crate::core::components::Team;
use crate::core::resources::{PlayerTeams, Stockpile, Stockpiles};

#[derive(Resource, Debug, Clone, Copy)]
pub struct Level {
    pub name: &'static str,
    /// Texture of the passable lowland.
    pub low_texture: &'static str,
    /// Texture of the impassable highland.
    pub high_texture: &'static str,
    /// Teams of player 1 (the user), then AI players 2 and 3.
    pub teams: [Team; 3],
    /// What player 1 (the user) starts with. AI players get the standard amounts.
    pub player_resources: Stockpile,
}

const LEVELS: [Level; 3] = [
    Level {
        name: "Desert",
        low_texture: "textures/biomes/dense_sand.jpg",
        high_texture: "textures/biomes/sandy_gravel_02.jpg",
        teams: [Team::Ants, Team::Scorpions, Team::Centipedes],
        player_resources: Stockpile { nectar: 200.0, chitin: 50.0, minerals: 50.0, pheromones: 50.0 },
    },
    Level {
        name: "Rocky Grassland",
        low_texture: "textures/biomes/rocky_terrain_02.jpg",
        high_texture: "textures/biomes/rocky_terrain.jpg",
        teams: [Team::Mantises, Team::Spiders, Team::Ants],
        player_resources: Stockpile { nectar: 200.0, chitin: 50.0, minerals: 50.0, pheromones: 50.0 },
    },
    Level {
        name: "Dirt",
        low_texture: "textures/biomes/farm_soil.jpg",
        high_texture: "textures/biomes/gravelly_sand.jpg",
        teams: [Team::Bees, Team::Flies, Team::Dragonflies],
        player_resources: Stockpile { nectar: 200.0, chitin: 50.0, minerals: 50.0, pheromones: 50.0 },
    },
];

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        let level = selected_level();
        info!("Level: {}", level.name);
        let resources = [level.player_resources, Stockpile::starting(), Stockpile::starting()];
        app.insert_resource(PlayerTeams((1..).zip(level.teams).collect()))
            .insert_resource(Stockpiles((1..).zip(resources).collect()))
            .insert_resource(level);
    }
}

/// The level numbered by the first command-line argument, or the first level.
fn selected_level() -> Level {
    let number = std::env::args().nth(1).and_then(|arg| arg.parse::<usize>().ok()).unwrap_or(1);
    LEVELS.get(number.wrapping_sub(1)).copied().unwrap_or(LEVELS[0])
}
