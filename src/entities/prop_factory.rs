//! Decorative scenery, cut from larger models by `tools/props/prepare.py`.

use bevy::prelude::*;

/// A decorative model: one unit across in its file, `size` world units across in the game.
#[derive(Debug, Clone, Copy)]
pub struct Prop {
    model: &'static str,
    size: f32,
}

const fn prop(model: &'static str, size: f32) -> Prop {
    Prop { model, size }
}

pub const DESERT_PROPS: &[Prop] = &[
    prop("rock_1", 45.0),
    prop("rock_2", 30.0),
    prop("rock_3", 60.0),
    prop("dry_grass", 22.0),
    prop("dry_grass", 30.0),
    prop("dry_grass", 26.0),
    prop("dead_tree", 90.0),
    prop("stick", 90.0),
    prop("termite_hill", 60.0),
];

pub const GRASSLAND_PROPS: &[Prop] = &[
    prop("grass_1", 40.0),
    prop("grass_2", 40.0),
    prop("grass_3", 32.0),
    prop("grass_4", 32.0),
    prop("fern", 50.0),
    prop("daisies", 25.0),
    prop("mushroom_2", 30.0),
    prop("mushroom_3", 30.0),
    prop("river_rock_1", 45.0),
    prop("river_rock_2", 40.0),
];

pub const DIRT_PROPS: &[Prop] = &[
    prop("mushroom_1", 25.0),
    prop("mushroom_4", 40.0),
    prop("mushroom_5", 30.0),
    prop("mushroom_6", 35.0),
    prop("mushroom_7", 35.0),
    prop("pine_cone", 35.0),
    prop("stick", 80.0),
    prop("reeds", 45.0),
    prop("reeds", 60.0),
    prop("anthill", 70.0),
];

impl Prop {
    /// Places the prop at `position`, turned by `yaw` radians and `scale` times its usual size.
    pub fn spawn(&self, commands: &mut Commands, asset_server: &AssetServer, position: Vec3, (yaw, scale): (f32, f32)) {
        let size = self.size * scale;
        commands.spawn((
            SceneRoot(asset_server.load(format!("models/objects/props/{}.glb#Scene0", self.model))),
            // Sunk a little so the base stays buried on slopes.
            Transform::from_translation(position - Vec3::Y * size * 0.05)
                .with_rotation(Quat::from_rotation_y(yaw))
                .with_scale(Vec3::splat(size)),
        ));
    }
}
