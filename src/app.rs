//! Top-level app: states, plugin wiring.

use bevy::prelude::*;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Menu,
    Explorer,
    Sandbox,
}

/// Registers `AppState` and the Esc-to-menu shortcut.
pub struct AppStatePlugin;

impl Plugin for AppStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .add_systems(Update, escape_to_menu.run_if(not(in_state(AppState::Menu))));
    }
}

fn escape_to_menu(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Menu);
    }
}

/// The full windowed application.
pub fn build_app() -> App {
    let mut app = App::new();
    app.insert_resource(ClearColor(Color::BLACK))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Solar System Simulator".into(),
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(bevy_egui::EguiPlugin::default())
        .add_plugins((AppStatePlugin, crate::menu::MenuPlugin))
        .add_systems(Startup, spawn_main_camera);
    app
}

/// Marks the one camera that lives for the whole app (egui draws on it too).
#[derive(Component)]
pub struct MainCamera;

fn spawn_main_camera(mut commands: Commands) {
    commands.spawn((MainCamera, Camera3d::default(), Transform::from_xyz(0.0, 300.0, 600.0).looking_at(Vec3::ZERO, Vec3::Y)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AppStatePlugin));
        app.init_resource::<ButtonInput<KeyCode>>();
        app.update();
        app
    }

    fn state(app: &App) -> AppState {
        *app.world().resource::<State<AppState>>().get()
    }

    #[test]
    fn menu_to_explorer_transition() {
        let mut app = test_app();
        assert_eq!(state(&app), AppState::Menu);
        app.world_mut().resource_mut::<NextState<AppState>>().set(AppState::Explorer);
        app.update();
        app.update();
        assert_eq!(state(&app), AppState::Explorer);
    }

    #[test]
    fn escape_returns_to_menu() {
        let mut app = test_app();
        app.world_mut().resource_mut::<NextState<AppState>>().set(AppState::Sandbox);
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        app.update();
        app.update();
        assert_eq!(state(&app), AppState::Menu);
    }
}
