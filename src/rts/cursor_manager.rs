//! Cursor manager — ray-cast hit-tests each frame and maintains `CursorState`.
//!
//! `CursorState.hovered` is the single answer to "what is under the cursor": the highlight,
//! tooltip, click selection and right-click orders all read it, so they always agree.

use bevy::ecs::system::SystemParam;
use bevy::input::InputSystem;
use bevy::prelude::*;
use crate::core::components::{ResourceSource, Selectable};

/// Hit radius of resources and corpses, which have no `Selectable`, per unit of model scale.
const RESOURCE_HIT_RATIO: f32 = 0.5;
/// Smallest hit radius per unit of camera distance, so distant things stay clickable (about 20 pixels).
const MIN_HIT_RATIO: f32 = 0.025;

/// Everything the cursor can hover: units and buildings, then resources and corpses.
#[derive(SystemParam)]
struct CursorTargets<'w, 's> {
    selectables: Query<'w, 's, (Entity, &'static Transform, &'static Selectable)>,
    resources: Query<'w, 's, (Entity, &'static Transform), With<ResourceSource>>,
}

/// Current cursor state — ground position and the entity under it.
// Owned by: CursorManagerPlugin (update_cursor_state)
#[derive(Resource, Debug, Default)]
pub struct CursorState {
    pub hovered: Option<Entity>,
    pub world_position: Vec3,
}

pub struct CursorManagerPlugin;

impl Plugin for CursorManagerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CursorState>()
            .add_systems(PreUpdate, update_cursor_state.after(InputSystem));
    }
}

fn update_cursor_state(
    mut cursor_state: ResMut<CursorState>,
    windows: Query<&Window>,
    camera_q: Query<(&Camera, &GlobalTransform)>,
    targets: CursorTargets,
) {
    let Ok(window) = windows.get_single() else { return };
    let Ok((camera, camera_tf)) = camera_q.get_single() else { return };
    let Some(ray) = window.cursor_position().and_then(|pos| camera.viewport_to_world(camera_tf, pos).ok()) else {
        cursor_state.hovered = None;
        return;
    };

    // Approximate ground plane intersection (y ≈ 0)
    let ground_t = if ray.direction.y.abs() > 0.001 {
        (-ray.origin.y / ray.direction.y).max(0.0)
    } else {
        1000.0
    };
    cursor_state.world_position = ray.origin + *ray.direction * ground_t;

    let selectables = targets.selectables.iter().map(|(entity, tf, selectable)| (entity, tf.translation, selectable.selection_radius));
    let resources = targets.resources.iter().map(|(entity, tf)| (entity, tf.translation, tf.scale.x * RESOURCE_HIT_RATIO));
    cursor_state.hovered = closest_hit(&ray, selectables.chain(resources));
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
