//! Centralized entity spawn factory.
//!
//! All unit and building spawns should go through `EntityFactory::spawn_unit` or
//! `EntityFactory::spawn_building` to ensure consistent component bundles.

use bevy::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::render::render_resource::Face;
use bevy::scene::SceneInstanceReady;
use bevy::utils::HashMap;
use crate::core::components::*;
use crate::core::resources::PlayerTeams;
use crate::core::unit_stats;
use crate::rendering::hover_effects::OriginalMaterial;

/// Centralized factory for spawning units and buildings.
pub struct EntityFactory;

impl EntityFactory {
    /// Spawn a unit at the given position for the given player.
    pub fn spawn_unit(
        commands: &mut Commands,
        asset_server: &AssetServer,
        unit_type: UnitType,
        position: Vec3,
        player_id: u8,
    ) -> Entity {
        let stats = unit_stats::get_unit_stats(&unit_type);
        let model_path = unit_model_path(&unit_type);

        let mut entity = commands.spawn((
            SceneRoot(asset_server.load(model_path)),
            Transform::from_translation(position).with_scale(Vec3::splat(stats.model_scale)),
            RTSUnit { player_id, unit_type: Some(unit_type) },
            Position { translation: position },
            Movement {
                max_speed: stats.movement.max_speed,
                ..default()
            },
            Route::default(),
            CollisionRadius { radius: stats.collision_radius },
            ProximityCellTracker::default(),
            Selectable::default(),
            RTSHealth {
                current: stats.health.current,
                max: stats.health.max,
                armor: stats.health.armor,
                regeneration_rate: stats.health.regeneration_rate,
                last_damage_time: 0.0,
            },
            Combat {
                attack_damage: stats.combat.attack_damage,
                attack_range: stats.combat.attack_range,
                attack_cooldown: 1.0 / stats.combat.attack_speed,
                last_attack_time: 0.0,
                target: None,
                closest_approach: f32::INFINITY,
                escaped: None,
                attack_type: stats.combat.attack_type,
                is_attacking: false,
                auto_attack: stats.combat.auto_attack,
            },
        ));

        add_gatherer_if_needed(&mut entity, &unit_type);

        entity.id()
    }

    /// Spawn a building, or the site of an unfinished one, at the given position for the given player.
    pub fn spawn_building(
        commands: &mut Commands,
        building_type: BuildingType,
        position: Vec3,
        player_id: u8,
        is_complete: bool,
    ) -> Entity {
        let (health, armor) = building_toughness(&building_type);
        let building = Building {
            player_id,
            building_type: building_type.clone(),
            progress: if is_complete { 1.0 } else { 0.0 },
            is_complete,
        };

        let mut entity = commands.spawn((
            Transform::from_translation(position).with_scale(Vec3::splat(building.scale())),
            RTSUnit { player_id, unit_type: None },
            Position { translation: position },
            building,
            RTSHealth {
                current: if is_complete { health } else { health * Building::SITE_HEALTH },
                max: health,
                armor,
                regeneration_rate: 0.0,
                last_damage_time: 0.0,
            },
            Selectable {
                is_selected: false,
                selection_radius: building_type.selection_radius(),
            },
            CollisionRadius { radius: building_type.collision_radius() },
            ProductionQueue::default(),
        ));

        entity.insert(Position { translation: position });

        entity.id()
    }
}

// ─── Helpers ────────────────────────────────────────────────────────────────

/// Gloss and self-glow applied to unit materials so they pop against the terrain.
const UNIT_ROUGHNESS: f32 = 0.35;
const UNIT_REFLECTANCE: f32 = 0.7;
const UNIT_GLOW: f32 = 0.3;

/// Styled copies keyed by original material.
type StyledMaterials = HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>;

/// A unit's identity, its scene hierarchy, and the mesh materials within it.
#[derive(SystemParam)]
pub(crate) struct UnitScene<'w, 's> {
    units: Query<'w, 's, &'static RTSUnit>,
    children: Query<'w, 's, &'static Children>,
    materials: Query<'w, 's, &'static MeshMaterial3d<StandardMaterial>>,
}

