//! Cuts limbs off corpses at runtime, using the bone names and skin weights of the unit models.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::mesh::skinning::SkinnedMesh;
use bevy::render::mesh::{Indices, MeshAabb, VertexAttributeValues};
use bevy::utils::HashMap;
use rand::seq::SliceRandom;
use crate::rendering::hover_effects::OriginalMaterial;

/// Bone name prefixes of the limbs worth carrying.
const LIMB_PREFIXES: [&str; 7] = ["leg", "cleg", "tailleg", "arm", "raised", "wing", "jaw"];
/// Limbs reaching less than this from their centre are too small to see, in model units.
const MIN_LIMB_REACH: f32 = 0.15;
/// Shrinks a severed limb into its joint. Not zero, which would break the stump's normals.
const SEVERED_SCALE: f32 = 0.01;

/// A limb as a plain mesh: centred, with its long axis along X.
pub struct Limb {
    pub mesh: Handle<Mesh>,
    pub material: MeshMaterial3d<StandardMaterial>,
}

type SkinData = (&'static Mesh3d, &'static MeshMaterial3d<StandardMaterial>, &'static SkinnedMesh, Option<&'static OriginalMaterial>);

/// Limbs already cut, by model mesh and root bone name. `None` if too small.
type CutLimbs = HashMap<(AssetId<Mesh>, Name), Option<Handle<Mesh>>>;

#[derive(SystemParam)]
pub struct LimbCutter<'w, 's> {
    pub children: Query<'w, 's, &'static Children>,
    pub names: Query<'w, 's, &'static Name>,
    pub transforms: Query<'w, 's, &'static mut Transform>,
    skins: Query<'w, 's, SkinData>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    cut: Local<'s, CutLimbs>,
}

impl LimbCutter<'_, '_> {
    /// Removes a random limb from `corpse`, or copies a missing one if none are left.
    /// Returns `None` for anything without limbs.
    pub fn sever(&mut self, corpse: Entity) -> Option<Limb> {
        let (model, material, skin, unhighlighted) = self.children.iter_descendants(corpse).find_map(|entity| self.skins.get(entity).ok())?;
        let mut roots: Vec<Entity> = skin.joints.iter().copied().filter(|&joint| self.names.get(joint).is_ok_and(is_limb_root)).collect();
        roots.shuffle(&mut rand::thread_rng());
        roots.sort_by_key(|&root| self.transforms.get(root).is_ok_and(|joint| joint.scale.x < 1.0));

        for root in roots {
            let key = (model.id(), self.names.get(root).ok()?.clone());
            if !self.cut.contains_key(&key) {
                let in_limb: Vec<bool> = skin.joints.iter()
                    .map(|&joint| joint == root || self.children.iter_descendants(root).any(|child| child == joint))
                    .collect();
                let limb = extract_limb(self.meshes.get(model)?, &in_limb);
                self.cut.insert(key.clone(), limb.map(|mesh| self.meshes.add(mesh)));
            }
            let Some(Some(mesh)) = self.cut.get(&key) else { continue };
            self.transforms.get_mut(root).ok()?.scale = Vec3::splat(SEVERED_SCALE);
            let material = unhighlighted.map_or_else(|| material.clone(), |original| MeshMaterial3d(original.handle.clone()));
            return Some(Limb { mesh: mesh.clone(), material });
        }
        None
    }
}

/// Bones are named `leg2L_1`, `leg2L_2`, … from the body outwards; single-bone centipede legs have no suffix.
fn is_limb_root(name: &Name) -> bool {
    LIMB_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) && !name.ends_with("_2") && !name.ends_with("_3")
}

/// Copies the triangles whose vertices all mainly follow a bone flagged in `in_limb`.
fn extract_limb(model: &Mesh, in_limb: &[bool]) -> Option<Mesh> {
    let VertexAttributeValues::Uint16x4(joints) = model.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)? else { return None };
    let VertexAttributeValues::Float32x4(weights) = model.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)? else { return None };
    let follows_limb = |vertex: usize| {
        let main = (0..4).max_by(|&a, &b| weights[vertex][a].total_cmp(&weights[vertex][b]));
        main.is_some_and(|slot| in_limb[joints[vertex][slot] as usize])
    };
    let indices: Vec<usize> = model.indices()?.iter().collect();
    let kept: Vec<u32> = indices
        .chunks_exact(3)
        .filter(|triangle| triangle.iter().all(|&vertex| follows_limb(vertex)))
        .flatten()
        .map(|&vertex| vertex as u32)
        .collect();
    if kept.is_empty() { return None }

    let mut limb = model.clone()
        .with_removed_attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
        .with_removed_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        .with_inserted_indices(Indices::U32(kept));
    limb.duplicate_vertices(); // Leaves only the kept triangles' vertices.
    let center = Vec3::from(limb.compute_aabb()?.center);
    let tip = limb.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?.iter()
        .map(|&position| Vec3::from(position) - center)
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?;
    if tip.length() < MIN_LIMB_REACH { return None }
    Some(limb.translated_by(-center).rotated_by(Quat::from_rotation_arc(tip.normalize(), Vec3::X)))
}
