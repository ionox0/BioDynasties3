//! Banner shown when the game is won or lost.

use bevy::prelude::*;
use crate::rts::victory::GameOverEvent;

pub struct GameOverPlugin;

impl Plugin for GameOverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, show_game_over);
    }
}

fn show_game_over(mut commands: Commands, mut events: EventReader<GameOverEvent>) {
    let Some(outcome) = events.read().last() else { return };
    let (title, color) = match outcome {
        GameOverEvent::Victory => ("Victory", Color::srgb(0.5, 0.9, 0.4)),
        GameOverEvent::Defeat => ("Defeat", Color::srgb(0.9, 0.3, 0.25)),
    };
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            ZIndex(1000),
        ))
        .with_child((Text::new(title), TextFont { font_size: 96.0, ..default() }, TextColor(color)));
}
