//! Bottom action bar — always-visible panel combining:
//!   • BUILD section (left): placement buttons for Queen, Nursery and Warrior Chamber.
//!   • PRODUCE section (right): unit buttons for the currently selected building, and one to empty its garrison.
//!   • A button to select every idle worker (far right).
//!
//! Fires `StartPlacementEvent`, `QueueProductionEvent`, `ReleaseGarrisonEvent` and selection changes via events only.
//! No direct mutation of `BuildingPlacement` or `ProductionQueue`.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::ai::USER_ID;
use crate::core::checkpoints::Progress;
use crate::core::components::{Building, BuildingType, Dying, Garrison, ProductionQueue, ResourceGatherer, RTSUnit, Selectable, Team, UnitState, UnitType};
use crate::core::resources::PlayerTeams;
use crate::rts::combat::garrison::ReleaseGarrisonEvent;
use crate::rts::construction::ConstructionCompletedEvent;
use crate::rts::production::QueueProductionEvent;
use crate::rts::selection::{SelectionChangedEvent, SelectionClearedEvent};
use crate::ui::placement::StartPlacementEvent;

// ─── SystemParam query structs ────────────────────────────────────────────────

/// Buttons whose interaction state changed this frame.
type ButtonInteractionChanged = (Changed<Interaction>, With<Button>);

#[derive(SystemParam)]
pub(crate) struct BuildButtons<'w, 's> {
    query: Query<'w, 's, (&'static Interaction, &'static BuildButton), ButtonInteractionChanged>,
}

#[derive(SystemParam)]
pub(crate) struct UnitButtons<'w, 's> {
    query: Query<'w, 's, (&'static Interaction, &'static UnitProductionButton), ButtonInteractionChanged>,
}

#[derive(SystemParam)]
pub(crate) struct AllBuildings<'w, 's> {
    query: Query<'w, 's, (Entity, &'static Building, &'static Garrison, &'static Selectable), With<ProductionQueue>>,
}

#[derive(SystemParam)]
pub(crate) struct ChangedSelectionBuildings<'w, 's> {
    query: Query<'w, 's, Entity, (With<Building>, Changed<Selectable>)>,
}

/// Buildings that units just entered or left.
#[derive(SystemParam)]
pub(crate) struct ChangedGarrisons<'w, 's> {
    query: Query<'w, 's, &'static Selectable, Changed<Garrison>>,
}

#[derive(SystemParam)]
pub(crate) struct ReleaseButtons<'w, 's> {
    query: Query<'w, 's, (&'static Interaction, &'static ReleaseButton), ButtonInteractionChanged>,
}

#[derive(SystemParam)]
struct IdleWorkerButtons<'w, 's> {
    query: Query<'w, 's, &'static Interaction, (Changed<Interaction>, With<IdleWorkersButton>)>,
}

type IsLivingWorker = (With<ResourceGatherer>, Without<Dying>);

#[derive(SystemParam)]
struct LivingWorkers<'w, 's> {
    query: Query<'w, 's, (Entity, &'static RTSUnit, &'static UnitState), IsLivingWorker>,
}

#[derive(SystemParam)]
pub(crate) struct ActionPanelSections<'w, 's> {
    query: Query<'w, 's, Entity, With<ActionPanelUnitsSection>>,
}

#[derive(SystemParam)]
struct SelectedBuildingQueue<'w, 's> {
    query: Query<'w, 's, (&'static Building, &'static Selectable, &'static ProductionQueue)>,
}

// ─── Components ───────────────────────────────────────────────────────────────

/// Marker for the root action bar node.
#[derive(Component)]
pub struct ActionPanel;

/// Marker for the right (PRODUCE) section — rebuilt on building selection changes.
#[derive(Component)]
struct ActionPanelUnitsSection;

/// Marker for the text node that shows the current production queue state.
#[derive(Component)]
struct QueueDisplay;

/// Button that starts building placement mode.
#[derive(Component, Clone)]
struct BuildButton {
    building_type: BuildingType,
}

/// Button that queues `count` units for production.
#[derive(Component, Clone)]
pub struct UnitProductionButton {
    pub building: Entity,
    pub unit_type: UnitType,
    pub count: usize,
}

/// Button that brings out everyone inside a building.
#[derive(Component)]
pub struct ReleaseButton(Entity);

/// Button that selects all of the user's idle workers.
#[derive(Component)]
struct IdleWorkersButton;

/// How many units the batch button under each unit queues at once.
const BATCH_SIZE: usize = 10;

// ─── Plugin ──────────────────────────────────────────────────────────────────

pub struct ActionPanelPlugin;

impl Plugin for ActionPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_action_panel)
            .add_systems(
                Update,
                // Clicks first, or rebuilding the section would lose them.
                (handle_build_buttons, handle_unit_buttons, handle_release_button, handle_idle_workers_button, update_units_section, update_queue_display).chain(),
            );
    }
}

