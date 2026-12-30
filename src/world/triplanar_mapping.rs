use bevy::{
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderRef},
    pbr::Material,
};

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SimpleMaterial {
    #[texture(0)]
    #[sampler(1, sampler_type = "filtering")]
    pub high_texture: Handle<Image>,
    #[texture(2)]
    pub low_texture: Handle<Image>,
    #[texture(3)]
    pub patch_texture: Handle<Image>,
    #[texture(4)]
    pub cliff_texture: Handle<Image>,
    /// Brightness of the ground under the fog of war, stretched over the whole map.
    #[texture(5)]
    pub fog_of_war: Handle<Image>,
}

impl Material for SimpleMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/triplanar.wgsl".into()
    }
}

/// Plugin to register simple material
pub struct SimpleMaterialPlugin;

impl Plugin for SimpleMaterialPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<SimpleMaterial>::default());
    }
}