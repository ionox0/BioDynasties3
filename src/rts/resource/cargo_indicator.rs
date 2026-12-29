use super::events::CargoPickedUpEvent;
use super::limbs::{Limb, LimbCutter};
use crate::core::components::*;
use bevy::prelude::*;

/// Where a limb is held relative to the carrier's head (or body) bone, in model units.
const LIMB_OFFSET: Vec3 = Vec3::new(0.0, 0.22, 0.3);

/// What a gatherer visibly carries: a limb cut from a corpse, or a green sphere for other resources.
// Owned by: ResourceStatePlugin (show_cargo, hide_cargo)
#[derive(Component)]
pub(super) struct CargoIndicator {
    gatherer: Entity,
}

pub(super) fn show_cargo(
    mut commands: Commands,
    mut events: EventReader<CargoPickedUpEvent>,
    mut cutter: LimbCutter,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for event in events.read() {
        if let Some(limb) = cutter.sever(event.source) {
            attach_limb(&mut commands, &cutter, limb, event);
            continue;
        }
        commands.entity(event.gatherer).with_child((
            CargoIndicator { gatherer: event.gatherer },
            Mesh3d(cutter.meshes.add(Sphere::new(0.134))),
            MeshMaterial3d(materials.add(sphere_material())),
            Transform::from_xyz(0.0, 2.5, -1.0),
        ));
    }
}

/// Puts the limb on the carrier's head at the size it had on the corpse.
fn attach_limb(commands: &mut Commands, cutter: &LimbCutter, limb: Limb, event: &CargoPickedUpEvent) {
    let gatherer = event.gatherer;
    let Ok([carrier, corpse]) = cutter.transforms.get_many([gatherer, event.source]) else { return };
    let scale = corpse.scale.x / carrier.scale.x;
    let find_bone = |wanted: &str| cutter.children.iter_descendants(gatherer).find(|&bone| cutter.names.get(bone).is_ok_and(|name| name.as_str() == wanted));
    let grip = find_bone("Head").or_else(|| find_bone("Body")); // Spiders, scorpions and centipedes have no head bone.
    commands.entity(grip.unwrap_or(gatherer)).with_child((
        CargoIndicator { gatherer },
        Mesh3d(limb.mesh),
        limb.material,
        Transform::from_translation(LIMB_OFFSET).with_scale(Vec3::splat(scale)),
    ));
}

fn sphere_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(0.22, 0.38, 0.08),
        emissive: LinearRgba::new(0.05, 0.10, 0.02, 1.0),
        metallic: 0.1,
        perceptual_roughness: 0.8,
        reflectance: 0.2,
        ..default()
    }
}

/// Removes cargo once it is delivered or dropped, or its carrier dies.
pub(super) fn hide_cargo(mut commands: Commands, indicators: Query<(Entity, &CargoIndicator)>, gatherers: Query<&ResourceGatherer>) {
    for (entity, indicator) in &indicators {
        if gatherers.get(indicator.gatherer).map_or(true, |gatherer| gatherer.carried_amount == 0.0) {
            commands.entity(entity).despawn_recursive();
        }
    }
}
