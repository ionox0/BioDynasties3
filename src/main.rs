use bevy::prelude::*;

mod ai;
mod core;
mod debug;
mod entities;
mod levels;
mod rendering;
mod rts;
mod scene;
mod ui;
mod world;

use ai::AIPlugin;
use core::constants;
use core::time_controls::TimeControlPlugin;
use core::CollisionPlugin;
use core::GameSet;
use debug::DebugPlugin;
use entities::LifecyclePlugin;
use levels::LevelPlugin;
use rendering::{AnimationPlugin, HoverEffectsPlugin};
use rts::{CombatPlugin, ConstructionPlugin, CursorManagerPlugin, DiscoveryPlugin, GarrisonPlugin, MovementPlugin, NavigationPlugin, PatrolPlugin, ProductionPlugin, ResourceStatePlugin, SelectionPlugin, TeamsPlugin, UnitCommandsPlugin, VictoryPlugin};
use scene::ScenePlugin;
use ui::UIPlugin;
use world::{FogOfWarPlugin, GridOverlayPlugin, SimpleMaterialPlugin, StaticTerrainPlugin};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: constants::WINDOW_TITLE.into(),
                resolution: (constants::WINDOW_WIDTH, constants::WINDOW_HEIGHT).into(),
                mode: bevy::window::WindowMode::Windowed,
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            LevelPlugin, // First: the terrain is built from the level.
            SimpleMaterialPlugin,
            StaticTerrainPlugin,
            GridOverlayPlugin,
            FogOfWarPlugin,
        ))
        .add_plugins((
            ScenePlugin,
            TimeControlPlugin,
            NavigationPlugin,
            DebugPlugin,
            CollisionPlugin,
            AnimationPlugin,
            HoverEffectsPlugin,
            LifecyclePlugin,
        ))
        .add_plugins((
            CombatPlugin,
            CursorManagerPlugin,
            ResourceStatePlugin,
            SelectionPlugin,
            ConstructionPlugin,
            MovementPlugin,
            UnitCommandsPlugin,
            UIPlugin,
        ))
        .add_plugins((ProductionPlugin, AIPlugin, TeamsPlugin, VictoryPlugin, GarrisonPlugin, DiscoveryPlugin, PatrolPlugin))
        .add_observer(entities::entity_factory::style_unit_materials)
        .add_observer(entities::entity_factory::tint_corpse)
        .add_observer(entities::entity_factory::add_building_model)
        .configure_sets(Update, GameSet::RtsUpdate.before(GameSet::AiGoals))
        .add_systems(Update, apply_deferred
            .after(GameSet::RtsUpdate)
            .before(GameSet::AiGoals))
        .run();
}
