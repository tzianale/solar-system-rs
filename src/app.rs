//! Top-level app: states, plugin wiring.

use bevy::prelude::*;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Menu,
    Explorer,
    Sandbox,
}

/// True while a text field has keyboard focus, so shortcuts stay out of the way.
#[derive(Resource, Default, Debug)]
pub struct TextInputFocused(pub bool);

/// Registers `AppState` and the Esc-to-menu shortcut.
pub struct AppStatePlugin;

impl Plugin for AppStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .init_resource::<TextInputFocused>()
            .add_systems(Update, escape_to_menu.run_if(not(in_state(AppState::Menu))));
    }
}

fn escape_to_menu(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<TextInputFocused>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) && !typing.0 {
        next.set(AppState::Menu);
    }
}

fn track_text_focus(
    egui: Res<bevy_egui::input::EguiWantsInput>,
    mut typing: ResMut<TextInputFocused>,
) {
    typing.0 = egui.wants_any_keyboard_input();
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
        .add_plugins(crate::bundle::BundledAssetsPlugin)
        .add_plugins(bevy_egui::EguiPlugin::default())
        .add_systems(
            PreUpdate,
            track_text_focus.after(bevy_egui::EguiPreUpdateSet::ProcessInput),
        )
        .add_plugins((
            AppStatePlugin,
            crate::menu::MenuPlugin,
            crate::camera::CameraPlugin,
            crate::scene::ScenePlugin,
            crate::earth::EarthPlugin,
            crate::atmosphere::AtmospherePlugin,
            crate::belt::BeltPlugin,
            crate::labels::LabelsPlugin,
            crate::explorer::ExplorerPlugin,
            crate::sandbox::SandboxPlugin,
            crate::ui::InfoPanelPlugin,
        ));
    app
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
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Explorer);
        app.update();
        app.update();
        assert_eq!(state(&app), AppState::Explorer);
    }

    #[test]
    fn escape_ignored_while_typing() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Sandbox);
        app.update();
        app.world_mut().resource_mut::<TextInputFocused>().0 = true;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.update();
        assert_eq!(state(&app), AppState::Sandbox);
    }

    #[test]
    fn escape_returns_to_menu() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Sandbox);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.update();
        assert_eq!(state(&app), AppState::Menu);
    }
}