// ─── Setup ───────────────────────────────────────────────────────────────────

fn setup_action_panel(mut commands: Commands) {
    commands
        .spawn((
            ActionPanel,
            Interaction::default(), // Keeps clicks from reaching the world.
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                min_height: Val::Px(88.0),
                flex_direction: FlexDirection::Row,
                padding: UiRect::all(Val::Px(8.0)),
                column_gap: Val::Px(12.0),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.08, 0.08, 0.08, 0.92)),
            ZIndex(800),
        ))
        .with_children(|parent| {
            spawn_build_section(parent);
            // Vertical divider
            parent.spawn((
                Node { width: Val::Px(1.0), height: Val::Percent(80.0), ..default() },
                BackgroundColor(Color::srgb(0.3, 0.3, 0.3)),
            ));
            spawn_produce_section(parent);
            spawn_production_button(parent, IdleWorkersButton, "Select idle\nworkers".to_string(), 46.0);
        });
}

fn spawn_build_section(parent: &mut ChildBuilder) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            width: Val::Px(260.0),
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                Text::new("BUILD"),
                TextFont { font_size: 10.0, ..default() },
                TextColor(Color::srgb(0.7, 0.7, 0.5)),
            ));
            col.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(6.0), ..default() })
                .with_children(|row| {
                    spawn_build_button(row, BuildingType::Queen, "Queen", BuildingType::Queen.build_cost_nectar());
                    spawn_build_button(row, BuildingType::Nursery, "Nursery", BuildingType::Nursery.build_cost_nectar());
                    spawn_build_button(row, BuildingType::WarriorChamber, "Warrior", BuildingType::WarriorChamber.build_cost_nectar());
                });
        });
}

fn spawn_produce_section(parent: &mut ChildBuilder) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                Text::new("PRODUCE  (select a building)"),
                TextFont { font_size: 10.0, ..default() },
                TextColor(Color::srgb(0.7, 0.7, 0.5)),
            ));
            col.spawn((
                ActionPanelUnitsSection,
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(6.0),
                    row_gap: Val::Px(4.0),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
            ));
            col.spawn((
                QueueDisplay,
                Text::new(""),
                TextFont { font_size: 9.0, ..default() },
                TextColor(Color::srgb(0.6, 0.8, 0.6)),
            ));
        });
}

fn spawn_build_button(parent: &mut ChildBuilder, bt: BuildingType, name: &str, cost: f32) {
    parent
        .spawn((
            BuildButton { building_type: bt },
            Button,
            Node {
                width: Val::Px(80.0),
                height: Val::Px(54.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.2, 0.2, 0.35, 0.9)),
            BorderColor(Color::srgb(0.4, 0.4, 0.6)),
        ))
        .with_children(|btn| {
            btn.spawn((Text::new(name), TextFont { font_size: 10.0, ..default() }, TextColor(Color::WHITE)));
            btn.spawn((Text::new(format!("{cost:.0}N")), TextFont { font_size: 9.0, ..default() }, TextColor(Color::srgb(1.0, 0.85, 0.3))));
        });
}

