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
            .add_systems(PostUpdate, follow_selected.before(TransformSystems::Propagate));
    }
}

fn spawn_main_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { near: 0.05, far: 200_000.0, ..default() }),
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

fn reset_view(mut selected: ResMut<Selected>, mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>) {
    selected.0 = None;
    cam.target_focus = Vec3::ZERO;
    cam.target_radius = OVERVIEW_RADIUS;
    cam.target_pitch = 0.45;
}

/// Keep the camera focused on the selected body; zoom in when the selection changes.
fn follow_selected(
    mut selected: ResMut<Selected>,
    bodies: Query<(&Transform, &BodyMarker)>,
    mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>,
    mut last: Local<Option<Entity>>,
) {
    let Some(entity) = selected.0 else {
        *last = None;
        return;
    };
    let Ok((transform, body)) = bodies.get(entity) else {
        selected.0 = None;
        return;
    };
    cam.target_focus = transform.translation;
    if *last != Some(entity) {
        cam.target_radius = body.radius * 8.0;
        *last = Some(entity);
    }
}