/// Swaps a unit's materials for high-contrast copies, cached so instances share them.
/// Registered once as a global observer: per-entity observers would each get their own cache,
/// giving every unit unique materials and defeating draw batching.
pub(crate) fn style_unit_materials(
    trigger: Trigger<SceneInstanceReady>,
    mut commands: Commands,
    scene: UnitScene,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut styled: Local<StyledMaterials>,
) {
    if !scene.units.get(trigger.entity()).is_ok_and(|unit| unit.unit_type.is_some()) { return }
    for descendant in scene.children.iter_descendants(trigger.entity()) {
        let Ok(original) = scene.materials.get(descendant) else { continue };
        let key = original.id();
        let Some(handle) = styled.get(&key).cloned().or_else(|| {
            let mut material = materials.get(&original.0)?.clone();
            material.perceptual_roughness = UNIT_ROUGHNESS;
            material.reflectance = UNIT_REFLECTANCE;
            material.emissive = LinearRgba::from(material.base_color) * UNIT_GLOW;
            material.emissive_texture = material.base_color_texture.clone();
            let handle = materials.add(material);
            styled.insert(key, handle.clone());
            Some(handle)
        }) else { continue };
        commands.entity(descendant).insert(MeshMaterial3d(handle));
    }
}

/// See-through dark grey that corpses are tinted.
const CORPSE_TINT: Color = Color::srgba(0.35, 0.35, 0.37, 0.4);

type CorpseMaterialData = (&'static MeshMaterial3d<StandardMaterial>, Option<&'static OriginalMaterial>);

/// A corpse's scene hierarchy and the mesh materials within it.
#[derive(SystemParam)]
pub(crate) struct CorpseScene<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    materials: Query<'w, 's, CorpseMaterialData>,
}

/// Swaps a unit's materials for dark grey copies when it becomes a corpse, cached like `style_unit_materials`.
/// Other resources have no meshes yet when they spawn, so they are unaffected.
pub(crate) fn tint_corpse(
    trigger: Trigger<OnAdd, ResourceSource>,
    mut commands: Commands,
    scene: CorpseScene,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut tinted: Local<StyledMaterials>,
) {
    for descendant in scene.children.iter_descendants(trigger.entity()) {
        let Ok((current, unhighlighted)) = scene.materials.get(descendant) else { continue };
        let living = unhighlighted.map_or(&current.0, |original| &original.handle);
        let Some(handle) = tinted.get(&living.id()).cloned().or_else(|| {
            let mut material = materials.get(living)?.clone();
            material.base_color = CORPSE_TINT;
            material.alpha_mode = AlphaMode::Blend;
            // Every layer of a see-through model is drawn, so unlit front faces keep piles of corpses cheap.
            material.unlit = true;
            material.double_sided = false;
            material.cull_mode = Some(Face::Back);
            let handle = materials.add(material);
            tinted.insert(living.id(), handle.clone());
            Some(handle)
        }) else { continue };
        commands.entity(descendant).insert(MeshMaterial3d(handle)).remove::<OriginalMaterial>();
    }
}

fn add_gatherer_if_needed(entity: &mut EntityCommands, unit_type: &UnitType) {
    if !unit_type.is_worker() { return }
    let (gather_rate, capacity) = if unit_type.is_flyer() { (15.0, 5.0) } else { (10.0, 10.0) };
    entity.insert(ResourceGatherer {
        gather_rate,
        capacity,
        carried_amount: 0.0,
        resource_type: None,
        target_resource: None,
    });
}

/// Max health and armor of a building.
fn building_toughness(building_type: &BuildingType) -> (f32, f32) {
    match building_type {
        BuildingType::Queen => (3000.0, 5.0),
        BuildingType::Nursery => (75.0, 0.0),
        BuildingType::WarriorChamber => (200.0, 2.0),
    }
}

fn unit_model_path(unit_type: &UnitType) -> String {
    let file = unit_type.display_name().to_lowercase().replace(' ', "_");
    format!("models/insects/v2/{file}_v2.glb#Scene0")
}

/// Gives a new building the model its owner's team uses.
pub(crate) fn add_building_model(
    trigger: Trigger<OnAdd, Building>,
    mut commands: Commands,
    buildings: Query<&Building>,
    teams: Res<PlayerTeams>,
    asset_server: Res<AssetServer>,
) {
    let Ok(building) = buildings.get(trigger.entity()) else { return };
    let Some(&team) = teams.0.get(&building.player_id) else { return };
    commands.entity(trigger.entity()).insert(building_model(&asset_server, &building.building_type, team));
}

pub(crate) fn building_model(asset_server: &AssetServer, building_type: &BuildingType, team: Team) -> SceneRoot {
    SceneRoot(asset_server.load(match (building_type, team) {
        (BuildingType::Queen, Team::Ants) => "models/objects/ant_cathedral.glb#Scene0",
        (BuildingType::Queen, Team::Spiders) => "models/objects/spider_den.glb#Scene0",
        (BuildingType::Queen, _) => "models/objects/queen_mound.glb#Scene0",
        (BuildingType::Nursery | BuildingType::WarriorChamber, _) => "models/objects/anthill.glb#Scene0",
    }))
}