/// A unit's produce button, with a smaller button beneath it that queues a batch.
fn spawn_unit_button(parent: &mut ChildBuilder, building: Entity, unit_type: UnitType) {
    let column = Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), ..default() };
    parent.spawn(column).with_children(|col| {
        let single = UnitProductionButton { building, unit_type, count: 1 };
        spawn_production_button(col, single, format!("{}\n{}", unit_type.display_name(), cost_label(unit_type, 1)), 46.0);
        let batch = UnitProductionButton { building, unit_type, count: BATCH_SIZE };
        spawn_production_button(col, batch, format!("x{BATCH_SIZE} {}", cost_label(unit_type, BATCH_SIZE)), 16.0);
    });
}

/// Stands in for a unit the player has yet to discover.
fn spawn_silhouette(parent: &mut ChildBuilder, image: Handle<Image>, hint: String) {
    let card = Node {
        width: Val::Px(80.0),
        min_height: Val::Px(64.0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    parent.spawn((card, BackgroundColor(Color::BLACK))).with_children(|card| {
        card.spawn((
            ImageNode { image, color: Color::srgb(0.25, 0.25, 0.3), ..default() },
            Node { width: Val::Px(34.0), height: Val::Px(34.0), ..default() },
        ));
        card.spawn((
            Text::new(format!("???\n{hint}")),
            TextFont { font_size: 9.0, ..default() },
            TextColor(Color::srgb(0.6, 0.6, 0.6)),
            TextLayout::new_with_justify(JustifyText::Center),
        ));
    });
}

fn silhouette(team: Team) -> String {
    let icon = match team {
        Team::Ants => "delapouite/ant",
        Team::Bees => "lorc/bee",
        Team::Flies => "delapouite/fly",
        Team::Dragonflies => "lorc/dragonfly",
        Team::Mantises => "delapouite/praying-mantis",
        Team::Scorpions => "lorc/scorpion",
        Team::Spiders => "carl-olsen/spider-alt",
        Team::Centipedes => "lorc/centipede",
    };
    format!("icons_2/ffffff/000000/1x1/{icon}.png")
}

/// Price of `count` units, such as `74N 37C` (nectar and chitin).
fn cost_label(unit_type: UnitType, count: usize) -> String {
    let nectar = unit_type.build_cost_nectar() * count as f32;
    let chitin = unit_type.build_cost_chitin() * count as f32;
    if chitin > 0.0 { format!("{nectar:.0}N {chitin:.0}C") } else { format!("{nectar:.0}N") }
}

fn spawn_production_button(parent: &mut ChildBuilder, button: impl Component, label: String, height: f32) {
    parent
        .spawn((
            button,
            Button,
            Node {
                width: Val::Px(80.0),
                height: Val::Px(height),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.2, 0.2, 0.2, 0.9)),
            BorderColor(Color::srgb(0.4, 0.4, 0.4)),
        ))
        .with_children(|btn| {
            btn.spawn((Text::new(label), TextFont { font_size: 9.0, ..default() }, TextColor(Color::WHITE), TextLayout::new_with_justify(JustifyText::Center)));
        });
}

// ─── Update systems ───────────────────────────────────────────────────────────

fn handle_build_buttons(
    btn_q: BuildButtons,
    mut placement_events: EventWriter<StartPlacementEvent>,
) {
    for (interaction, btn) in btn_q.query.iter() {
        if *interaction == Interaction::Pressed {
            placement_events.send(StartPlacementEvent { building_type: btn.building_type.clone() });
        }
    }
}

/// Rebuilds unit buttons whenever any building's selection state, a team, the selected building's garrison
/// or progress towards a checkpoint changes, or a building is finished.
fn update_units_section(
    mut commands: Commands,
    section: ActionPanelSections,
    (changed, garrisons, mut completed): (ChangedSelectionBuildings, ChangedGarrisons, EventReader<ConstructionCompletedEvent>),
    all_buildings: AllBuildings,
    (teams, progress, asset_server): (Res<PlayerTeams>, Res<Progress>, Res<AssetServer>),
) {
    let is_garrison_changed = garrisons.query.iter().any(|selectable| selectable.is_selected);
    let is_any_completed = completed.read().count() > 0;
    if changed.query.is_empty() && !teams.is_changed() && !progress.is_changed() && !is_garrison_changed && !is_any_completed { return; }
    let Ok(section_entity) = section.query.get_single() else { return };
    commands.entity(section_entity).despawn_descendants();
    let Some((building_entity, building, garrison, _)) = all_buildings.query.iter().find(|(_, building, _, sel)| sel.is_selected && building.is_complete) else {
        return;
    };
    let Some(team) = teams.0.get(&building.player_id) else { return };
    commands.entity(section_entity).with_children(|parent| {
        for unit_type in team.units().iter().copied().filter(|unit| unit.required_building() == building.building_type) {
            let hints: Vec<String> = progress.missing(building.player_id, unit_type).map(|missing| progress.hint(building.player_id, missing)).collect();
            if hints.is_empty() {
                spawn_unit_button(parent, building_entity, unit_type);
            } else {
                spawn_silhouette(parent, asset_server.load(silhouette(*team)), hints.join("\n"));
            }
        }
        if !garrison.0.is_empty() {
            let label = format!("Release\n{}/{}", garrison.0.len(), Garrison::CAPACITY);
            spawn_production_button(parent, ReleaseButton(building_entity), label, 46.0);
        }
    });
}

fn handle_unit_buttons(
    btn_q: UnitButtons,
    mut queue_events: EventWriter<QueueProductionEvent>,
) {
    for (interaction, btn) in btn_q.query.iter() {
        if *interaction == Interaction::Pressed {
            let event = QueueProductionEvent { building: btn.building, unit_type: btn.unit_type };
            queue_events.send_batch(std::iter::repeat_n(event, btn.count));
        }
    }
}

fn handle_release_button(buttons: ReleaseButtons, mut releases: EventWriter<ReleaseGarrisonEvent>) {
    for (interaction, button) in &buttons.query {
        if *interaction == Interaction::Pressed {
            releases.send(ReleaseGarrisonEvent { building: button.0 });
        }
    }
}

/// Replaces the selection with every idle worker of the user, or leaves it alone if there are none.
fn handle_idle_workers_button(
    buttons: IdleWorkerButtons,
    workers: LivingWorkers,
    mut cleared: EventWriter<SelectionClearedEvent>,
    mut changed: EventWriter<SelectionChangedEvent>,
) {
    if !buttons.query.iter().any(|interaction| *interaction == Interaction::Pressed) { return }
    let mut idle = workers.query.iter()
        .filter(|(_, unit, state)| unit.player_id == USER_ID && **state == UnitState::Idle)
        .peekable();
    if idle.peek().is_none() { return }
    cleared.send(SelectionClearedEvent);
    changed.send_batch(idle.map(|(entity, ..)| SelectionChangedEvent { entity, is_selected: true }));
}

/// Text showing the selected building's production queue.
#[derive(SystemParam)]
struct QueueDisplays<'w, 's> {
    query: Query<'w, 's, &'static mut Text, With<QueueDisplay>>,
}

fn update_queue_display(
    mut display_q: QueueDisplays,
    buildings: SelectedBuildingQueue,
) {
    let Ok(mut text) = display_q.query.get_single_mut() else { return };
    let selected = buildings.query.iter().find(|(_, sel, _)| sel.is_selected);
    **text = match selected {
        Some((building, ..)) if !building.is_complete => {
            format!("Under construction ({:.0}%): right-click it with workers to build", building.progress * 100.0)
        }
        Some((.., queue)) => format_queue(queue),
        None => String::new(),
    };
}

fn format_queue(queue: &ProductionQueue) -> String {
    let Some(current) = queue.queued.first() else {
        return "Queue: empty".to_string();
    };
    let pct = (queue.progress / current.build_time() * 100.0) as u32;
    let waiting = queue.queued.len().saturating_sub(1);
    if waiting > 0 {
        format!("Producing: {} ({}%)  +{} waiting", current.display_name(), pct, waiting)
    } else {
        format!("Producing: {} ({}%)", current.display_name(), pct)
    }
}
