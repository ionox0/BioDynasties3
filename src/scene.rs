use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::pbr::{CascadeShadowConfig, CascadeShadowConfigBuilder};
use bevy::prelude::*;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::TAU;
use crate::core::components::*;
use crate::core::constants::{camera, movement};
use crate::core::resources::PlayerTeams;
use crate::entities::entity_factory::EntityFactory;
use crate::levels::Level;
use crate::world::static_terrain::{StaticTerrainHeights, ROCKY_TERRAIN_HEIGHT_THRESHOLD};

const INITIAL_CAMERA_DISTANCE: f32 = 450.0;
const INITIAL_CAMERA_PITCH: f32 = 0.85;

/// How far shadows reach, relative to the camera's zoom distance: enough to cover the usual view.
const SHADOW_RANGE_RATIO: f32 = 2.5;
/// Farther than this, shadows are too small to see and not worth drawing.
const MAX_SHADOW_DISTANCE: f32 = 4000.0;

/// Haze starts and becomes thickest this many zoom distances from the camera, so it only softens the far view.
const HAZE_RANGE_RATIO: (f32, f32) = (1.6, 9.0);
const HAZE_OPACITY: f32 = 0.75;

/// Where players 1, 2 and 3 start: the west edge, the south-east corner and the north-east corner.
pub const BASE_SPAWNS: [Vec3; 3] = [Vec3::new(-2550.0, 0.0, 0.0), Vec3::new(2550.0, 0.0, 2550.0), Vec3::new(2550.0, 0.0, -2550.0)];
/// Resources and props are scattered within this distance of the map centre, on each axis.
const SCATTER_EXTENT: f32 = 2550.0;

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (setup_scene, spawn_bases, scatter_map_resources, scatter_map_props, hide_fossils))
            .add_systems(Update, (handle_rts_camera_input, (fit_shadows_to_zoom, fit_haze_to_zoom)).chain());
    }
}

/// Spawns every player's Queen and three of their team's workers, on the side facing the map centre.
fn spawn_bases(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    terrain: Res<StaticTerrainHeights>,
    teams: Res<PlayerTeams>,
) {
    for (player_id, spawn) in (1..).zip(BASE_SPAWNS) {
        let Some(team) = teams.0.get(&player_id) else { continue };

        let base_pos = Vec3::new(spawn.x, terrain.get_height(spawn.x, spawn.z), spawn.z);
        EntityFactory::spawn_building(&mut commands, BuildingType::Queen, base_pos, player_id, true);

        for (offset, worker) in [(90.0, 0.0), (90.0, 40.0), (130.0, 0.0)].into_iter().zip(team.workers().cycle()) {
            let (x, z) = (base_pos.x - spawn.x.signum() * offset.0, base_pos.z + offset.1);
            EntityFactory::spawn_unit(&mut commands, &asset_server, worker, Vec3::new(x, terrain.get_height(x, z) + 1.0, z), player_id);
        }
    }
}

/// Scatters 50 resource sources across the map using a deterministic LCG.
fn scatter_map_resources(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    terrain: Res<StaticTerrainHeights>,
) {
    for (i, pos) in resource_scatter_positions(&terrain).into_iter().enumerate() {
        let rt = resource_type_for_index(i);
        let amount = resource_amount(&rt);
        commands.spawn((
            SceneRoot(asset_server.load("models/objects/crystal_stone_rock.glb#Scene0")),
            Transform::from_translation(pos).with_scale(Vec3::splat(70.0)),
            ResourceSource { resource_type: rt, amount },
            CollisionRadius { radius: 8.0 },
        ));
    }
}

/// Leaves fossils beside a few nectar sources far from every base.
fn hide_fossils(mut commands: Commands, asset_server: Res<AssetServer>, terrain: Res<StaticTerrainHeights>) {
    const FOSSILS: usize = 3;
    const MIN_FROM_BASE: f32 = 1200.0;
    const SIZE: f32 = 45.0;
    /// Outside the nectar, but within the space that props leave around it.
    const FROM_RESOURCE: Vec2 = Vec2::new(45.0, 0.0);

    let mut spots = resource_scatter_positions(&terrain);
    spots.retain(|spot| BASE_SPAWNS.iter().all(|base| base.distance(*spot) > MIN_FROM_BASE));
    for resource in spots.choose_multiple(&mut rand::thread_rng(), FOSSILS) {
        let spot = terrain.find_passable_near(resource.xz() + FROM_RESOURCE);
        commands.spawn((
            Fossil,
            SceneRoot(asset_server.load("models/objects/props/amber_fossil.glb#Scene0")),
            Transform::from_xyz(spot.x, terrain.get_height(spot.x, spot.y), spot.y).with_scale(Vec3::splat(SIZE)),
        ));
    }
}

// ─── Resource scatter helpers ────────────────────────────────────────────────

