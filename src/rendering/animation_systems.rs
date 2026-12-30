use bevy::ecs::system::SystemParam;
use crate::core::components::*;
use crate::core::unit_stats::get_unit_stats;
use bevy::prelude::*;
use rand::Rng;
use bevy_animation::graph::AnimationNodeIndex;
use bevy_animation::prelude::{AnimationGraph, AnimationGraphHandle};

/// Units that haven't been given an animation controller yet.
type Uncontrolled = (Without<UnitAnimationController>, With<RTSUnit>);

#[derive(SystemParam)]
pub(crate) struct UncontrolledUnits<'w, 's> {
    query: Query<'w, 's, (Entity, &'static RTSUnit), Uncontrolled>,
}

#[derive(SystemParam)]
pub(crate) struct AnimationPlayerAssignment<'w, 's> {
    controllers: Query<'w, 's, (Entity, &'static mut UnitAnimationController), Without<AnimationPlayer>>,
    players: Query<'w, 's, Entity, With<AnimationPlayer>>,
}

#[derive(SystemParam)]
pub(crate) struct PendingGlbModels<'w, 's> {
    query: Query<'w, 's, (Entity, &'static SceneRoot, &'static mut UnitAnimationController, &'static RTSUnit), Without<AnimationPlayerSearched>>,
}


pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                add_missing_animation_controllers,
                setup_glb_animations,
                animation_state_manager,
                update_animations,
                sync_walk_speed,
                find_animation_players,
            )
                .chain(),
        )
        .add_event::<AnimationStateChangeEvent>();
    }
}

