//! Patrols: right-drag lays a scent trail that the selected fighters walk back and forth along.
//!
//! `Patrol` outlasts fights. Combat only changes `UnitState`, and `walk_patrols` resumes once the unit is idle.
//!
//! System order each Update frame:
//!   draw_trail (drag → PatrolEvent) → start_patrols → walk_patrols → show_trails

use std::sync::Arc;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::core::components::*;
use crate::core::GameSet;
use crate::rts::combat::events::CombatStopEvent;
use crate::rts::combat::CombatSet;
use crate::rts::cursor_manager::CursorState;
use crate::rts::movement::clamp_to_map;
use crate::rts::movement::events::MovementTargetEvent;
use crate::rts::movement::unit_commands::right_click_command;
use crate::world::building_grid::BuildingGrid;
use crate::world::static_terrain::StaticTerrainHeights;

/// Distance between the points of a trail.
const POINT_SPACING: f32 = 60.0;
/// Units this close to a point head for the next one, so groups don't jam on the exact spot.
const POINT_RADIUS: f32 = 40.0;
const TRAIL_COLOR: Color = Color::srgb(1.0, 0.7, 0.2);
/// Height of the drawn trail above the ground.
const TRAIL_HEIGHT: f32 = 3.0;
/// Pieces each stretch of trail is drawn in, to follow the terrain.
const TRAIL_PIECES: usize = 8;

/// The trail being drawn, while the button is held.
// Owned by: PatrolPlugin (draw_trail)
#[derive(Resource, Default)]
struct DrawnTrail(Option<Vec<Vec3>>);

/// Sends a unit to patrol a trail of at least two points.
#[derive(Event, Debug, Clone)]
pub struct PatrolEvent {
    pub unit: Entity,
    pub trail: Arc<[Vec3]>,
}

pub struct PatrolPlugin;

impl Plugin for PatrolPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DrawnTrail>()
            .add_event::<PatrolEvent>()
            .insert_gizmo_config(DefaultGizmoConfigGroup, GizmoConfig { line_width: 4.0, ..default() })
            .add_systems(
                Update,
                (draw_trail, start_patrols, walk_patrols, show_trails)
                    .chain()
                    .after(CombatSet)
                    .before(right_click_command) // So the player's orders have the last word.
                    .in_set(GameSet::RtsUpdate),
            );
    }
}

type IsFighter = (With<Combat>, Without<ResourceGatherer>, Without<Building>);

#[derive(SystemParam)]
struct Fighters<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Selectable), IsFighter>,
}

impl Fighters<'_, '_> {
    fn selected(&self) -> impl Iterator<Item = Entity> + '_ {
        self.query.iter().filter(|(_, selectable)| selectable.is_selected).map(|(entity, _)| entity)
    }
}

#[derive(SystemParam)]
struct TrailInput<'w> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    cursor: Res<'w, CursorState>,
}

impl TrailInput<'_> {
    fn is_drag_starting(&self) -> bool {
        self.mouse.just_pressed(MouseButton::Right) && self.cursor.hovered.is_none() && !self.cursor.is_over_ui
    }
}

/// The ground a trail is laid on.
#[derive(SystemParam)]
struct Ground<'w> {
    terrain: Res<'w, StaticTerrainHeights>,
    buildings: Res<'w, BuildingGrid>,
}

/// Lays points along a right-drag from open ground, and sends the selected fighters along them on release.
/// The press itself is a move order, so they are already on their way to the start.
fn draw_trail(
    input: TrailInput,
    ground: Ground,
    fighters: Fighters,
    mut drawn: ResMut<DrawnTrail>,
    mut patrols: EventWriter<PatrolEvent>,
) {
    if input.is_drag_starting() && fighters.selected().next().is_some() {
        drawn.0 = Some(Vec::new());
    }
    if !input.mouse.pressed(MouseButton::Right) {
        let Some(points) = drawn.0.take().filter(|points| points.len() > 1) else { return };
        let trail: Arc<[Vec3]> = points.into();
        patrols.send_batch(fighters.selected().map(|unit| PatrolEvent { unit, trail: trail.clone() }));
        return;
    }
    let Some(points) = drawn.0.as_mut() else { return };
    let point = clamp_to_map(input.cursor.world_position);
    let is_spaced = points.last().is_none_or(|last| last.xz().distance(point.xz()) >= POINT_SPACING);
    if is_spaced && ground.terrain.is_passable(point.x, point.z) && !ground.buildings.is_occupied(point) {
        points.push(point);
    }
}

fn start_patrols(
    mut commands: Commands,
    mut events: EventReader<PatrolEvent>,
    mut combat_stops: EventWriter<CombatStopEvent>,
    mut moves: EventWriter<MovementTargetEvent>,
) {
    for PatrolEvent { unit, trail } in events.read() {
        let Some(mut entity) = commands.get_entity(*unit) else { continue };
        entity.insert((Patrol::new(trail.clone()), UnitState::Patrolling));
        combat_stops.send(CombatStopEvent { entity: *unit });
        moves.send(MovementTargetEvent::new(*unit, trail[0]));
    }
}