/// Generates 50 passable positions spread across the full map, avoiding spawn bases.
fn resource_scatter_positions(terrain: &StaticTerrainHeights) -> Vec<Vec3> {
    const TOTAL: usize = 50;
    const MIN_SPACING: f32 = 200.0;
    const MIN_FROM_BASE: f32 = 300.0;

    let mut positions: Vec<Vec3> = Vec::with_capacity(TOTAL);
    let mut seed = 0xDEAD_BEEFu64;

    while positions.len() < TOTAL {
        let x = (lcg_next(&mut seed) * 2.0 - 1.0) * SCATTER_EXTENT;
        let z = (lcg_next(&mut seed) * 2.0 - 1.0) * SCATTER_EXTENT;
        let y = terrain.get_height(x, z);

        if y > ROCKY_TERRAIN_HEIGHT_THRESHOLD { continue; }

        let flat = Vec2::new(x, z);
        if BASE_SPAWNS.iter().any(|base| base.xz().distance(flat) < MIN_FROM_BASE) { continue; }
        if positions.iter().any(|p| Vec2::new(p.x, p.z).distance(flat) < MIN_SPACING) { continue; }

        positions.push(Vec3::new(x, y, z));
    }
    positions
}

/// LCG pseudo-random number in [0, 1]. Uses 31 high bits → divide by i32::MAX.
fn lcg_next(seed: &mut u64) -> f32 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 33) as f32 / i32::MAX as f32
}

fn resource_type_for_index(_i: usize) -> ResourceType {
    ResourceType::Nectar
}

fn resource_amount(_rt: &ResourceType) -> f32 {
    800.0
}

// ─── Prop scatter ────────────────────────────────────────────────────────────

/// Scatters clusters of the level's props, keeping bases and resources clear.
fn scatter_map_props(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    terrain: Res<StaticTerrainHeights>,
    level: Res<Level>,
) {
    const CLUSTERS: usize = 110;
    const PROPS_PER_CLUSTER: usize = 6;
    const CLUSTER_RADIUS: f32 = 130.0;
    const MIN_FROM_BASE: f32 = 250.0;
    const MIN_FROM_RESOURCE: f32 = 70.0;

    let mut rng = rand::thread_rng();
    let resources = resource_scatter_positions(&terrain);
    let is_clear = |spot: Vec2| {
        BASE_SPAWNS.iter().all(|base| base.xz().distance(spot) > MIN_FROM_BASE)
            && resources.iter().all(|resource| resource.xz().distance(spot) > MIN_FROM_RESOURCE)
    };
    for _ in 0..CLUSTERS {
        let center = Vec2::new(rng.gen_range(-SCATTER_EXTENT..SCATTER_EXTENT), rng.gen_range(-SCATTER_EXTENT..SCATTER_EXTENT));
        for prop in level.props.choose_multiple(&mut rng, PROPS_PER_CLUSTER) {
            let spot = center + Vec2::from_angle(rng.gen_range(0.0..TAU)) * rng.gen_range(0.0..CLUSTER_RADIUS);
            if !is_clear(spot) { continue; }
            let position = Vec3::new(spot.x, terrain.get_height(spot.x, spot.y), spot.y);
            prop.spawn(&mut commands, &asset_server, position, (rng.gen_range(0.0..TAU), rng.gen_range(0.6..1.5)));
        }
    }
}

// ─── Camera setup & input ────────────────────────────────────────────────────

fn setup_scene(mut commands: Commands, terrain: Res<StaticTerrainHeights>, level: Res<Level>) {
    let mood = level.mood;
    // RTS camera starts over player 1's base (west edge)
    let rig = RTSCamera {
        focus: BASE_SPAWNS[0].xz(),
        yaw: 0.0,
        pitch: INITIAL_CAMERA_PITCH,
        distance: INITIAL_CAMERA_DISTANCE,
    };
    let haze = DistanceFog { color: mood.haze_color.with_alpha(HAZE_OPACITY), ..default() };
    commands.spawn((Camera3d::default(), camera_goal(&rig, &terrain), MainCamera, haze, rig));
    commands.insert_resource(ClearColor(mood.haze_color));

    // Sun
    commands.spawn((
        DirectionalLight {
            color: mood.sun_color,
            illuminance: 32000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::default().looking_to(mood.sun_direction, Vec3::Y),
    ));

    // Ambient fill
    commands.insert_resource(AmbientLight {
        color: mood.ambient_color,
        brightness: 500.0,
    });
}

/// The player's RTS camera.
#[derive(SystemParam)]
pub(crate) struct MainCameras<'w, 's> {
    query: Query<'w, 's, (&'static mut Transform, &'static mut RTSCamera), With<MainCamera>>,
}

/// Mouse and keyboard state that steers the camera.
#[derive(SystemParam)]
pub(crate) struct CameraInput<'w> {
    keyboard: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    motion: Res<'w, AccumulatedMouseMotion>,
    scroll: Res<'w, AccumulatedMouseScroll>,
}

