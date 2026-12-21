//! Flying the spaceship in Sandbox: its model, the controls, the readout and the path
//! it will coast along. The physics lives in `ship` and `sandbox`.

use crate::app::{AppState, TextInputFocused};
use crate::camera::{CameraFrame, MainCamera};
use crate::explorer::SimClock;
use crate::physics::DVec3;
use crate::physics::nbody::AU_M;
use crate::sandbox::{Prediction, SandboxWorld, predict_path, to_world};
use crate::scale::{
    AU_KM, AU_TO_WORLD, SizeMode, WorldOrigin, display_radius, moon_display_offset,
};
use crate::scene::{BodyMarker, Selected};
use crate::ship::{
    ENGINES, Hold, Ship, dominant_body, heaviest, hold_direction, launch, orbit_about, turn_towards,
};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

/// The ship's model (one entity while a ship exists).
#[derive(Component)]
pub struct ShipModel;

/// The engine plume, shown while the engine burns.
#[derive(Component)]
pub struct Flame;

/// Flight state outside the physics.
#[derive(Resource, Default)]
pub struct Flight {
    /// Index into `ENGINES` for the next launch.
    pub engine: usize,
    pub prediction: Option<Prediction>,
    /// Seconds until the predicted path is recomputed.
    refresh_in: f32,
    /// Select (follow) the model as soon as it exists.
    select_on_spawn: bool,
    /// Flying from the cockpit (first person) instead of watching from outside.
    pub cockpit: bool,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipCommand {
    Launch,
    Remove,
}

/// Turn rate for the attitude keys, radians per real second.
pub const TURN_RATE: f64 = 0.8;
/// Throttle change per real second while Shift/Ctrl is held.
pub const THROTTLE_RATE: f64 = 0.5;
/// Time rate set on launch: real time, for flying by hand.
pub const LAUNCH_RATE: f64 = crate::explorer::MIN_RATE;
/// Field of view from the cockpit (wider than the 45° outside view).
pub const COCKPIT_FOV: f32 = 70.0 * std::f32::consts::PI / 180.0;
const OUTSIDE_FOV: f32 = std::f32::consts::FRAC_PI_4;

/// C switches between the cockpit and the outside view.
pub fn toggle_cockpit(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<TextInputFocused>,
    world: Res<SandboxWorld>,
    mut flight: ResMut<Flight>,
) {
    if world.ship.is_none() {
        flight.cockpit = false;
    } else if keys.just_pressed(KeyCode::KeyC) && !typing.0 {
        flight.cockpit = !flight.cockpit;
    }
}

/// In the cockpit, the camera rides the ship and looks along its nose. Runs after the
/// orbit camera so it has the last word on the camera's transform.
pub fn cockpit_camera(
    flight: Res<Flight>,
    world: Res<SandboxWorld>,
    model: Query<&Transform, (With<ShipModel>, Without<MainCamera>)>,
    mut camera: Query<
        (
            &mut Transform,
            &mut bevy_panorbit_camera::PanOrbitCamera,
            &mut Projection,
        ),
        With<MainCamera>,
    >,
    mut was_cockpit: Local<bool>,
) {
    let Ok((mut transform, mut orbit, mut projection)) = camera.single_mut() else {
        return;
    };
    let ship = model
        .single()
        .ok()
        .filter(|_| flight.cockpit && world.ship.is_some());
    let set_fov = |projection: &mut Projection, fov: f32| {
        if let Projection::Perspective(p) = projection
            && p.fov != fov
        {
            p.fov = fov;
        }
    };
    match ship {
        Some(ship) => {
            transform.translation = ship.translation;
            transform.rotation = ship.rotation;
            if orbit.enabled {
                orbit.enabled = false;
            }
            set_fov(&mut projection, COCKPIT_FOV);
            *was_cockpit = true;
        }
        None if *was_cockpit => {
            orbit.enabled = true;
            orbit.force_update = true;
            set_fov(&mut projection, OUTSIDE_FOV);
            *was_cockpit = false;
        }
        None => {}
    }
}

/// Drawn offset (world units) of a point `rel_m` metres from a body, the way moons are
/// drawn around their planet; around the star (`around_star`), true scale.
pub fn drawn_offset(
    rel_m: DVec3,
    radius_km: f64,
    display_radius: f32,
    around_star: bool,
    mode: SizeMode,
) -> Vec3 {
    if around_star {
        return (rel_m / AU_M * AU_TO_WORLD).as_vec3();
    }
    let km = rel_m / 1000.0;
    Vec3::from(moon_display_offset(
        km.to_array(),
        radius_km,
        display_radius,
        mode,
    ))
}

/// The body the ship is near, and whether that is the star itself.
pub fn local_body(world: &SandboxWorld, ship: &Ship) -> Option<(usize, bool)> {
    let star = heaviest(&world.bodies)?;
    let parents: Vec<Option<usize>> = (0..world.bodies.len())
        .map(|i| world.parent_index(i))
        .collect();
    let i = dominant_body(ship.pos, &world.bodies, &parents);
    Some((i, i == star))
}

pub fn handle_ship_commands(
    mut commands: MessageReader<ShipCommand>,
    mut world: ResMut<SandboxWorld>,
    selected: Res<Selected>,
    mut clock: ResMut<SimClock>,
    mut flight: ResMut<Flight>,
) {
    for command in commands.read() {
        match command {
            ShipCommand::Remove => world.ship = None,
            ShipCommand::Launch => {
                let star = heaviest(&world.bodies);
                let from = selected
                    .0
                    .and_then(|e| world.index_of(e))
                    .filter(|&i| Some(i) != star)
                    .or_else(|| world.names.iter().position(|n| n == "Earth"))
                    .filter(|&i| Some(i) != star);
                let Some(i) = from else {
                    world.wreck = Some("Select a planet or moon to launch from".into());
                    continue;
                };
                let engine = ENGINES[flight.engine.min(ENGINES.len() - 1)];
                world.ship = Some(launch(&world.bodies, i, world.radii_km[i], engine));
                world.wreck = None;
                flight.prediction = None;
                flight.refresh_in = 0.0;
                flight.select_on_spawn = true;
                flight.cockpit = true;
                clock.days_per_sec = LAUNCH_RATE;
                clock.paused = false;
                clock.reverse = false;
            }
        }
    }
}

pub fn sync_ship_entity(
    mut commands: Commands,
    world: Res<SandboxWorld>,
    models: Query<Entity, With<ShipModel>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut flight: ResMut<Flight>,
    mut selected: ResMut<Selected>,
) {
    if world.ship.is_none() {
        for e in &models {
            commands.entity(e).despawn();
        }
        flight.prediction = None;
        return;
    }
    if !models.is_empty() {
        if flight.select_on_spawn {
            selected.0 = models.iter().next();
            flight.select_on_spawn = false;
        }
        return;
    }
    // Model about 3 units long, nose along −Z; `place_ship` scales it with the view.
    let along_z = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let hull = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.84, 0.88),
        metallic: 0.6,
        perceptual_roughness: 0.35,
        ..default()
    });
    let trim = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.25, 0.15),
        perceptual_roughness: 0.5,
        ..default()
    });
    let flame = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::new(6.0, 3.2, 1.2, 1.0),
        unlit: true,
        ..default()
    });
    let id = commands
        .spawn((
            ShipModel,
            CameraFrame {
                enlarged: 0.5,
                true_size: 2.0e-4,
            },
            Transform::default(),
            Visibility::default(),
            DespawnOnExit(AppState::Sandbox),
        ))
        .with_children(|ship| {
            ship.spawn((
                Mesh3d(meshes.add(Cylinder::new(0.3, 1.6))),
                MeshMaterial3d(hull.clone()),
                Transform::from_rotation(along_z),
                bevy::light::NotShadowCaster,
                Pickable::IGNORE,
            ));
            ship.spawn((
                Mesh3d(meshes.add(Cone {
                    radius: 0.3,
                    height: 0.9,
                })),
                MeshMaterial3d(trim.clone()),
                Transform::from_xyz(0.0, 0.0, -1.25).with_rotation(along_z),
                bevy::light::NotShadowCaster,
                Pickable::IGNORE,
            ));
            // Fins.
            for angle in [0.0, 120.0, 240.0_f32] {
                let turn = Quat::from_rotation_z(angle.to_radians());
                ship.spawn((
                    Mesh3d(meshes.add(Cuboid::new(0.04, 0.7, 0.5))),
                    MeshMaterial3d(trim.clone()),
                    Transform::from_translation(turn * Vec3::new(0.0, 0.45, 0.55))
                        .with_rotation(turn),
                    bevy::light::NotShadowCaster,
                    Pickable::IGNORE,
                ));
            }
            // Plume: a cone pointing backwards (+Z) from the nozzle.
            ship.spawn((
                Flame,
                Mesh3d(meshes.add(Cone {
                    radius: 0.22,
                    height: 1.2,
                })),
                MeshMaterial3d(flame),
                Transform::from_xyz(0.0, 0.0, 1.4)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                Visibility::Hidden,
                bevy::light::NotShadowCaster,
                Pickable::IGNORE,
            ));
        })
        .id();
    if flight.select_on_spawn {
        selected.0 = Some(id);
        flight.select_on_spawn = false;
    }
}

