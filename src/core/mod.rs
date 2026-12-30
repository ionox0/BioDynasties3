//! Core game components and systems.

pub mod collision;
pub mod checkpoints;
pub mod components;
pub mod constants;
pub mod logging_utils;
pub mod resources;
pub mod schedule;
pub mod proximity_grid;
pub mod time_controls;
pub mod unit_stats;

pub use collision::CollisionPlugin;
pub use schedule::GameSet;