impl CameraInput<'_> {
    /// -1, 0 or 1 depending on which of two opposing keys is held.
    fn axis(&self, negative: KeyCode, positive: KeyCode) -> f32 {
        f32::from(self.keyboard.pressed(positive)) - f32::from(self.keyboard.pressed(negative))
    }

    /// `fast` while Shift is held, `hyper` while Alt is held, otherwise 1.
    fn speed_multiplier(&self, fast: f32, hyper: f32) -> f32 {
        if self.keyboard.pressed(KeyCode::ShiftLeft) { fast }
            else if self.keyboard.pressed(KeyCode::AltLeft) { hyper }
            else { 1.0 }
    }
}

/// WASD pans, middle-mouse drag or the arrow keys rotate and tilt, and scrolling zooms.
/// Uses real time so the camera feels the same at any game speed.
pub(crate) fn handle_rts_camera_input(
    input: CameraInput,
    mut cameras: MainCameras,
    terrain: Res<StaticTerrainHeights>,
    time: Res<Time<Real>>,
) {
    let Ok((mut transform, mut rig)) = cameras.query.get_single_mut() else { return };
    let dt = time.delta_secs();
    pan(&mut rig, &input, dt);
    orbit(&mut rig, &input, dt);
    zoom(&mut rig, &input);

    let goal = camera_goal(&rig, &terrain);
    let ease = 1.0 - (-camera::SMOOTHING_RATE * dt).exp();
    transform.translation = transform.translation.lerp(goal.translation, ease);
    transform.rotation = transform.rotation.slerp(goal.rotation, ease);
}

/// Sizes the shadow map to the zoom level: sharp up close, wide from afar.
/// A single cascade draws each unit only once more, which matters with big armies.
fn fit_shadows_to_zoom(cameras: Query<&RTSCamera>, mut suns: Query<&mut CascadeShadowConfig>) {
    let (Ok(rig), Ok(mut shadows)) = (cameras.get_single(), suns.get_single_mut()) else { return };
    *shadows = CascadeShadowConfigBuilder {
        num_cascades: 1,
        maximum_distance: (rig.distance * SHADOW_RANGE_RATIO).min(MAX_SHADOW_DISTANCE),
        ..default()
    }
    .build();
}

/// Keeps haze to the far part of the view at any zoom.
fn fit_haze_to_zoom(mut cameras: Query<(&RTSCamera, &mut DistanceFog)>) {
    for (rig, mut haze) in &mut cameras {
        haze.falloff = FogFalloff::Linear { start: rig.distance * HAZE_RANGE_RATIO.0, end: rig.distance * HAZE_RANGE_RATIO.1 };
    }
}

/// Moves the focus relative to the camera's heading.
fn pan(rig: &mut RTSCamera, input: &CameraInput, dt: f32) {
    let direction = Vec2::new(input.axis(KeyCode::KeyA, KeyCode::KeyD), input.axis(KeyCode::KeyW, KeyCode::KeyS));
    let speed = camera::CAMERA_MOVE_SPEED * input.speed_multiplier(10.0, 50.0);
    let step = Vec2::from_angle(-rig.yaw).rotate(direction.normalize_or_zero()) * speed * dt;
    rig.focus = (rig.focus + step).clamp(Vec2::splat(-movement::CAMERA_BOUNDARY), Vec2::splat(movement::CAMERA_BOUNDARY));
}

fn orbit(rig: &mut RTSCamera, input: &CameraInput, dt: f32) {
    let keys = Vec2::new(input.axis(KeyCode::ArrowRight, KeyCode::ArrowLeft), input.axis(KeyCode::ArrowDown, KeyCode::ArrowUp));
    let mut turn = keys * camera::KEY_ORBIT_SPEED * dt;
    if input.mouse.pressed(MouseButton::Middle) {
        turn += Vec2::new(-input.motion.delta.x, input.motion.delta.y) * camera::DRAG_SENSITIVITY;
    }
    rig.yaw += turn.x;
    rig.pitch = (rig.pitch + turn.y).clamp(camera::MIN_PITCH, camera::MAX_PITCH);
}

fn zoom(rig: &mut RTSCamera, input: &CameraInput) {
    let multiplier = input.speed_multiplier(camera::ZOOM_SPEED_FAST_MULTIPLIER, camera::ZOOM_SPEED_HYPER_MULTIPLIER);
    let delta = input.scroll.delta.y * camera::SCROLL_ZOOM_SENSITIVITY * multiplier;
    rig.distance = (rig.distance - delta).clamp(camera::MIN_DISTANCE, camera::MAX_DISTANCE);
}

/// Where the camera belongs: `distance` back from its focus on the ground, but never inside a hill.
fn camera_goal(rig: &RTSCamera, terrain: &StaticTerrainHeights) -> Transform {
    let focus = Vec3::new(rig.focus.x, terrain.get_height(rig.focus.x, rig.focus.y), rig.focus.y);
    let rotation = Quat::from_euler(EulerRot::YXZ, rig.yaw, -rig.pitch, 0.0);
    let mut position = focus + rotation * Vec3::Z * rig.distance;
    position.y = position.y.max(terrain.get_height(position.x, position.z) + camera::MIN_HEIGHT_ABOVE_TERRAIN);
    Transform::from_translation(position).with_rotation(rotation)
}