pub fn steer(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<TextInputFocused>,
    time: Res<Time>,
    clock: Res<SimClock>,
    mut world: ResMut<SandboxWorld>,
) {
    if typing.0 {
        return;
    }
    let local = world
        .ship
        .as_ref()
        .and_then(|s| local_body(&world, s))
        .map(|(i, _)| world.bodies[i]);
    let Some(ship) = world.ship.as_mut() else {
        return;
    };
    let dt = time.delta_secs_f64();
    if keys.just_pressed(KeyCode::KeyZ) {
        ship.throttle = 1.0;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        ship.throttle = 0.0;
    }
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        ship.throttle = (ship.throttle + THROTTLE_RATE * dt).min(1.0);
    }
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        ship.throttle = (ship.throttle - THROTTLE_RATE * dt).max(0.0);
    }
    // Pitch about the ship's right (+X), yaw about its up (+Y), roll about its nose.
    let turn = TURN_RATE * dt;
    let mut spin = DVec3::ZERO;
    for (key, axis) in [
        (KeyCode::KeyW, -DVec3::X),
        (KeyCode::KeyS, DVec3::X),
        (KeyCode::KeyA, DVec3::Y),
        (KeyCode::KeyD, -DVec3::Y),
        (KeyCode::KeyQ, DVec3::Z),
        (KeyCode::KeyE, -DVec3::Z),
    ] {
        if keys.pressed(key) {
            spin += axis;
        }
    }
    if let Some(axis) = spin.try_normalize() {
        ship.orientation =
            (ship.orientation * bevy::math::DQuat::from_axis_angle(axis, turn)).normalize();
        ship.hold = Hold::Free;
    } else if let Some(body) = local {
        let target = hold_direction(ship.hold, ship.pos - body.pos, ship.vel - body.vel);
        if let Some(dir) = target {
            // Fast enough to keep up with the orbit at any time rate.
            let sim_dt = if clock.paused {
                0.0
            } else {
                clock.days_per_sec * 86_400.0 * dt
            };
            turn_towards(ship, dir, (2.0 * dt).max(0.05 * sim_dt));
        }
    }
}