#[derive(Component, Debug, Clone)]
pub struct UnitAnimationController {
    pub current_state: AnimationState,
    pub animation_player: Option<Entity>,
    /// Graph node of each clip, in glTF order (empty until the model has loaded).
    pub clip_nodes: Vec<AnimationNodeIndex>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnimationState {
    Idle,
    Walking,
    Attacking,
    Death,
    Gathering,
}

#[derive(Event, Debug)]
pub struct AnimationStateChangeEvent {
    pub entity: Entity,
    pub new_state: AnimationState,
}

#[derive(SystemParam)]
pub(crate) struct AnimatedUnits<'w, 's> {
    query: Query<'w, 's, (Entity, &'static UnitAnimationController, Option<&'static Movement>, Option<&'static UnitState>)>,
}

/// Derives animation state from specialized state components each frame.
/// Priority: Death > InCombat > Gathering > Velocity-based.
pub fn animation_state_manager(
    units: AnimatedUnits,
    mut events: EventWriter<AnimationStateChangeEvent>,
) {
    for (entity, controller, movement, state) in units.query.iter() {
        let new_state = derive_animation_state(movement, state);
        if controller.current_state != new_state {
            events.send(AnimationStateChangeEvent { entity, new_state });
        }
    }
}

fn derive_animation_state(movement: Option<&Movement>, state: Option<&UnitState>) -> AnimationState {
    // Only corpses can't move.
    let Some(movement) = movement else { return AnimationState::Death };

    let is_walking = movement.current_velocity.length() > 0.1;
    if let Some(us) = state {
        match us {
            UnitState::InCombat => return AnimationState::Attacking,
            UnitState::Gathering => return AnimationState::Gathering,
            UnitState::Constructing if !is_walking => return AnimationState::Gathering,
            UnitState::MovingToResource | UnitState::ReturningToBase => {
                return AnimationState::Walking;
            }
            UnitState::DeliveringResources => return AnimationState::Idle,
            _ => {}
        }
    }

    if is_walking { AnimationState::Walking } else { AnimationState::Idle }
}

/// Loops `index`, resuming it if already active. A newly started clip gets a random
/// start offset and slightly varied speed so a crowd's animations don't cycle in sync.
fn play_with_speed(player: &mut AnimationPlayer, index: AnimationNodeIndex, unit_type: Option<&UnitType>) {
    if let Some(active) = player.animation_mut(index) {
        active.resume();
        return;
    }
    let mut rng = rand::thread_rng();
    let speed = unit_type.map_or(1.0, |ut| get_unit_stats(ut).animation_speed) * rng.gen_range(0.7..1.3);
    player.stop_all();
    player.play(index).repeat().set_speed(speed).seek_to(rng.gen_range(0.0..1.0));
}

/// Clips in every unit model, in glTF order: 0 Attack, 1 Death, 2 Idle, 3 Walk (flight, for flyers).
const CLIP_COUNT: usize = 4;

fn clip_index(state: &AnimationState) -> usize {
    match state {
        AnimationState::Attacking => 0,
        AnimationState::Death => 1,
        AnimationState::Idle | AnimationState::Gathering => 2,
        AnimationState::Walking => 3,
    }
}

/// Records each unit's new animation state and plays the matching clip.
pub fn update_animations(
    mut animation_events: EventReader<AnimationStateChangeEvent>,
    mut controllers: Query<(&mut UnitAnimationController, Option<&RTSUnit>)>,
    mut animation_players: Query<&mut AnimationPlayer>,
) {
    for event in animation_events.read() {
        let Ok((mut controller, rts_unit)) = controllers.get_mut(event.entity) else { continue };
        controller.current_state = event.new_state.clone();
        let Some(&node) = controller.clip_nodes.get(clip_index(&event.new_state)) else { continue };
        let Some(Ok(mut player)) = controller.animation_player.map(|player| animation_players.get_mut(player)) else { continue };
        if event.new_state == AnimationState::Death {
            player.stop_all().play(node); // Plays once and holds the final pose.
            continue;
        }
        play_with_speed(&mut player, node, rts_unit.and_then(|unit| unit.unit_type.as_ref()));
    }
}

/// Ground the walk clips cover per second at normal playback, in model units.
const WALK_CLIP_SPEED: f32 = 0.9;
/// Fastest walk playback (10 strides per second); beyond this, legs strobe at 60 fps.
const MAX_WALK_PLAYBACK: f32 = 8.0;

#[derive(SystemParam)]
pub(crate) struct Walkers<'w, 's> {
    query: Query<'w, 's, (&'static UnitAnimationController, &'static Movement, &'static Transform, &'static RTSUnit)>,
}

/// Matches ground units' leg speed to how fast they are actually moving. Flyers keep their own wingbeat.
pub(crate) fn sync_walk_speed(walkers: Walkers, mut players: Query<&mut AnimationPlayer>) {
    for (controller, movement, transform, unit) in &walkers.query {
        if unit.unit_type.is_none_or(|unit_type| unit_type.is_flyer()) { continue }
        let Some(&walk) = controller.clip_nodes.get(clip_index(&AnimationState::Walking)) else { continue };
        let Some(Ok(mut player)) = controller.animation_player.map(|player| players.get_mut(player)) else { continue };
        let Some(active) = player.animation_mut(walk) else { continue };
        let playback = movement.current_velocity.length() / (WALK_CLIP_SPEED * transform.scale.x);
        active.set_speed(playback.min(MAX_WALK_PLAYBACK));
    }
}

// System to find animation players for controllers
// This waits for GLB scene instantiation to complete before searching
pub fn find_animation_players(
    mut assignment: AnimationPlayerAssignment,
    children: Query<&Children>,
    parents: Query<&Parent>,
    scene_roots: Query<&SceneRoot>,
) {
    for (controller_entity, mut controller) in assignment.controllers.iter_mut() {
        let None = controller.animation_player else { continue; };
        // Check if this entity has a SceneRoot (GLB model)
        if let Ok(_scene_root) = scene_roots.get(controller_entity) {
            // For GLB scenes, wait until the entity has children before searching
            // This indicates the scene has been instantiated
            if children.get(controller_entity).is_err() {
                // No children yet, scene still loading
                continue;
            }

            // Scene is ready (has children), now search for animation players
            if let Some(player) =
                search_recursive_for_player(controller_entity, &children, &assignment.players, 0)
            {
                controller.animation_player = Some(player);
            }
        } else {
            // Non-GLB entity, use simpler search
            if let Some(player) = search_simple_for_player(
                controller_entity,
                &children,
                &parents,
                &assignment.players,
            ) {
                controller.animation_player = Some(player);
            }
        }
    }
}

// Recursive search for animation players in GLB scene hierarchies
fn search_recursive_for_player(
    entity: Entity,
    children: &Query<&Children>,
    animation_players: &Query<Entity, With<AnimationPlayer>>,
    depth: usize,
) -> Option<Entity> {
    if depth > 8 {
        return None;
    } // Prevent infinite recursion, deeper limit for GLB scenes

    // Check if this entity is an animation player
    if animation_players.get(entity).is_ok() {
        return Some(entity);
    }

    // Search children
    if let Ok(children_list) = children.get(entity) {
        for &child in children_list.iter() {
            if let Some(player) =
                search_recursive_for_player(child, children, animation_players, depth + 1)
            {
                return Some(player);
            }
        }
    }

    None
}

// Simple search for animation players in non-GLB entities
fn search_simple_for_player(
    entity: Entity,
    children: &Query<&Children>,
    parents: &Query<&Parent>,
    animation_players: &Query<Entity, With<AnimationPlayer>>,
) -> Option<Entity> {
    // Check direct children
    if let Ok(children_list) = children.get(entity) {
        for &child in children_list.iter() {
            if animation_players.get(child).is_ok() {
                return Some(child);
            }
        }
    }

    // Check siblings
    if let Ok(parent) = parents.get(entity) {
        if let Ok(siblings) = children.get(parent.get()) {
            for &sibling in siblings.iter() {
                if animation_players.get(sibling).is_ok() {
                    return Some(sibling);
                }
            }
        }
    }

    None
}


// System to retroactively add animation controllers to units that don't have them
pub fn add_missing_animation_controllers(
    mut commands: Commands,
    units: UncontrolledUnits,
) {
    for (entity, unit) in units.query.iter() {
        // Only add animation controller to units with a specific type
        let Some(_unit_type) = &unit.unit_type else {
            continue;
        };

        let animation_controller = UnitAnimationController {
            current_state: AnimationState::Idle,
            animation_player: None, // Will be populated by find_animation_players system
            clip_nodes: Vec::new(), // Will be populated by setup_glb_animations system
        };

        // Check if entity still exists before trying to add components
        if let Some(mut entity_commands) = commands.get_entity(entity) {
            // Add the animation controller to the entity
            entity_commands.insert(animation_controller);
        }
    }
}

/// Scene-hierarchy lookups used to find and drive a model's `AnimationPlayer`.
#[derive(SystemParam)]
pub(crate) struct SceneAnimationPlayers<'w, 's> {
    players: Query<'w, 's, &'static mut AnimationPlayer>,
    children: Query<'w, 's, &'static Children>,
}

/// Finds each loaded model's `AnimationPlayer` (often on a child entity), builds its clip graph,
/// and starts the clip for its current state.
pub fn setup_glb_animations(
    mut glb_models: PendingGlbModels,
    mut scene: SceneAnimationPlayers,
    mut animation_graphs: ResMut<Assets<AnimationGraph>>,
    mut commands: Commands,
    asset_server: Res<AssetServer>,
) {
    for (entity, scene_root, mut controller, rts_unit) in glb_models.query.iter_mut() {
        if scene.children.get(entity).is_err() {
            continue; // Scene not spawned yet.
        }
        let Some(mut entity_commands) = commands.get_entity(entity) else { continue };
        entity_commands.insert(AnimationPlayerSearched);
        let Some(player_entity) = search_for_animation_player_entity(entity, &scene.children, &scene.players) else {
            continue;
        };
        controller.animation_player = Some(player_entity);
        let Some(scene_path) = asset_server.get_path(scene_root.0.id()) else { continue };
        let scene_path = scene_path.path().display().to_string();
        let clips = (0..CLIP_COUNT).map(|clip| asset_server.load(format!("{scene_path}#Animation{clip}")));
        let (graph, clip_nodes) = AnimationGraph::from_clips(clips);
        let node = clip_nodes[clip_index(&controller.current_state)];
        controller.clip_nodes = clip_nodes;
        if let Some(mut player_commands) = commands.get_entity(player_entity) {
            player_commands.insert(AnimationGraphHandle(animation_graphs.add(graph)));
        }
        if let Ok(mut player) = scene.players.get_mut(player_entity) {
            play_with_speed(&mut player, node, rts_unit.unit_type.as_ref());
        }
    }
}

// Mark component to track that we've searched for an animation player
#[derive(Component)]
pub(crate) struct AnimationPlayerSearched;

// Helper function to recursively search for AnimationPlayer entity
fn search_for_animation_player_entity(
    entity: Entity,
    children: &Query<&Children>,
    animation_players: &Query<&mut AnimationPlayer>,
) -> Option<Entity> {
    search_for_animation_player_recursive(entity, children, animation_players, 0)
}

fn search_for_animation_player_recursive(
    entity: Entity,
    children: &Query<&Children>,
    animation_players: &Query<&mut AnimationPlayer>,
    depth: usize,
) -> Option<Entity> {
    if depth > 10 {
        return None;
    } // Prevent infinite recursion

    // Check if this entity has AnimationPlayer
    if animation_players.get(entity).is_ok() {
        return Some(entity);
    }

    // Search children
    if let Ok(children_list) = children.get(entity) {
        for &child in children_list.iter() {
            if let Some(player) =
                search_for_animation_player_recursive(child, children, animation_players, depth + 1)
            {
                return Some(player);
            }
        }
    }

    None
}
