//! The single app-wide camera: pan/orbit/zoom, follows the selected body.

use crate::app::AppState;
use crate::scene::{BodyMarker, Selected};
use bevy::prelude::*;
use bevy_panorbit_camera::{PanOrbitCamera, PanOrbitCameraPlugin, PanOrbitCameraSystemSet};

/// Marks the one camera that lives for the whole app (egui draws on it too).
#[derive(Component)]
pub struct MainCamera;

/// Distance the camera starts at when a mode opens, in world units.
pub const OVERVIEW_RADIUS: f32 = 900.0;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PanOrbitCameraPlugin)
            .init_resource::<AppliedOrigin>()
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
                (shift_camera_with_origin, follow_selected)
                    .chain()
                    .before(PanOrbitCameraSystemSet)
                    .before(TransformSystems::Propagate),
            );
    }
}

fn spawn_main_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 1.0e-5,
            far: 200_000.0,
            ..default()
        }),
        Transform::from_xyz(0.0, 400.0, 800.0).looking_at(Vec3::ZERO, Vec3::Y),
        // HDR + bloom: the Sun glows.
        bevy::post_process::bloom::Bloom {
            intensity: 0.3,
            // Only colours brighter than white glow: the Sun, not sunlit planets.
            prefilter: bevy::post_process::bloom::BloomPrefilter {
                threshold: 1.0,
                threshold_softness: 0.3,
            },
            ..bevy::post_process::bloom::Bloom::NATURAL
        },
        PanOrbitCamera {
            radius: Some(OVERVIEW_RADIUS),
            pitch: Some(0.45),
            yaw: Some(0.0),
            zoom_lower_limit: 2.0e-5,
            zoom_upper_limit: Some(20_000.0),
            zoom_sensitivity: 1.5,
            ..default()
        },
    ));
}

/// The origin the camera was last shifted for (reset together with the view).
#[derive(Resource, Default)]
pub struct AppliedOrigin(bevy::math::DVec3);

/// How far the camera sits from a followed thing that is not a body, per size mode.
#[derive(Component, Debug, Clone, Copy)]
pub struct CameraFrame {
    pub enlarged: f32,
    pub true_size: f32,
}

fn reset_view(
    mut selected: ResMut<Selected>,
    mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>,
    mut origin: ResMut<crate::scale::WorldOrigin>,
    mut applied: ResMut<AppliedOrigin>,
) {
    selected.0 = None;
    // Start every mode centred on the Sun, not on whatever was followed last time.
    origin.0 = bevy::math::DVec3::ZERO;
    applied.0 = bevy::math::DVec3::ZERO;
    cam.target_focus = Vec3::ZERO;
    cam.target_radius = OVERVIEW_RADIUS;
    cam.target_pitch = 0.45;
}

/// When the drawn origin moves, move the camera's focus with it, so the view stays put.
fn shift_camera_with_origin(
    origin: Res<crate::scale::WorldOrigin>,
    mut last: ResMut<AppliedOrigin>,
    mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>,
) {
    let delta = (origin.0 - last.0).as_vec3();
    last.0 = origin.0;
    if delta != Vec3::ZERO {
        cam.focus -= delta;
        cam.target_focus -= delta;
        cam.force_update = true;
    }
}

/// Whether the gliding camera is close enough to lock onto the body: within its frame, or
/// so close relative to the current view that snapping is invisible (a small body moving
/// fast can keep the smoothed focus from ever getting within its own tiny frame).
pub fn should_lock(focus_distance: f32, frame: f32, cam_radius: f32) -> bool {
    focus_distance < frame || focus_distance < cam_radius * 0.02
}

