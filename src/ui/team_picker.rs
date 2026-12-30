//! Debug team picker: press G to toggle; click a team to give it to that player.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::core::components::Team;
use crate::core::resources::PlayerTeams;
use crate::rts::teams::TeamSelectedEvent;

const SELECTED_COLOR: Color = Color::srgb(0.2, 0.45, 0.25);
const UNSELECTED_COLOR: Color = Color::srgb(0.2, 0.2, 0.2);

#[derive(Component)]
struct TeamPickerPanel;

#[derive(Component)]
struct TeamButton {
    player_id: u8,
    team: Team,
}

/// Team buttons whose interaction changed this frame.
#[derive(SystemParam)]
struct ChangedTeamButtons<'w, 's> {
    query: Query<'w, 's, (&'static Interaction, &'static TeamButton), Changed<Interaction>>,
}

/// The picker root panel's visibility.
#[derive(SystemParam)]
struct TeamPickerVisibility<'w, 's> {
    query: Query<'w, 's, &'static mut Visibility, With<TeamPickerPanel>>,
}

pub struct TeamPickerPlugin;

impl Plugin for TeamPickerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_team_picker)
            .add_systems(Update, (toggle_team_picker, send_team_selection, highlight_selected_teams.run_if(resource_changed::<PlayerTeams>)));
    }
}

fn setup_team_picker(mut commands: Commands, teams: Res<PlayerTeams>) {
    commands
        .spawn((
            TeamPickerPanel,
            Interaction::default(), // Keeps clicks from reaching the world.
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(130.0),
                right: Val::Px(8.0),
                width: Val::Px(234.0),
                padding: UiRect::all(Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.05, 0.05, 0.05)),
            Visibility::Hidden,
            ZIndex(950),
        ))
        .with_children(|panel| {
            for &player_id in teams.0.keys() {
                let label = if player_id == 1 { "Player".to_string() } else { format!("AI Player {player_id}") };
                panel.spawn((Text::new(label), TextFont { font_size: 12.0, ..default() }));
                panel
                    .spawn(Node { flex_wrap: FlexWrap::Wrap, row_gap: Val::Px(2.0), column_gap: Val::Px(2.0), ..default() })
                    .with_children(|row| spawn_team_buttons(row, player_id));
            }
        });
}

fn spawn_team_buttons(row: &mut ChildBuilder, player_id: u8) {
    for &team in Team::ALL {
        row.spawn((
            Button,
            TeamButton { player_id, team },
            Node { width: Val::Px(70.0), height: Val::Px(20.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(UNSELECTED_COLOR),
        ))
        .with_child((Text::new(format!("{team:?}")), TextFont { font_size: 10.0, ..default() }));
    }
}

fn toggle_team_picker(keys: Res<ButtonInput<KeyCode>>, mut panels: TeamPickerVisibility) {
    if !keys.just_pressed(KeyCode::KeyG) {
        return;
    }
    for mut visibility in &mut panels.query {
        visibility.toggle_visible_hidden();
    }
}

fn send_team_selection(buttons: ChangedTeamButtons, mut events: EventWriter<TeamSelectedEvent>) {
    for (interaction, button) in &buttons.query {
        if *interaction == Interaction::Pressed {
            events.send(TeamSelectedEvent { player_id: button.player_id, team: button.team });
        }
    }
}

fn highlight_selected_teams(teams: Res<PlayerTeams>, mut buttons: Query<(&TeamButton, &mut BackgroundColor)>) {
    for (button, mut color) in &mut buttons {
        let is_selected = teams.0.get(&button.player_id) == Some(&button.team);
        *color = BackgroundColor(if is_selected { SELECTED_COLOR } else { UNSELECTED_COLOR });
    }
}
