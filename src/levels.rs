//! Pre-configured levels: land shape, ground textures, scenery, light, who plays which team, the user's starting resources, and how hard the AI plays. Pick one with `cargo run -- <number>`.

use bevy::prelude::*;
use crate::ai::AiProfile;
use crate::core::components::Team;
use crate::core::resources::{PlayerTeams, Stockpile, Stockpiles};
use crate::entities::prop_factory::{Prop, DESERT_PROPS, DIRT_PROPS, GRASSLAND_PROPS};
use crate::world::static_terrain::TerrainShape;

#[derive(Resource, Debug, Clone, Copy)]
pub struct Level {
    pub name: &'static str,
    /// Texture of the passable lowland.
    pub low_texture: &'static str,
    /// Texture of large irregular areas within the lowland.
    pub patch_texture: &'static str,
    /// Texture of the impassable highland.
    pub high_texture: &'static str,
    /// Texture of steep highland slopes.
    pub cliff_texture: &'static str,
    pub shape: TerrainShape,
    /// Scenery to scatter. Repeat an entry to make it more common.
    pub props: &'static [Prop],
    pub mood: Mood,
    /// Teams of player 1 (the user), then up to two AI players.
    pub teams: &'static [Team],
    /// What player 1 (the user) starts with.
    pub player_resources: Stockpile,
    pub ai: AiProfile,
}

/// The colour and direction of a level's light.
#[derive(Debug, Clone, Copy)]
pub struct Mood {
    pub sun_color: Color,
    /// Direction sunlight travels.
    pub sun_direction: Vec3,
    pub ambient_color: Color,
    /// Colour of distant haze and of the void around the map.
    pub haze_color: Color,
}

const DESERT: Level = Level {
    name: "Desert",
    low_texture: "textures/biomes/dense_sand.jpg",
    patch_texture: "textures/biomes/mud_cracked_dry_03.webp",
    high_texture: "textures/biomes/sandy_gravel_02.jpg",
    cliff_texture: "textures/biomes/gravelly_sand.jpg",
    // Long dunes and flat-topped mesas.
    shape: TerrainShape {
        hill_height: 26.0,
        hill_size: 170.0,
        stretch: 3.5,
        crease_height: 0.0,
        mesa_height: 95.0,
        mesa_size: 750.0,
        mesa_level: 0.2,
        mesa_edge: 0.07,
        roughness: 4.0,
    },
    props: DESERT_PROPS,
    mood: Mood {
        sun_color: Color::srgb(1.0, 0.9, 0.7),
        sun_direction: Vec3::new(0.9, -1.0, -0.35),
        ambient_color: Color::srgb(0.7, 0.6, 0.6),
        haze_color: Color::srgb(0.80, 0.68, 0.52),
    },
    teams: &[Team::Ants, Team::Scorpions, Team::Centipedes],
    player_resources: Stockpile { nectar: 200.0, chitin: 50.0, minerals: 50.0, pheromones: 50.0 },
    ai: AiProfile { starting_nectar: 120.0, workers: 8, expand_every: 150.0, first_attack: 210.0, wave_size: 3, wave_growth: 2 },
};

/// Indexed by level number.
const LEVELS: [Level; 4] = [
    Level { name: "Duel", teams: &[Team::Ants, Team::Scorpions], ..DESERT },
    DESERT,
    Level {
        name: "Rocky Grassland",
        low_texture: "textures/biomes/rocky_terrain_02.jpg",
        patch_texture: "textures/biomes/forest_leaves_02.jpg",
        high_texture: "textures/biomes/rocky_terrain.jpg",
        cliff_texture: "textures/biomes/rocky_terrain_03.webp",
        // Rolling hills with many small rocky outcrops.
        shape: TerrainShape {
            hill_height: 45.0,
            hill_size: 420.0,
            stretch: 1.0,
            crease_height: 0.0,
            mesa_height: 80.0,
            mesa_size: 380.0,
            mesa_level: 0.2,
            mesa_edge: 0.35,
            roughness: 12.0,
        },
        props: GRASSLAND_PROPS,
        mood: Mood {
            sun_color: Color::srgb(1.0, 0.97, 0.88),
            sun_direction: Vec3::new(0.6, -1.0, -0.35),
            ambient_color: Color::srgb(0.55, 0.6, 0.7),
            haze_color: Color::srgb(0.62, 0.72, 0.76),
        },
        teams: &[Team::Mantises, Team::Spiders, Team::Ants],
        player_resources: Stockpile { nectar: 200.0, chitin: 50.0, minerals: 50.0, pheromones: 50.0 },
        ai: AiProfile { starting_nectar: 160.0, workers: 10, expand_every: 110.0, first_attack: 130.0, wave_size: 4, wave_growth: 3 },
    },
    Level {
        name: "Dirt",
        low_texture: "textures/biomes/forest_ground_06.jpg",
        patch_texture: "textures/biomes/dry_decay_leaves.jpg",
        high_texture: "textures/biomes/gravelly_sand.jpg",
        cliff_texture: "textures/biomes/rocky_trail.jpg",
        // Flat ground cut by winding gullies, with a few broad hills.
        shape: TerrainShape {
            hill_height: 14.0,
            hill_size: 500.0,
            stretch: 1.0,
            crease_height: -45.0,
            mesa_height: 110.0,
            mesa_size: 900.0,
            mesa_level: 0.22,
            mesa_edge: 0.4,
            roughness: 8.0,
        },
        props: DIRT_PROPS,
        mood: Mood {
            sun_color: Color::srgb(1.0, 0.92, 0.8),
            sun_direction: Vec3::new(0.7, -1.0, 0.4),
            ambient_color: Color::srgb(0.68, 0.64, 0.68),
            haze_color: Color::srgb(0.52, 0.42, 0.38),
        },
        teams: &[Team::Bees, Team::Flies, Team::Dragonflies],
        player_resources: Stockpile { nectar: 200.0, chitin: 50.0, minerals: 50.0, pheromones: 50.0 },
        ai: AiProfile { starting_nectar: 200.0, workers: 10, expand_every: 110.0, first_attack: 90.0, wave_size: 5, wave_growth: 4 },
    },
];

pub struct LevelPlugin;

impl Plugin for LevelPlugin {
    fn build(&self, app: &mut App) {
        let level = selected_level();
        info!("Level: {}", level.name);
        let ai_resources = Stockpile { nectar: level.ai.starting_nectar, ..level.player_resources };
        let resources = [level.player_resources, ai_resources, ai_resources];
        app.insert_resource(PlayerTeams((1..).zip(level.teams.iter().copied()).collect()))
            .insert_resource(Stockpiles((1..).zip(resources).collect()))
            .insert_resource(level);
    }
}

/// The level numbered by the first command-line argument, or level 1.
fn selected_level() -> Level {
    let number = std::env::args().nth(1).and_then(|arg| arg.parse::<usize>().ok()).unwrap_or(1);
    LEVELS.get(number).copied().unwrap_or(DESERT)
}
