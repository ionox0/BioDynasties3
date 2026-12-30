//! Cursor manager — ray-cast hit-tests each frame and maintains `CursorState`.
//!
//! `CursorState.hovered` is the single answer to "what is under the cursor": the highlight,
//! tooltip, click selection and right-click orders all read it, so they always agree.

use bevy::ecs::system::SystemParam;
use bevy::input::InputSystem;
use bevy::prelude::*;
use bevy::ui::UiSystem;
use crate::core::components::{ResourceSource, Selectable};
use crate::world::static_terrain::StaticTerrainHeights;

/// Hit radius of resources and corpses, which have no `Selectable`, per unit of model scale.
const RESOURCE_HIT_RATIO: f32 = 0.5;
/// Smallest hit radius per unit of camera distance, so distant things stay clickable (about 20 pixels).
const MIN_HIT_RATIO: f32 = 0.025;
/// The cursor's ray has reached the ground once it is this close above it.
const GROUND_TOLERANCE: f32 = 0.1;
const MAX_GROUND_STEPS: usize = 512;

/// Everything the cursor can hover unless fog hides it: units and buildings, then resources and corpses.
#[derive(SystemParam)]
struct CursorTargets<'w, 's> {
    selectables: Query<'w, 's, (Entity, &'static Transform, &'static Selectable, &'static InheritedVisibility)>,
    resources: Query<'w, 's, (Entity, &'static Transform, &'static InheritedVisibility), With<ResourceSource>>,
    /// Panels and buttons. Clicks on them don't reach the world.
    ui: Query<'w, 's, &'static Interaction>,
}

/// Current cursor state — ground position, the entity under it, and whether UI covers them.
// Owned by: CursorManagerPlugin (update_cursor_state)
#[derive(Resource, Debug, Default)]
pub struct CursorState {
    pub hovered: Option<Entity>,
    pub world_position: Vec3,
    pub is_over_ui: bool,
}

pub struct CursorManagerPlugin;

impl Plugin for CursorManagerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CursorState>()
            .add_systems(PreUpdate, update_cursor_state.after(InputSystem).after(UiSystem::Focus));
    }
}

fn update_cursor_state(
    mut cursor_state: ResMut<CursorState>,
    windows: Query<&Window>,
    camera_q: Query<(&Camera, &GlobalTransform)>,
    targets: CursorTargets,
    terrain: Res<StaticTerrainHeights>,
) {
    cursor_state.is_over_ui = targets.ui.iter().any(|interaction| *interaction != Interaction::None);
    let Ok(window) = windows.get_single() else { return };
    let Ok((camera, camera_tf)) = camera_q.get_single() else { return };
    let Some(ray) = window.cursor_position().and_then(|pos| camera.viewport_to_world(camera_tf, pos).ok()) else {
        cursor_state.hovered = None;
        return;
    };

    cursor_state.world_position = ground_hit(&ray, &terrain);

    // Their hit spheres rest on the ground, so tall buildings are clickable above the base.
    let selectables = targets.selectables.iter().filter(|(.., visibility)| visibility.get()).map(|(entity, tf, selectable, _)| {
        (entity, tf.translation + Vec3::Y * selectable.selection_radius, selectable.selection_radius)
    });
    let resources = targets.resources.iter().filter(|(.., visibility)| visibility.get()).map(|(entity, tf, _)| (entity, tf.translation, tf.scale.x * RESOURCE_HIT_RATIO));
    cursor_state.hovered = closest_hit(&ray, selectables.chain(resources));
}

/// Where `ray` first meets the terrain. Each step covers half the drop to the ground below,
/// so it slows down near the surface instead of skipping through hills.
fn ground_hit(ray: &Ray3d, terrain: &StaticTerrainHeights) -> Vec3 {
    let mut point = ray.origin;
    for _ in 0..MAX_GROUND_STEPS {
        let drop = point.y - terrain.get_height(point.x, point.z);
        if drop < GROUND_TOLERANCE {
            break;
        }
        point += *ray.direction * drop * 0.5;
    }
    point
}

/// The entity whose hit sphere (centre, radius) the ray passes most directly through.
fn closest_hit(ray: &Ray3d, candidates: impl Iterator<Item = (Entity, Vec3, f32)>) -> Option<Entity> {
    candidates
        .filter_map(|(entity, center, radius)| Some((entity, ray_offset(ray, center, radius)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(entity, _)| entity)
}

/// How far off-centre `ray` passes through the sphere, from 0 (centre) to 1 (edge), or `None` if it misses.
fn ray_offset(ray: &Ray3d, center: Vec3, radius: f32) -> Option<f32> {
    let distance = (center - ray.origin).dot(*ray.direction);
    let closest = ray.origin + *ray.direction * distance;
    let offset = closest.distance(center) / radius.max(distance * MIN_HIT_RATIO);
    (distance > 0.0 && offset < 1.0).then_some(offset)
}
