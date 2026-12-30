/// Building occupancy grid for spawn/placement clearance
pub mod building_grid;
/// Fog of war over what the user can't see
pub mod fog_of_war;
/// Debug grid overlay
pub mod grid_overlay;
/// Static terrain system for RTS gameplay
pub mod static_terrain;
/// Triplanar mapping for terrain texturing
pub mod triplanar_mapping;

pub use fog_of_war::FogOfWarPlugin;
pub use grid_overlay::GridOverlayPlugin;
pub use static_terrain::StaticTerrainPlugin;
pub use triplanar_mapping::SimpleMaterialPlugin;
