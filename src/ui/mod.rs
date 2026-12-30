//! UI components and systems.

pub mod action_panel;
pub mod ai_goals_debug;
pub mod biome_picker;
pub mod discovery_banner;
pub mod game_over;
pub mod icons;
pub mod placement;
pub mod resource_display;
pub mod team_picker;
pub mod tooltip;

use bevy::prelude::*;
use action_panel::ActionPanelPlugin;
use ai_goals_debug::AIGoalsDebugPlugin;
use biome_picker::BiomePickerPlugin;
use discovery_banner::DiscoveryBannerPlugin;
use game_over::GameOverPlugin;
use placement::PlacementPlugin;
use resource_display::ResourceDisplayPlugin;
use team_picker::TeamPickerPlugin;
use tooltip::{setup_tooltip, update_tooltip_system};

pub struct UIPlugin;

impl Plugin for UIPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<icons::UIIcons>()
            .add_plugins((
                ResourceDisplayPlugin,
                ActionPanelPlugin,
                PlacementPlugin,
                AIGoalsDebugPlugin,
                BiomePickerPlugin,
                TeamPickerPlugin,
                GameOverPlugin,
                DiscoveryBannerPlugin,
            ))
            .add_systems(Startup, (setup_tooltip, icons::load_ui_icons))
            .add_systems(Update, update_tooltip_system);
    }
}