/// The ship model's placement and visibility.
type ModelParts<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Visibility),
    (With<ShipModel>, Without<Flame>),
>;
/// The engine plume's visibility.
type FlameParts<'w, 's> = Query<'w, 's, &'static mut Visibility, (With<Flame>, Without<ShipModel>)>;

pub fn place_ship(
    world: Res<SandboxWorld>,
    mode: Res<SizeMode>,
    origin: Res<WorldOrigin>,
    bodies: Query<(&BodyMarker, &Transform), Without<ShipModel>>,
    (mut model, mut flames): (ModelParts, FlameParts),
    (camera, flight): (Query<&GlobalTransform, With<MainCamera>>, Res<Flight>),
) {
    let Some(ship) = &world.ship else { return };
    let Ok((mut transform, mut shown)) = model.single_mut() else {
        return;
    };
    // From the cockpit you see out, not the hull.
    shown.set_if_neq(if flight.cockpit {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    let Some(pos) = ship_drawn_position(&world, ship, *mode, &origin, &bodies) else {
        return;
    };
    transform.translation = pos;
    transform.rotation = ship.orientation.as_quat();
    // Drawn at a size that stays visible: a few percent of the view.
    let dist = camera
        .single()
        .map(|c| c.translation().distance(pos))
        .unwrap_or(1.0)
        .max(1.0e-4);
    transform.scale = Vec3::splat((dist * 0.03).max(1.0e-9));
    for mut v in &mut flames {
        v.set_if_neq(if ship.is_thrusting() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Where the ship is drawn: next to its local body like a moon, or at its true place.
fn ship_drawn_position(
    world: &SandboxWorld,
    ship: &Ship,
    mode: SizeMode,
    origin: &WorldOrigin,
    bodies: &Query<(&BodyMarker, &Transform), Without<ShipModel>>,
) -> Option<Vec3> {
    let (i, around_star) = local_body(world, ship)?;
    if around_star {
        return Some(to_world(ship.pos, origin));
    }
    let (marker, body) = bodies.get(world.entities[i]).ok()?;
    let is_sun = marker.builtin && marker.name == "Sun";
    let r = display_radius(world.radii_km[i], is_sun, mode);
    Some(
        body.translation
            + drawn_offset(
                ship.pos - world.bodies[i].pos,
                world.radii_km[i],
                r,
                false,
                mode,
            ),
    )
}

/// Recompute the coasting path a few times a second.
pub fn refresh_prediction(time: Res<Time>, world: Res<SandboxWorld>, mut flight: ResMut<Flight>) {
    flight.refresh_in -= time.delta_secs();
    if flight.refresh_in > 0.0 {
        return;
    }
    flight.refresh_in = 0.25;
    let Some(ship) = &world.ship else {
        flight.prediction = None;
        return;
    };
    let Some((i, _)) = local_body(&world, ship) else {
        return;
    };
    let orbit = orbit_about(ship.pos, ship.vel, &world.bodies[i]);
    let horizon = match orbit.apoapsis_m {
        Some(apo) => {
            let a = 0.5 * (orbit.periapsis_m + apo);
            let mu = crate::physics::nbody::G * world.bodies[i].mass;
            (std::f64::consts::TAU * (a * a * a / mu).sqrt() * 1.02).min(2.0 * 365.25 * 86_400.0)
        }
        None => 120.0 * 86_400.0,
    };
    flight.prediction = Some(predict_path(
        &world.bodies,
        &world.radii_m(),
        ship,
        i,
        horizon,
        300,
        6_000,
    ));
}

pub fn draw_prediction(
    mut gizmos: Gizmos,
    world: Res<SandboxWorld>,
    flight: Res<Flight>,
    mode: Res<SizeMode>,
    bodies: Query<(&BodyMarker, &Transform), Without<ShipModel>>,
) {
    // From the cockpit the path would run through your own eye; it's for planning outside.
    if flight.cockpit {
        return;
    }
    let Some(p) = &flight.prediction else { return };
    let (Some(star), true) = (heaviest(&world.bodies), p.around < world.bodies.len()) else {
        return;
    };
    let Ok((marker, body)) = bodies.get(world.entities[p.around]) else {
        return;
    };
    let is_sun = marker.builtin && marker.name == "Sun";
    let radius_km = world.radii_km[p.around];
    let r = display_radius(radius_km, is_sun, *mode);
    let around_star = p.around == star;
    let points: Vec<Vec3> = p
        .points
        .iter()
        .map(|&rel| body.translation + drawn_offset(rel, radius_km, r, around_star, *mode))
        .collect();
    gizmos.linestrip(points.iter().copied(), Color::srgba(0.35, 0.85, 1.0, 0.85));
    if p.crashed
        && let Some(&end) = points.last()
    {
        let size = (end - body.translation).length() * 0.03;
        gizmos.sphere(
            Isometry3d::from_translation(end),
            size.max(1e-6),
            Color::srgb(1.0, 0.25, 0.2),
        );
    }
}

/// The flight panel: launch, readout and attitude holds.
pub fn ship_panel(
    mut contexts: EguiContexts,
    mut world: ResMut<SandboxWorld>,
    mut flight: ResMut<Flight>,
    mut commands: MessageWriter<ShipCommand>,
    mut selected: ResMut<Selected>,
    models: Query<Entity, With<ShipModel>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("Spaceship")
        .anchor(egui::Align2::LEFT_BOTTOM, [12.0, -70.0])
        .resizable(false)
        .default_width(250.0)
        .show(ctx, |ui| {
            let local = world.ship.as_ref().and_then(|s| local_body(&world, s));
            let names = world.names.clone();
            let bodies = world.bodies.clone();
            let radii_km = world.radii_km.clone();
            let Some(ship) = world.ship.as_mut() else {
                if let Some(wreck) = &world.wreck {
                    ui.colored_label(egui::Color32::from_rgb(255, 120, 100), wreck);
                }
                egui::ComboBox::from_label("Engine")
                    .selected_text(ENGINES[flight.engine].name)
                    .show_ui(ui, |ui| {
                        for (k, e) in ENGINES.iter().enumerate() {
                            ui.selectable_value(&mut flight.engine, k, e.name);
                        }
                    });
                ui.small(engine_blurb(flight.engine));
                if ui
                    .button("🚀 Launch")
                    .on_hover_text(
                        "Into a low orbit around the selected planet or moon (Earth if none)",
                    )
                    .clicked()
                {
                    commands.write(ShipCommand::Launch);
                }
                return;
            };
            let e = ship.engine;
            ui.label(egui::RichText::new(e.name).strong());
            ui.add(
                egui::ProgressBar::new(ship.throttle as f32)
                    .text(format!("Throttle {:.0}%", ship.throttle * 100.0)),
            );
            ui.add(
                egui::ProgressBar::new((ship.fuel_kg / e.fuel_kg) as f32)
                    .text(format!("Fuel {:.0} kg", ship.fuel_kg)),
            );
            egui::Grid::new("ship_stats").num_columns(2).show(ui, |ui| {
                let accel = e.thrust_n / ship.mass() / crate::ship::G0;
                ui.label("Δv left");
                ui.label(format!("{:.0} m/s", ship.delta_v_left()));
                ui.end_row();
                ui.label("Full thrust");
                ui.label(format!("{accel:.2} g"));
                ui.end_row();
                if let Some((i, _)) = local {
                    let body = bodies[i];
                    let rel = ship.pos - body.pos;
                    let o = orbit_about(ship.pos, ship.vel, &body);
                    let radius_m = radii_km[i] * 1000.0;
                    ui.label("Near");
                    ui.label(&names[i]);
                    ui.end_row();
                    ui.label("Altitude");
                    ui.label(distance((rel.length() - radius_m).max(0.0)));
                    ui.end_row();
                    ui.label("Speed");
                    ui.label(format!(
                        "{:.2} km/s",
                        (ship.vel - body.vel).length() / 1000.0
                    ));
                    ui.end_row();
                    ui.label("Periapsis");
                    ui.label(distance(o.periapsis_m - radius_m));
                    ui.end_row();
                    ui.label("Apoapsis");
                    ui.label(
                        o.apoapsis_m
                            .map_or("escaping".into(), |a| distance(a - radius_m)),
                    );
                    ui.end_row();
                }
            });
            ui.label("Hold");
            ui.horizontal_wrapped(|ui| {
                for h in Hold::ALL {
                    ui.selectable_value(&mut ship.hold, h, h.label());
                }
            });
            ui.horizontal(|ui| {
                let view = if flight.cockpit {
                    "Outside view"
                } else {
                    "Cockpit"
                };
                if ui.button(view).on_hover_text("C").clicked() {
                    flight.cockpit = !flight.cockpit;
                    selected.0 = models.iter().next();
                }
                if ui.button("Remove ship").clicked() {
                    commands.write(ShipCommand::Remove);
                }
            });
            ui.small("W/S pitch · A/D yaw · Q/E roll · C cockpit\nShift/Ctrl throttle · Z full · X cut\n⊕ where you're going · × where from · ◇ planet");
        });
    Ok(())
}

/// Cockpit overlay: the nose (centre), where you are actually going (prograde, ⊕) and
/// coming from (retrograde, ×) relative to the nearest body, and the key numbers.
pub fn cockpit_hud(
    mut contexts: EguiContexts,
    flight: Res<Flight>,
    world: Res<SandboxWorld>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
) -> Result {
    if !flight.cockpit {
        return Ok(());
    }
    let (Some(ship), Ok((cam, cam_tf))) = (&world.ship, camera.single()) else {
        return Ok(());
    };
    let Some((i, _)) = local_body(&world, ship) else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("cockpit"),
    ));
    let screen = ctx.content_rect();
    let green = egui::Color32::from_rgb(120, 255, 160);
    let stroke = egui::Stroke::new(1.5, green);
    let c = screen.center();
    // Nose: a flight-path style crosshair.
    painter.line_segment(
        [c + egui::vec2(-28.0, 0.0), c + egui::vec2(-10.0, 0.0)],
        stroke,
    );
    painter.line_segment(
        [c + egui::vec2(10.0, 0.0), c + egui::vec2(28.0, 0.0)],
        stroke,
    );
    painter.line_segment(
        [c + egui::vec2(0.0, -10.0), c + egui::vec2(0.0, -4.0)],
        stroke,
    );
    let body = world.bodies[i];
    let v_rel = ship.vel - body.vel;
    let marker = |dir: DVec3| -> Option<egui::Pos2> {
        let dir = dir.try_normalize()?.as_vec3();
        let at = cam_tf.translation() + dir * 1.0e-3;
        let p = cam.world_to_viewport(cam_tf, at).ok()?;
        // Only in front of the camera.
        (cam_tf.forward().dot(dir) > 0.0).then(|| egui::pos2(p.x, p.y))
    };
    if let Some(p) = marker(v_rel) {
        painter.circle_stroke(p, 8.0, stroke);
        for d in [
            egui::vec2(-14.0, 0.0),
            egui::vec2(14.0, 0.0),
            egui::vec2(0.0, -14.0),
        ] {
            painter.line_segment([p + d * (8.0 / 14.0), p + d], stroke);
        }
    }
    if let Some(p) = marker(-v_rel) {
        let s = 7.0;
        painter.line_segment([p + egui::vec2(-s, -s), p + egui::vec2(s, s)], stroke);
        painter.line_segment([p + egui::vec2(-s, s), p + egui::vec2(s, -s)], stroke);
        painter.circle_stroke(p, 9.0, stroke);
    }
    // Direction to the body's centre: a small diamond.
    if let Some(p) = marker(body.pos - ship.pos) {
        let s = 6.0;
        painter.add(egui::Shape::closed_line(
            vec![
                p + egui::vec2(0.0, -s),
                p + egui::vec2(s, 0.0),
                p + egui::vec2(0.0, s),
                p + egui::vec2(-s, 0.0),
            ],
            egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 210, 120)),
        ));
    }
    let altitude = ship.pos.distance(body.pos) - world.radii_km[i] * 1000.0;
    let text = format!(
        "{:.2} km/s   ·   {} above {}   ·   throttle {:.0}%{}",
        v_rel.length() / 1000.0,
        distance(altitude.max(0.0)),
        world.names[i],
        ship.throttle * 100.0,
        if ship.fuel_kg <= 0.0 {
            "   ·   OUT OF FUEL"
        } else {
            ""
        },
    );
    painter.text(
        c + egui::vec2(0.0, 60.0),
        egui::Align2::CENTER_TOP,
        text,
        egui::FontId::monospace(15.0),
        green,
    );
    Ok(())
}

fn engine_blurb(k: usize) -> &'static str {
    match k {
        0 => "Real-world upper stage: ~7 km/s of Δv. Plan burns, then speed up time.",
        _ => "Science fiction: pushes for days. Reaches other planets in days, not months.",
    }
}

