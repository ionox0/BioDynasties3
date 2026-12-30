//! Fog of war: players see only what is near their units and buildings, and remember what stays put.
//!
//! On the user's screen, unexplored ground is black and explored ground is dim. Enemy units show only while
//! in sight. AI players act on their own sight, whether or not the user's fog is switched off.

use std::time::Duration;
use bevy::ecs::entity::EntityHashSet;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::VisibilitySystems;
use bevy::time::common_conditions::on_real_timer;
use bevy::utils::HashMap;
use crate::ai::USER_ID;
use crate::core::components::{Building, RTSUnit};
use crate::core::constants::{hotkeys::TOGGLE_FOG, movement::MAP_SIZE};
use super::triplanar_mapping::SimpleMaterial;

const UNIT_SIGHT: f32 = 400.0;
const BUILDING_SIGHT: f32 = 600.0;

/// Cells along each side of the map.
const CELLS: usize = 128;
const CELL_SIZE: f32 = MAP_SIZE * 2.0 / CELLS as f32;

const LOOK_INTERVAL: Duration = Duration::from_millis(100);
/// Brightness of explored ground that is out of sight, relative to ground in sight.
const EXPLORED: f32 = 0.27;
/// Cells over which sight fades out at its edge.
const EDGE_CELLS: f32 = 3.0;
/// Most a cell's brightness changes per `LOOK_INTERVAL`, so the fog's edge moves smoothly.
const FADE_STEP: u8 = 60;

// Owned by: FogOfWarPlugin (toggle_fog, look_around, remember_sights)
#[derive(Resource)]
pub struct FogOfWar {
    /// Whether fog covers the user's screen.
    is_enabled: bool,
    sights: HashMap<u8, Sight>,
    /// Brightness of each cell to the user, for the terrain shader.
    pub image: Handle<Image>,
}

/// What one player sees and remembers. Cells go row by row from the map's -X, -Z corner.
struct Sight {
    /// How well each cell is seen now, and the best it ever was, from 0 to 1.
    in_sight: Vec<f32>,
    explored: Vec<f32>,
    /// Everything seen that stays put: buildings, corpses, resources, fossils and scenery.
    seen: EntityHashSet,
}

impl Default for Sight {
    fn default() -> Self {
        let cells = vec![0.0; CELLS * CELLS];
        Self { in_sight: cells.clone(), explored: cells, seen: EntityHashSet::default() }
    }
}

impl FogOfWar {
    pub fn is_in_sight(&self, player_id: u8, position: Vec3) -> bool {
        self.sights.get(&player_id).is_some_and(|sight| sight.in_sight[cell_at(position)] > 0.5)
    }

    pub fn is_explored(&self, player_id: u8, position: Vec3) -> bool {
        self.sights.get(&player_id).is_some_and(|sight| sight.explored[cell_at(position)] > 0.5)
    }

    /// Whether a player has seen something that stays put.
    pub fn has_seen(&self, player_id: u8, entity: Entity) -> bool {
        self.sights.get(&player_id).is_some_and(|sight| sight.seen.contains(&entity))
    }

    pub fn cell_centers() -> impl Iterator<Item = Vec3> {
        let center = |cell: usize| (cell as f32 + 0.5) * CELL_SIZE - MAP_SIZE;
        (0..CELLS * CELLS).map(move |cell| Vec3::new(center(cell % CELLS), 0.0, center(cell / CELLS)))
    }
}

impl Sight {
    /// Brings the cells within `radius` of `position` into sight.
    fn look(&mut self, position: Vec3, radius: f32) {
        let center = position.xz() / CELL_SIZE + CELLS as f32 / 2.0 - 0.5;
        let radius = radius / CELL_SIZE;
        let low = (center - radius).ceil().as_uvec2();
        let high = (center + radius).as_uvec2().min(UVec2::splat(CELLS as u32 - 1));
        for z in low.y..=high.y {
            for x in low.x..=high.x {
                let sight = ((radius - center.distance(Vec2::new(x as f32, z as f32))) / EDGE_CELLS).clamp(0.0, 1.0);
                let cell = cell_index(x, z);
                self.in_sight[cell] = self.in_sight[cell].max(sight);
                self.explored[cell] = self.explored[cell].max(sight);
            }
        }
    }

    fn brightness(&self, cell: usize) -> u8 {
        (self.in_sight[cell].max(self.explored[cell] * EXPLORED) * 255.0) as u8
    }
}

