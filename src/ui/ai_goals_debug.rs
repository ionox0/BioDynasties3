use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::ai::goals::types::{GoalQueueSnapshot, UnifiedGoal};
use crate::ui::resource_display::AIResourceDisplayPanel;

#[derive(Component)]
struct GoalsDebugPanel;

#[derive(Component)]
struct GoalsDebugText;

pub struct AIGoalsDebugPlugin;

impl Plugin for AIGoalsDebugPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_goals_debug_panel)
            .add_systems(Update, (update_goals_debug, toggle_ai_panels));
    }
}

fn setup_goals_debug_panel(mut commands: Commands) {
    commands
        .spawn((
            GoalsDebugPanel,
            Interaction::default(), // Keeps clicks from reaching the world.
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(170.0),
                right: Val::Px(8.0),
                padding: UiRect::all(Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                max_width: Val::Px(340.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.05, 0.85)),
            Visibility::Hidden,
            ZIndex(900),
        ))
        .with_children(|p| {
            p.spawn((
                GoalsDebugText,
                Text::new("AI Goals\n(waiting...)"),
                TextFont {
                    font_size: 11.0,
                    ..default()
                },
                TextColor(Color::srgb(0.7, 0.9, 0.6)),
            ));
        });
}

type IsAiPanel = Or<(With<GoalsDebugPanel>, With<AIResourceDisplayPanel>)>;

/// The AI goals and AI resource panels.
#[derive(SystemParam)]
struct AiPanels<'w, 's> {
    query: Query<'w, 's, &'static mut Visibility, IsAiPanel>,
}

/// I: shows or hides the AI panels.
fn toggle_ai_panels(keys: Res<ButtonInput<KeyCode>>, mut panels: AiPanels) {
    if !keys.just_pressed(KeyCode::KeyI) {
        return;
    }
    for mut visibility in &mut panels.query {
        visibility.toggle_visible_hidden();
    }
}

/// The AI goals debug overlay text.
#[derive(SystemParam)]
struct GoalsDebugTexts<'w, 's> {
    query: Query<'w, 's, &'static mut Text, With<GoalsDebugText>>,
}

fn update_goals_debug(
    snapshot: Res<GoalQueueSnapshot>,
    mut text_q: GoalsDebugTexts,
) {
    if !snapshot.is_changed() {
        return;
    }
    let Ok(mut text) = text_q.query.get_single_mut() else {
        return;
    };
    if snapshot.0.is_empty() {
        **text = "AI Goals\n(empty)".to_string();
    } else {
        let lines: String = snapshot
            .0
            .iter()
            .map(|goal| format!("{}\n", format_goal(goal)))
            .collect();
        **text = format!(
            "AI Goals ({})\n{}",
            snapshot.0.len(),
            lines.trim_end()
        );
    }
}

fn format_goal(goal: &UnifiedGoal) -> String {
    match goal {
        UnifiedGoal::AssignWorkerToResource { resource_type, .. } => {
            format!("Gather({resource_type:?})")
        }
        UnifiedGoal::BuildUnit {
            unit_type,
            player_id,
            ..
        } => format!("BuildUnit({unit_type:?}) p{player_id}"),
        UnifiedGoal::AttackTarget { .. } => "Attack".to_string(),
        UnifiedGoal::Explore { .. } => "Explore".to_string(),
        UnifiedGoal::TakeCover { .. } => "Hide".to_string(),
        UnifiedGoal::LeaveCover { .. } => "Come out".to_string(),
        UnifiedGoal::BuildBuilding {
            building_type,
            player_id,
            ..
        } => format!("Build({building_type:?}) p{player_id}"),
    }
}
