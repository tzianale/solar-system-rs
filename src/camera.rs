//! The single app-wide camera: pan/orbit/zoom, follows the selected body.

use crate::app::AppState;
use crate::scene::{BodyMarker, Selected};
use bevy::prelude::*;
use bevy_panorbit_camera::{PanOrbitCamera, PanOrbitCameraPlugin};

/// Marks the one camera that lives for the whole app (egui draws on it too).
#[derive(Component)]
pub struct MainCamera;

/// Distance the camera starts at when a mode opens, in world units.
pub const OVERVIEW_RADIUS: f32 = 900.0;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PanOrbitCameraPlugin)
            .add_systems(Startup, spawn_main_camera)
            .add_systems(OnEnter(AppState::Menu), reset_view)
            .add_systems(OnEnter(AppState::Explorer), reset_view)
            .add_systems(OnEnter(AppState::Sandbox), reset_view)
            .add_systems(
                Update,
                (select_by_key, apply_start_focus).run_if(not(in_state(AppState::Menu))),
            )
            .add_systems(
                PostUpdate,
                follow_selected.before(TransformSystems::Propagate),
            );
    }
}

fn spawn_main_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 0.05,
            far: 200_000.0,
            ..default()
        }),
        Transform::from_xyz(0.0, 400.0, 800.0).looking_at(Vec3::ZERO, Vec3::Y),
        PanOrbitCamera {
            radius: Some(OVERVIEW_RADIUS),
            pitch: Some(0.45),
            yaw: Some(0.0),
            zoom_lower_limit: 0.5,
            zoom_upper_limit: Some(20_000.0),
            zoom_sensitivity: 1.5,
            ..default()
        },
    ));
}

fn reset_view(
    mut selected: ResMut<Selected>,
    mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>,
) {
    selected.0 = None;
    cam.target_focus = Vec3::ZERO;
    cam.target_radius = OVERVIEW_RADIUS;
    cam.target_pitch = 0.45;
}

/// Keep the camera focused on the selected body; zoom in when the selection changes.
/// Glides to the body first, then locks on so fast-moving planets don't trail.
fn follow_selected(
    mut selected: ResMut<Selected>,
    bodies: Query<(&Transform, &BodyMarker)>,
    mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>,
    mut last: Local<Option<Entity>>,
    mut locked: Local<bool>,
) {
    let Some(entity) = selected.0 else {
        *last = None;
        return;
    };
    // The camera overwrites its targets when it initialises; wait for that.
    if !cam.initialized {
        return;
    }
    let Ok((transform, body)) = bodies.get(entity) else {
        selected.0 = None;
        return;
    };
    let pos = transform.translation;
    if *last != Some(entity) {
        cam.target_radius = body.radius * 8.0;
        *last = Some(entity);
        *locked = false;
    }
    if !*locked && cam.focus.distance(pos) < body.radius {
        *locked = true;
    }
    cam.target_focus = pos;
    if *locked {
        cam.focus = pos;
        cam.force_update = true;
    }
}

/// Number keys 0..9 select Sun, Mercury, ..., Pluto.
const KEY_BODIES: [(KeyCode, &str); 10] = [
    (KeyCode::Digit0, "Sun"),
    (KeyCode::Digit1, "Mercury"),
    (KeyCode::Digit2, "Venus"),
    (KeyCode::Digit3, "Earth"),
    (KeyCode::Digit4, "Mars"),
    (KeyCode::Digit5, "Jupiter"),
    (KeyCode::Digit6, "Saturn"),
    (KeyCode::Digit7, "Uranus"),
    (KeyCode::Digit8, "Neptune"),
    (KeyCode::Digit9, "Pluto"),
];

fn select_by_key(
    keys: Res<ButtonInput<KeyCode>>,
    bodies: Query<(Entity, &BodyMarker)>,
    mut selected: ResMut<Selected>,
    mut egui: bevy_egui::EguiContexts,
) {
    if egui
        .ctx_mut()
        .is_ok_and(|ctx| ctx.egui_wants_keyboard_input())
    {
        return;
    }
    for (key, name) in KEY_BODIES {
        if keys.just_pressed(key) {
            selected.0 = bodies.iter().find(|(_, b)| b.name == name).map(|(e, _)| e);
        }
    }
    if keys.just_pressed(KeyCode::Backspace) {
        selected.0 = None;
    }
}

/// Body to select as soon as it exists (from the `--focus NAME` flag).
#[derive(Resource)]
pub struct StartFocus(pub String);

fn apply_start_focus(
    mut commands: Commands,
    focus: Option<Res<StartFocus>>,
    bodies: Query<(Entity, &BodyMarker)>,
    mut selected: ResMut<Selected>,
) {
    let Some(focus) = focus else { return };
    if let Some((e, _)) = bodies
        .iter()
        .find(|(_, b)| b.name.eq_ignore_ascii_case(&focus.0))
    {
        info!("start focus: {}", focus.0);
        selected.0 = Some(e);
        commands.remove_resource::<StartFocus>();
    }
}