fn cell_at(position: Vec3) -> usize {
    let cell = (position.xz() / CELL_SIZE + CELLS as f32 / 2.0).as_uvec2().min(UVec2::splat(CELLS as u32 - 1));
    cell_index(cell.x, cell.y)
}

fn cell_index(x: u32, z: u32) -> usize {
    z as usize * CELLS + x as usize
}

pub struct FogOfWarPlugin;

impl Plugin for FogOfWarPlugin {
    fn build(&self, app: &mut App) {
        let size = Extent3d { width: CELLS as u32, height: CELLS as u32, ..default() };
        let image = Image::new_fill(size, TextureDimension::D2, &[0], TextureFormat::R8Unorm, RenderAssetUsages::default());
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(image);
        app.insert_resource(FogOfWar { is_enabled: true, sights: HashMap::default(), image })
            .add_systems(Update, (toggle_fog, (look_around, remember_sights, draw_fog).chain().run_if(on_real_timer(LOOK_INTERVAL))).chain())
            // After everything has spawned, so nothing flashes through the fog.
            .add_systems(PostUpdate, hide_unseen.before(VisibilitySystems::VisibilityPropagate));
    }
}

fn toggle_fog(keys: Res<ButtonInput<KeyCode>>, mut fog: ResMut<FogOfWar>) {
    if keys.just_pressed(TOGGLE_FOG) {
        fog.is_enabled = !fog.is_enabled;
        info!("Fog of war: {}", if fog.is_enabled { "ON" } else { "OFF" });
    }
}

/// Updates what each player's units and buildings see.
fn look_around(mut fog: ResMut<FogOfWar>, units: Query<(&RTSUnit, &Transform, Has<Building>)>) {
    for sight in fog.sights.values_mut() {
        sight.in_sight.fill(0.0);
    }
    for (unit, tf, is_building) in &units {
        let radius = if is_building { BUILDING_SIGHT } else { UNIT_SIGHT };
        fog.sights.entry(unit.player_id).or_default().look(tf.translation, radius);
    }
}

fn remember_sights(mut fog: ResMut<FogOfWar>, landmarks: Landmarks) {
    for sight in fog.sights.values_mut() {
        let in_sight = landmarks.query.iter().filter(|(_, tf)| sight.in_sight[cell_at(tf.translation)] > 0.5);
        sight.seen.extend(in_sight.map(|(entity, _)| entity));
    }
}

/// Fades the ground towards what the user sees.
fn draw_fog(
    fog: Res<FogOfWar>,
    mut images: ResMut<Assets<Image>>,
    terrain: Query<&MeshMaterial3d<SimpleMaterial>>,
    mut materials: ResMut<Assets<SimpleMaterial>>,
) {
    let (Some(image), Some(sight)) = (images.get_mut(&fog.image), fog.sights.get(&USER_ID)) else { return };
    for (cell, shown) in image.data.iter_mut().enumerate() {
        let brightness = if fog.is_enabled { sight.brightness(cell) } else { u8::MAX };
        *shown = brightness.clamp(shown.saturating_sub(FADE_STEP), shown.saturating_add(FADE_STEP));
    }
    for material in &terrain {
        materials.get_mut(material); // Marks it as changed, or it would keep drawing the old image.
    }
}

type StaysPut = (With<SceneRoot>, Or<(Without<RTSUnit>, With<Building>)>);

#[derive(SystemParam)]
struct Landmarks<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Transform), StaysPut>,
}

type ModelData = (Entity, &'static Transform, Option<&'static RTSUnit>, &'static mut Visibility);

/// Everything on the map that has a model: units, buildings, corpses, resources, fossils and scenery.
#[derive(SystemParam)]
struct Models<'w, 's> {
    query: Query<'w, 's, ModelData, With<SceneRoot>>,
}

fn hide_unseen(fog: Res<FogOfWar>, mut models: Models) {
    for (entity, tf, unit, mut visibility) in &mut models.query {
        let is_own = unit.is_some_and(|unit| unit.player_id == USER_ID);
        let is_shown = !fog.is_enabled || is_own || fog.is_in_sight(USER_ID, tf.translation) || fog.has_seen(USER_ID, entity);
        visibility.set_if_neq(if is_shown { Visibility::Inherited } else { Visibility::Hidden });
    }
}
