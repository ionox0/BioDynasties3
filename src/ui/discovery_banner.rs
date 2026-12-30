//! Banner shown for a few seconds when the user discovers a unit.

use bevy::prelude::*;
use crate::ai::USER_ID;
use crate::core::checkpoints::Progress;
use crate::core::resources::PlayerTeams;
use crate::rts::discovery::CheckpointReachedEvent;

const BANNER_SECONDS: f32 = 5.0;

pub struct DiscoveryBannerPlugin;

impl Plugin for DiscoveryBannerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (show_discoveries, hide_old_banners));
    }
}

// Owned by: DiscoveryBannerPlugin (hide_old_banners)
#[derive(Component)]
struct DiscoveryBanner(Timer);

fn show_discoveries(
    mut commands: Commands,
    mut events: EventReader<CheckpointReachedEvent>,
    progress: Res<Progress>,
    teams: Res<PlayerTeams>,
) {
    let Some(team) = teams.0.get(&USER_ID) else { return };
    for event in events.read().filter(|event| event.player_id == USER_ID) {
        let discovered = team.units().iter()
            .filter(|unit| unit.checkpoints().contains(&event.checkpoint) && progress.is_discovered(USER_ID, **unit));
        for unit in discovered {
            spawn_banner(&mut commands, unit.display_name());
        }
    }
}

fn spawn_banner(commands: &mut Commands, unit_name: &str) {
    commands
        .spawn((
            DiscoveryBanner(Timer::from_seconds(BANNER_SECONDS, TimerMode::Once)),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(20.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            ZIndex(850),
        ))
        .with_child((
            Text::new(format!("New unit discovered: {unit_name}")),
            TextFont { font_size: 32.0, ..default() },
            TextColor(Color::srgb(1.0, 0.75, 0.25)),
        ));
}

/// Uses real time so banners last as long at any game speed.
fn hide_old_banners(mut commands: Commands, mut banners: Query<(Entity, &mut DiscoveryBanner)>, time: Res<Time<Real>>) {
    for (entity, mut banner) in &mut banners {
        if banner.0.tick(time.delta()).finished() {
            commands.entity(entity).despawn_recursive();
        }
    }
}