type PatrollerData = (Entity, &'static mut Patrol, &'static UnitState, &'static Combat, &'static Transform);

#[derive(SystemParam)]
struct Patrollers<'w, 's> {
    query: Query<'w, 's, PatrollerData, Without<Dying>>,
}

/// Leads patrollers from point to point, and back to their trail once a fight is over.
/// Skips points that have since been built on.
fn walk_patrols(
    mut commands: Commands,
    mut patrollers: Patrollers,
    buildings: Res<BuildingGrid>,
    mut moves: EventWriter<MovementTargetEvent>,
) {
    for (entity, mut patrol, state, combat, tf) in &mut patrollers.query {
        if combat.target.is_some() {
            continue;
        }
        let point = patrol.point();
        let has_passed = tf.translation.xz().distance(point.xz()) < POINT_RADIUS || buildings.is_occupied(point);
        match state {
            UnitState::Patrolling if has_passed => patrol.advance(),
            UnitState::Idle => { commands.entity(entity).insert(UnitState::Patrolling); }
            _ => continue,
        }
        moves.send(MovementTargetEvent::new(entity, patrol.point()));
    }
}

/// Draws the trail being laid and those of selected patrollers.
fn show_trails(mut gizmos: Gizmos, drawn: Res<DrawnTrail>, patrollers: Query<(&Patrol, &Selectable)>, terrain: Res<StaticTerrainHeights>) {
    let selected = patrollers.iter().filter(|(_, selectable)| selectable.is_selected).map(|(patrol, _)| patrol.trail.as_ref());
    for trail in selected.chain(drawn.0.as_deref()) {
        let pieces = trail.windows(2).flat_map(|ends| (0..=TRAIL_PIECES).map(|i| ends[0].lerp(ends[1], i as f32 / TRAIL_PIECES as f32)));
        gizmos.linestrip(pieces.map(|pos| pos.with_y(terrain.get_height(pos.x, pos.z) + TRAIL_HEIGHT)), TRAIL_COLOR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rts::combat::CombatPlugin;
    use crate::rts::discovery::ProgressEvent;
    use crate::rts::movement::events::StopMovementEvent;
    use crate::world::triplanar_mapping::SimpleMaterial;
    use crate::world::FogOfWarPlugin;

    fn unit(player_id: u8, position: Vec3) -> impl Bundle {
        let health = RTSHealth { current: 1000.0, max: 1000.0, ..default() };
        (RTSUnit { player_id, unit_type: None }, Transform::from_translation(position), CollisionRadius { radius: 5.0 }, health)
    }

    #[test]
    fn patrol_turns_back_at_both_ends() {
        let mut patrol = Patrol::new([Vec3::ZERO, Vec3::X, Vec3::Y].into());
        let visited: Vec<_> = (0..5).map(|_| { patrol.advance(); patrol.next }).collect();
        assert_eq!(visited, [1, 2, 1, 0, 1]);
    }

    #[test]
    fn patrol_resumes_after_a_fight() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<SimpleMaterial>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins((CombatPlugin, FogOfWarPlugin))
            .add_event::<PatrolEvent>()
            .add_event::<ProgressEvent>()
            .add_event::<MovementTargetEvent>()
            .add_event::<StopMovementEvent>()
            .insert_resource(BuildingGrid::new())
            .add_systems(Update, (start_patrols, walk_patrols).chain().after(CombatSet).in_set(GameSet::RtsUpdate));
        let patroller = app.world_mut().spawn((unit(1, Vec3::ZERO), Combat::default())).id();
        app.update();
        app.world_mut().send_event(PatrolEvent { unit: patroller, trail: [Vec3::ZERO, Vec3::X * 500.0].into() });
        let run = |app: &mut App| (0..5).for_each(|_| app.update());
        run(&mut app);
        let state = |app: &App| *app.world().get::<UnitState>(patroller).unwrap();
        assert_eq!(state(&app), UnitState::Patrolling);
        assert_eq!(app.world().get::<Patrol>(patroller).unwrap().next, 1);

        let enemy = app.world_mut().spawn(unit(2, Vec3::X * 12.0)).id();
        run(&mut app);
        assert_eq!(app.world().get::<Combat>(patroller).unwrap().target, Some(enemy));
        assert_ne!(state(&app), UnitState::Patrolling);

        app.world_mut().despawn(enemy);
        run(&mut app);
        assert_eq!(state(&app), UnitState::Patrolling);
        assert_eq!(app.world().get::<Patrol>(patroller).unwrap().next, 1);
    }
}