/// Keep the camera focused on the selected body; zoom in when the selection changes.
/// Glides to the body first, then locks on so fast-moving planets don't trail.
fn follow_selected(
    mut selected: ResMut<Selected>,
    bodies: Query<(&Transform, Option<&BodyMarker>, Option<&CameraFrame>)>,
    mut cam: Single<&mut PanOrbitCamera, With<MainCamera>>,
    mut last: Local<Option<Entity>>,
    mut locked: Local<bool>,
    mode: Res<crate::scale::SizeMode>,
) {
    let Some(entity) = selected.0 else {
        *last = None;
        return;
    };
    // The camera overwrites its targets when it initialises; wait for that.
    if !cam.initialized {
        return;
    }
    let frame = match bodies.get(entity) {
        Ok((_, _, Some(f))) => match *mode {
            crate::scale::SizeMode::Enlarged => f.enlarged,
            crate::scale::SizeMode::True => f.true_size,
        },
        Ok((_, Some(body), None)) => {
            let is_sun = body.builtin && body.name == "Sun";
            // Size from the mode directly: the body's own radius may update later this frame.
            crate::scale::display_radius(body.radius_km, is_sun, *mode) * 8.0
        }
        _ => {
            selected.0 = None;
            return;
        }
    };
    let pos = bodies
        .get(entity)
        .map(|(t, _, _)| t.translation)
        .unwrap_or_default();
    if *last != Some(entity) {
        *last = Some(entity);
        *locked = false;
        cam.target_radius = frame;
    } else if mode.is_changed() {
        cam.target_radius = frame;
    }
    // Glide until close, then lock on so fast-moving bodies don't trail.
    if !*locked
        && should_lock(
            cam.focus.distance(pos),
            frame,
            cam.radius.unwrap_or(f32::MAX),
        )
    {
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
    typing: Res<crate::app::TextInputFocused>,
) {
    if typing.0 {
        return;
    }
    for (key, name) in KEY_BODIES {
        if keys.just_pressed(key) {
            selected.0 = bodies
                .iter()
                .find(|(_, b)| b.builtin && b.name == name)
                .map(|(e, _)| e);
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

#[cfg(test)]
mod tests {

    #[test]
    fn reentering_a_mode_starts_at_the_sun_not_the_old_selection() {
        use crate::scale::WorldOrigin;
        use bevy::ecs::system::RunSystemOnce;
        use bevy::math::DVec3;
        let mut app = App::new();
        app.init_resource::<WorldOrigin>()
            .init_resource::<AppliedOrigin>()
            .init_resource::<Selected>()
            .add_systems(Update, shift_camera_with_origin);
        app.world_mut()
            .spawn((MainCamera, PanOrbitCamera::default()));
        // Left the mode while following Neptune: the origin is still out there.
        let neptune = DVec3::new(3000.0, 0.0, -200.0);
        app.world_mut().resource_mut::<WorldOrigin>().0 = neptune;
        app.update();
        // Enter a mode again: the view resets, nothing is selected.
        app.world_mut().run_system_once(reset_view).unwrap();
        app.update();
        let mut q = app.world_mut().query::<&PanOrbitCamera>();
        let cam = q.single(app.world()).unwrap();
        assert_eq!(cam.target_focus, Vec3::ZERO, "overview centred on the Sun");
        assert_eq!(app.world().resource::<WorldOrigin>().0, DVec3::ZERO);
    }

    #[test]
    fn camera_has_bloom() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.world_mut().run_system_once(spawn_main_camera).unwrap();
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, (With<MainCamera>, With<bevy::post_process::bloom::Bloom>)>();
        assert_eq!(q.iter(app.world()).count(), 1);
        let mut b = app.world_mut().query::<&bevy::post_process::bloom::Bloom>();
        let bloom = b.single(app.world()).unwrap();
        assert!(
            bloom.prefilter.threshold >= 1.0,
            "only HDR-bright things (the Sun) should glow"
        );
    }

    #[test]
    fn camera_moves_with_the_origin() {
        use crate::scale::WorldOrigin;
        use bevy::math::DVec3;
        let mut app = App::new();
        app.init_resource::<WorldOrigin>()
            .init_resource::<AppliedOrigin>()
            .add_systems(Update, shift_camera_with_origin);
        let cam = app
            .world_mut()
            .spawn((
                MainCamera,
                PanOrbitCamera {
                    focus: Vec3::new(10.0, 0.0, 5.0),
                    target_focus: Vec3::new(12.0, 0.0, 5.0),
                    ..default()
                },
            ))
            .id();
        app.update();
        app.world_mut().resource_mut::<WorldOrigin>().0 = DVec3::new(100.0, 0.0, -50.0);
        app.update();
        let c = app.world().get::<PanOrbitCamera>(cam).unwrap();
        assert_eq!(
            c.focus,
            Vec3::new(-90.0, 0.0, 55.0),
            "same spot, new coordinates"
        );
        assert_eq!(c.target_focus, Vec3::new(-88.0, 0.0, 55.0));
    }

    #[test]
    fn locks_on_a_small_moving_body_while_zooming_in() {
        // Real-size Earth at 1 day/s: frame 0.034, the smoothed focus trails by about 0.063.
        let (frame, lag) = (0.034, 0.063);
        // The camera zooms from 900 down to the frame (0.034), so it passes 4.0 on the way.
        assert!(
            should_lock(lag, frame, 4.0),
            "zoomed in: the lag is negligible, lock on"
        );
    }

    #[test]
    fn far_away_target_does_not_lock() {
        assert!(!should_lock(100.0, 16.0, 900.0));
        assert!(
            should_lock(10.0, 16.0, 900.0),
            "within the frame locks as before"
        );
    }

    use super::*;
    use crate::app::TextInputFocused;

    #[test]
    fn number_key_picks_the_real_planet_not_a_namesake() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Selected>()
            .init_resource::<TextInputFocused>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, select_by_key);
        let fake = BodyMarker {
            name: "Earth".into(),
            radius: 1.0,
            radius_km: 6378.0,
            builtin: false,
        };
        app.world_mut().spawn(fake);
        let real = app
            .world_mut()
            .spawn(BodyMarker {
                name: "Earth".into(),
                radius: 2.0,
                radius_km: 6378.0,
                builtin: true,
            })
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit3);
        app.update();
        assert_eq!(app.world().resource::<Selected>().0, Some(real));
    }
}
