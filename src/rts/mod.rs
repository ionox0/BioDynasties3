//! RTS gameplay systems.

pub mod combat;
pub mod construction;
pub mod cursor_manager;
pub mod movement;
pub mod production;
pub mod resource;
pub mod selection;
pub mod teams;
pub mod victory;

pub use combat::CombatPlugin;
pub use combat::garrison::GarrisonPlugin;
pub use construction::ConstructionPlugin;
pub use cursor_manager::CursorManagerPlugin;
pub use movement::MovementPlugin;
pub use movement::navigation::NavigationPlugin;
pub use movement::unit_commands::UnitCommandsPlugin;
pub use production::ProductionPlugin;
pub use resource::ResourceStatePlugin;
pub use selection::SelectionPlugin;
pub use teams::TeamsPlugin;
pub use victory::VictoryPlugin;
