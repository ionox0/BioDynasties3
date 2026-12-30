use bevy::prelude::*;

// Owned by: ScenePlugin (setup_scene)
#[derive(Component)]
pub struct MainCamera;

// Owned by: ScenePlugin (handle_rts_camera_input)
/// Where the controls want the camera; its `Transform` eases toward this.
#[derive(Component, Debug, Clone)]
pub struct RTSCamera {
    /// Ground point (x, z) the camera looks at and orbits.
    pub focus: Vec2,
    /// Heading in radians; 0 looks north (-Z).
    pub yaw: f32,
    /// Tilt in radians below the horizon.
    pub pitch: f32,
    pub distance: f32,
}