/// "380 km", "1.2 million km", "1.52 AU".
fn distance(m: f64) -> String {
    let km = m / 1000.0;
    if km.abs() < 1.0e6 {
        format!("{km:.0} km")
    } else if km.abs() < 0.1 * AU_KM {
        format!("{:.2} million km", km / 1.0e6)
    } else {
        format!("{:.2} AU", km / AU_KM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::nbody::Body;
    use crate::scene::radius_km;
    use std::time::Duration;

    fn test_world() -> SandboxWorld {
        let mut world = SandboxWorld::default();
        for b in crate::sandbox::solar_system_with_moons(0.0) {
            let r = radius_km(&b.name).unwrap();
            world.push(b.name, b.body, Entity::PLACEHOLDER, None, r);
        }
        world
    }

    fn flight_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(test_world())
            .init_resource::<Flight>()
            .init_resource::<Selected>()
            .init_resource::<TextInputFocused>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(SimClock {
                days_since_j2000: 0.0,
                days_per_sec: 1.0,
                paused: true,
                reverse: true,
            })
            .add_message::<ShipCommand>()
            .add_systems(Update, (handle_ship_commands, sync_ship_entity).chain());
        app
    }

    fn earth(world: &SandboxWorld) -> usize {
        world.names.iter().position(|n| n == "Earth").unwrap()
    }

    #[test]
    fn launch_puts_a_ship_in_orbit_around_earth_and_follows_it() {
        let mut app = flight_app();
        app.world_mut().write_message(ShipCommand::Launch);
        app.update();
        app.update();
        let world = app.world().resource::<SandboxWorld>();
        let ship = world.ship.as_ref().expect("launched");
        let e = earth(world);
        let alt_km = ship.pos.distance(world.bodies[e].pos) / 1000.0 - 6378.0;
        assert!(
            (300.0..500.0).contains(&alt_km),
            "parking orbit, {alt_km} km up"
        );
        let clock = app.world().resource::<SimClock>();
        assert_eq!(clock.days_per_sec, LAUNCH_RATE);
        assert!(!clock.paused && !clock.reverse);
        let model = app
            .world_mut()
            .query_filtered::<Entity, With<ShipModel>>()
            .single(app.world())
            .unwrap();
        assert_eq!(
            app.world().resource::<Selected>().0,
            Some(model),
            "camera follows the ship"
        );
        assert!(app.world().get::<CameraFrame>(model).is_some());
    }

    #[test]
    fn launch_from_the_selected_planet_but_not_from_the_star() {
        let mut app = flight_app();
        let mars = {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            let i = w.names.iter().position(|n| n == "Mars").unwrap();
            let e = app_entity(&mut w, i);
            (i, e)
        };
        app.world_mut().resource_mut::<Selected>().0 = Some(mars.1);
        app.world_mut().write_message(ShipCommand::Launch);
        app.update();
        let world = app.world().resource::<SandboxWorld>();
        let d = world
            .ship
            .as_ref()
            .unwrap()
            .pos
            .distance(world.bodies[mars.0].pos);
        assert!(d < 1.0e7, "around Mars, {d} m");
        // With the Sun selected, launch from Earth instead.
        let sun = {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            app_entity(&mut w, 0)
        };
        app.world_mut().resource_mut::<Selected>().0 = Some(sun);
        app.world_mut().write_message(ShipCommand::Launch);
        app.update();
        let world = app.world().resource::<SandboxWorld>();
        let e = earth(world);
        assert!(
            world
                .ship
                .as_ref()
                .unwrap()
                .pos
                .distance(world.bodies[e].pos)
                < 1.0e7
        );
    }

    /// Give body `i` a distinct entity id so it can be selected.
    fn app_entity(world: &mut SandboxWorld, i: usize) -> Entity {
        let e = Entity::from_raw_u32(10_000 + i as u32).unwrap();
        world.entities[i] = e;
        e
    }

    #[test]
    fn remove_takes_the_ship_and_its_model_away() {
        let mut app = flight_app();
        app.world_mut().write_message(ShipCommand::Launch);
        app.update();
        app.update();
        app.world_mut().write_message(ShipCommand::Remove);
        app.update();
        app.update();
        assert!(app.world().resource::<SandboxWorld>().ship.is_none());
        let n = app
            .world_mut()
            .query_filtered::<(), With<ShipModel>>()
            .iter(app.world())
            .count();
        assert_eq!(n, 0);
    }

    fn steer_app() -> App {
        let mut app = App::new();
        let mut world = test_world();
        let e = earth(&world);
        let r = world.radii_km[e];
        world.ship = Some(launch(&world.bodies, e, r, ENGINES[0]));
        app.insert_resource(world)
            .init_resource::<TextInputFocused>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Time::<()>::default())
            .insert_resource(SimClock {
                days_since_j2000: 0.0,
                days_per_sec: LAUNCH_RATE,
                paused: false,
                reverse: false,
            })
            .add_systems(Update, steer);
        app
    }

    fn press_for(app: &mut App, key: KeyCode, secs: f32) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(secs));
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    fn ship(app: &App) -> Ship {
        app.world().resource::<SandboxWorld>().ship.clone().unwrap()
    }

    #[test]
    fn throttle_keys() {
        let mut app = steer_app();
        press_for(&mut app, KeyCode::KeyZ, 0.01);
        assert_eq!(ship(&app).throttle, 1.0);
        press_for(&mut app, KeyCode::KeyX, 0.01);
        assert_eq!(ship(&app).throttle, 0.0);
        press_for(&mut app, KeyCode::ShiftLeft, 1.0);
        assert!((ship(&app).throttle - THROTTLE_RATE).abs() < 1e-6);
        press_for(&mut app, KeyCode::ControlLeft, 0.4);
        assert!((ship(&app).throttle - (THROTTLE_RATE - 0.2)).abs() < 1e-6);
    }

    #[test]
    fn pitch_yaw_roll_turn_the_ship_and_release_the_hold() {
        for (key, nose_moves) in [
            (KeyCode::KeyW, true),
            (KeyCode::KeyS, true),
            (KeyCode::KeyA, true),
            (KeyCode::KeyD, true),
            (KeyCode::KeyQ, false),
            (KeyCode::KeyE, false),
        ] {
            let mut app = steer_app();
            app.world_mut()
                .resource_mut::<SandboxWorld>()
                .ship
                .as_mut()
                .unwrap()
                .hold = Hold::Prograde;
            let before = ship(&app);
            press_for(&mut app, key, 0.5);
            let after = ship(&app);
            let turned = before.orientation.angle_between(after.orientation);
            assert!(
                (turned - TURN_RATE * 0.5).abs() < 1e-6,
                "{key:?}: turned {turned}"
            );
            let nose = before.forward().angle_between(after.forward());
            assert_eq!(nose > 1e-3, nose_moves, "{key:?}: nose moved {nose}");
            assert_eq!(
                after.hold,
                Hold::Free,
                "{key:?}: manual control frees the hold"
            );
        }
    }

    #[test]
    fn w_pitches_the_nose_down_and_a_yaws_left() {
        let mut app = steer_app();
        let before = ship(&app);
        let up = before.orientation * DVec3::Y;
        let right = before.orientation * DVec3::X;
        press_for(&mut app, KeyCode::KeyW, 0.5);
        assert!(ship(&app).forward().dot(up) < -0.1);
        let mut app = steer_app();
        press_for(&mut app, KeyCode::KeyA, 0.5);
        assert!(ship(&app).forward().dot(right) < -0.1);
    }

    #[test]
    fn keys_do_nothing_while_typing() {
        let mut app = steer_app();
        app.world_mut().resource_mut::<TextInputFocused>().0 = true;
        let before = ship(&app);
        press_for(&mut app, KeyCode::KeyZ, 0.5);
        press_for(&mut app, KeyCode::KeyW, 0.5);
        assert_eq!(ship(&app), before);
    }

    #[test]
    fn a_hold_turns_the_nose_to_retrograde() {
        let mut app = steer_app();
        app.world_mut()
            .resource_mut::<SandboxWorld>()
            .ship
            .as_mut()
            .unwrap()
            .hold = Hold::Retrograde;
        for _ in 0..40 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
        }
        let world = app.world().resource::<SandboxWorld>();
        let s = world.ship.as_ref().unwrap();
        let e = earth(world);
        let v_rel = s.vel - world.bodies[e].vel;
        assert!(s.forward().angle_between(-v_rel) < 1e-6);
        assert_eq!(s.hold, Hold::Retrograde);
    }

    #[test]
    fn launch_flies_from_the_cockpit() {
        let mut app = flight_app();
        app.world_mut().write_message(ShipCommand::Launch);
        app.update();
        assert!(app.world().resource::<Flight>().cockpit);
    }

    #[test]
    fn c_toggles_the_cockpit_only_with_a_ship() {
        let mut app = steer_app();
        app.init_resource::<Flight>()
            .add_systems(Update, toggle_cockpit);
        let press = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyC);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyC);
            keys.clear();
        };
        press(&mut app);
        assert!(app.world().resource::<Flight>().cockpit);
        press(&mut app);
        assert!(!app.world().resource::<Flight>().cockpit);
        app.world_mut().resource_mut::<SandboxWorld>().ship = None;
        press(&mut app);
        assert!(
            !app.world().resource::<Flight>().cockpit,
            "no ship, no cockpit"
        );
    }

    #[test]
    fn cockpit_camera_rides_the_ship_and_gives_control_back() {
        use bevy_panorbit_camera::PanOrbitCamera;
        let mut app = steer_app();
        app.init_resource::<Flight>()
            .add_systems(Update, cockpit_camera);
        let ship_tf = Transform::from_xyz(1.0, 2.0, 3.0).with_rotation(Quat::from_rotation_y(0.7));
        app.world_mut().spawn((ShipModel, ship_tf));
        let cam = app
            .world_mut()
            .spawn((
                MainCamera,
                Transform::default(),
                PanOrbitCamera::default(),
                Projection::Perspective(default()),
            ))
            .id();
        app.world_mut().resource_mut::<Flight>().cockpit = true;
        app.update();
        let t = *app.world().get::<Transform>(cam).unwrap();
        assert!(t.translation.distance(ship_tf.translation) < 1e-6);
        assert!(
            t.rotation.angle_between(ship_tf.rotation) < 1e-6,
            "looks along the nose"
        );
        assert!(
            !app.world().get::<PanOrbitCamera>(cam).unwrap().enabled,
            "mouse orbit off"
        );
        let Projection::Perspective(p) = app.world().get::<Projection>(cam).unwrap() else {
            panic!()
        };
        assert_eq!(p.fov, COCKPIT_FOV);
        // Back outside: the orbit camera takes over again.
        app.world_mut().resource_mut::<Flight>().cockpit = false;
        app.update();
        let orbit = app.world().get::<PanOrbitCamera>(cam).unwrap();
        assert!(orbit.enabled && orbit.force_update);
        let Projection::Perspective(p) = app.world().get::<Projection>(cam).unwrap() else {
            panic!()
        };
        assert_eq!(p.fov, std::f32::consts::FRAC_PI_4);
    }

    #[test]
    fn ship_near_an_enlarged_planet_is_drawn_just_outside_it() {
        let rel = DVec3::new(6_760.0e3, 0.0, 0.0);
        let enlarged = drawn_offset(rel, 6378.0, 2.0, false, SizeMode::Enlarged);
        assert!(
            enlarged.length() > 2.0 && enlarged.length() < 2.2,
            "{enlarged}"
        );
        assert!(enlarged.x > 0.0 && enlarged.y == 0.0 && enlarged.z == 0.0);
        let true_size = drawn_offset(rel, 6378.0, 0.0043, false, SizeMode::True);
        assert!((true_size.length() as f64 - 6760.0 / AU_KM * AU_TO_WORLD).abs() < 1e-9);
        // Around the star, distances are always true.
        let far = DVec3::new(AU_M, 0.0, 0.0);
        let helio = drawn_offset(far, 696_000.0, 8.0, true, SizeMode::Enlarged);
        assert!((helio.x - AU_TO_WORLD as f32).abs() < 1e-4);
        let _: Body;
    }
}
