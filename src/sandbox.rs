//! Sandbox mode: real-unit N-body gravity, starting from the real solar system.

use crate::app::AppState;
use crate::explorer::{SimClock, advance};
use crate::physics::DVec3;
use crate::physics::kepler::date_from_days;
use crate::physics::nbody::{AU_M, Body, solar_system_initial, step};
use crate::save::{SAVE_VERSION, SandboxSave, SavedBody};
use crate::scale::{AU_TO_WORLD, SizeMode, WorldOrigin, display_radius, moon_display_offset};
use crate::scene::{
    BodyMarker, BodySpawner, LineColor, Selected, body_rotation, default_color, radius_km,
};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use std::collections::VecDeque;

/// Points kept in each trail.
const TRAIL_LEN: usize = 1000;
/// A trail point is added each time a body sweeps this angle around the Sun (radians),
/// so every trail shows roughly the last orbit whatever the speed.
const TRAIL_SWEEP: f32 = std::f32::consts::TAU / TRAIL_LEN as f32;

/// Text the user typed into the "New body" form.
#[derive(Debug, Clone, PartialEq)]
pub struct NewBodyForm {
    pub name: String,
    pub mass_kg: String,
    pub diameter_km: String,
    pub color: [f32; 3],
    /// World axes (Y up), in AU.
    pub pos_au: [String; 3],
    /// World axes (Y up), in km/s.
    pub vel_kms: [String; 3],
}

/// Largest mass a new body may have (about 50 000 Suns).
pub const MAX_MASS_KG: f64 = 1e35;
/// Farthest a new body may start from the origin.
pub const MAX_DISTANCE_AU: f64 = 1e5;
pub const LIGHT_SPEED_M_S: f64 = 299_792_458.0;
/// A moon farther than this from its planet is no longer treated as its moon (0.1 AU,
/// eight times Callisto's orbit).
const MOON_ESCAPE_M: f64 = 0.1 * crate::physics::nbody::AU_M;

/// Most bodies the Sandbox holds (each costs O(n) work per physics step for every other).
pub const MAX_BODIES: usize = 64;

/// Largest radius a body may have (shared with the save-file check).
pub const MAX_RADIUS_KM: f64 = 1e9;

/// Check the form; on success return (name, body in SI units, diameter in km).
pub fn validate_new_body(form: &NewBodyForm) -> Result<(String, Body, f64), String> {
    fn number(label: &str, text: &str) -> Result<f64, String> {
        match text.trim().parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(v),
            _ => Err(format!("{label} must be a number")),
        }
    }
    let name = form.name.trim();
    if name.is_empty() {
        return Err("Name cannot be empty".into());
    }
    let mass = number("Mass", &form.mass_kg)?;
    if mass <= 0.0 {
        return Err("Mass must be greater than zero".into());
    }
    if mass > MAX_MASS_KG {
        return Err(format!("Mass must be at most {MAX_MASS_KG:e} kg"));
    }
    let diameter = number("Diameter", &form.diameter_km)?;
    if diameter <= 0.0 {
        return Err("Diameter must be greater than zero".into());
    }
    if diameter / 2.0 >= MAX_RADIUS_KM {
        return Err(format!(
            "Diameter must be under {:e} km",
            2.0 * MAX_RADIUS_KM
        ));
    }
    let axis = ["x", "y", "z"];
    let mut pos = [0.0; 3];
    let mut vel = [0.0; 3];
    for i in 0..3 {
        pos[i] = number(&format!("Position {}", axis[i]), &form.pos_au[i])? * AU_M;
        vel[i] = number(&format!("Velocity {}", axis[i]), &form.vel_kms[i])? * 1000.0;
    }
    let (pos, vel) = (DVec3::from_array(pos), DVec3::from_array(vel));
    if !pos.is_finite() || pos.length() > MAX_DISTANCE_AU * AU_M {
        return Err(format!(
            "Position must be within {MAX_DISTANCE_AU} AU of the origin"
        ));
    }
    if !vel.is_finite() || vel.length() >= LIGHT_SPEED_M_S {
        return Err("Speed must be below the speed of light (299 792 km/s)".into());
    }
    Ok((name.to_string(), Body { pos, vel, mass }, diameter))
}

impl Default for NewBodyForm {
    fn default() -> Self {
        // A Jupiter-mass rogue planet crossing the inner system.
        NewBodyForm {
            name: "Rogue".into(),
            mass_kg: "1.9e27".into(),
            diameter_km: "140000".into(),
            color: [0.9, 0.3, 0.6],
            pos_au: ["3".into(), "0".into(), "3".into()],
            vel_kms: ["-12".into(), "0".into(), "-6".into()],
        }
    }
}

/// Physics state, index-aligned: body i is drawn by entity i.
#[derive(Resource, Default)]
pub struct SandboxWorld {
    pub names: Vec<String>,
    pub bodies: Vec<Body>,
    pub entities: Vec<Entity>,
    /// For moons, the planet entity they are drawn around.
    pub parents: Vec<Option<Entity>>,
    /// True radius of each body, km.
    pub radii_km: Vec<f64>,
    /// The flyable spaceship, if launched (not part of `bodies`: it pulls on nothing).
    pub ship: Option<crate::ship::Ship>,
    /// What became of the last ship, if it was destroyed.
    pub wreck: Option<String>,
}

impl SandboxWorld {
    pub fn index_of(&self, entity: Entity) -> Option<usize> {
        self.entities.iter().position(|&e| e == entity)
    }

    pub fn push(
        &mut self,
        name: String,
        body: Body,
        entity: Entity,
        parent: Option<Entity>,
        radius_km: f64,
    ) {
        self.names.push(name);
        self.bodies.push(body);
        self.entities.push(entity);
        self.parents.push(parent);
        self.radii_km.push(radius_km);
    }

    /// Remove body `i`; any moons of it become free bodies.
    pub fn remove(&mut self, i: usize) {
        let gone = self.entities[i];
        self.names.remove(i);
        self.bodies.remove(i);
        self.entities.remove(i);
        self.parents.remove(i);
        self.radii_km.remove(i);
        for p in &mut self.parents {
            if *p == Some(gone) {
                *p = None;
            }
        }
    }

    /// Merge every pair of touching bodies into the heavier one (mass and momentum
    /// conserved, volumes added). Returns (kept, removed) entity pairs.
    pub fn merge_collisions(&mut self) -> Vec<(Entity, Entity)> {
        let mut merged = Vec::new();
        while let Some((i, j)) = first_contact(&self.bodies, &self.radii_m()) {
            let (keep, gone) = if self.bodies[i].mass >= self.bodies[j].mass {
                (i, j)
            } else {
                (j, i)
            };
            let (a, b) = (self.bodies[keep], self.bodies[gone]);
            let mass = a.mass + b.mass;
            self.bodies[keep] = Body {
                pos: (a.pos * a.mass + b.pos * b.mass) / mass,
                vel: (a.vel * a.mass + b.vel * b.mass) / mass,
                mass,
            };
            self.radii_km[keep] =
                (self.radii_km[keep].powi(3) + self.radii_km[gone].powi(3)).cbrt();
            merged.push((self.entities[keep], self.entities[gone]));
            self.remove(gone);
        }
        merged
    }

    pub fn radii_m(&self) -> Vec<f64> {
        self.radii_km.iter().map(|r| r * 1000.0).collect()
    }

    /// Unlink moons that have wandered far from their planet.
    pub fn release_escaped_moons(&mut self) {
        for i in 0..self.bodies.len() {
            if let Some(p) = self.parent_index(i)
                && self.bodies[i].pos.distance(self.bodies[p].pos) > MOON_ESCAPE_M
            {
                self.parents[i] = None;
            }
        }
    }

    pub fn parent_index(&self, i: usize) -> Option<usize> {
        self.parents[i].and_then(|p| self.index_of(p))
    }
}

#[derive(Component, Default)]
/// Past positions, world units at full precision (re-centred when drawn).
struct Trail(VecDeque<DVec3>);

/// Request to add a validated body to the running sandbox.
#[derive(Message, Debug, Clone)]
pub struct AddBody {
    pub name: String,
    pub body: Body,
    pub diameter_km: f64,
    pub color: Color,
}

fn handle_add_body(
    mut requests: MessageReader<AddBody>,
    mut spawner: BodySpawner,
    mut world: ResMut<SandboxWorld>,
    mut state: ResMut<FormState>,
) {
    for req in requests.read() {
        if world.bodies.len() >= MAX_BODIES {
            state.error = Some(format!(
                "The sandbox is full ({MAX_BODIES} bodies): remove one first"
            ));
            continue;
        }
        let radius = req.diameter_km / 2.0;
        let e = spawn_sandbox_body(
            &mut spawner,
            &req.name,
            radius,
            req.color,
            req.body.pos,
            false,
            true,
        );
        world.push(req.name.clone(), req.body, e, None, radius);
    }
}

#[derive(Resource, Default)]
struct FormState {
    form: NewBodyForm,
    error: Option<String>,
    /// Result of the last save or load.
    save_status: Option<String>,
}

pub struct SandboxPlugin;

impl Plugin for SandboxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SandboxWorld>()
            .init_resource::<FormState>()
            .add_systems(OnEnter(AppState::Sandbox), (setup, reset_form))
            .add_systems(
                OnExit(AppState::Sandbox),
                |mut world: ResMut<SandboxWorld>, mut flight: ResMut<crate::flight::Flight>| {
                    *world = SandboxWorld::default();
                    flight.cockpit = false;
                },
            )
            .add_message::<AddBody>()
            .add_message::<crate::flight::ShipCommand>()
            .init_resource::<crate::flight::Flight>()
            // Always, so leaving the cockpit (or Sandbox) hands the camera back.
            .add_systems(
                PostUpdate,
                crate::flight::cockpit_camera
                    .after(bevy_panorbit_camera::PanOrbitCameraSystemSet)
                    .before(bevy::transform::TransformSystems::Propagate),
            )
            .add_message::<SaveLoad>()
            .init_resource::<SavePath>()
            .add_systems(
                Update,
                (
                    crate::flight::handle_ship_commands,
                    crate::flight::sync_ship_entity,
                    crate::flight::toggle_cockpit,
                    crate::flight::steer,
                    handle_add_body,
                    handle_save_load,
                    simulate,
                    resolve_collisions,
                    sync_free_moons,
                    update_origin,
                    place_bodies,
                    crate::flight::place_ship,
                    update_trails,
                    draw_trails,
                    crate::flight::refresh_prediction,
                    crate::flight::draw_prediction,
                )
                    .chain()
                    .run_if(in_state(AppState::Sandbox)),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (
                    sandbox_time_bar,
                    sandbox_ui,
                    crate::flight::ship_panel,
                    crate::flight::cockpit_hud,
                )
                    .run_if(in_state(AppState::Sandbox)),
            );
    }
}

/// Position in world units, full precision (before re-centring on the origin).
fn world_f64(pos_m: DVec3) -> DVec3 {
    pos_m / AU_M * AU_TO_WORLD
}

/// Drawn position: world units relative to the origin.
pub fn to_world(pos_m: DVec3, origin: &WorldOrigin) -> Vec3 {
    (world_f64(pos_m) - origin.0).as_vec3()
}

fn spawn_sandbox_body(
    spawner: &mut BodySpawner,
    name: &str,
    radius_km: f64,
    color: Color,
    pos: DVec3,
    builtin: bool,
    trail: bool,
) -> Entity {
    let e = if builtin {
        spawner.spawn(name, radius_km, color)
    } else {
        spawner.spawn_custom(name, radius_km, color)
    };
    let mut entity = spawner.commands.entity(e);
    entity.insert((
        Transform::from_translation(to_world(pos, &WorldOrigin::default())),
        DespawnOnExit(AppState::Sandbox),
    ));
    if trail {
        entity.insert(Trail::default());
    }
    e
}

fn setup(mut spawner: BodySpawner, mut world: ResMut<SandboxWorld>) {
    let clock = SimClock::now();
    spawner.commands.insert_resource(clock);
    let bodies = initial_saved_bodies(clock.days_since_j2000);
    spawn_saved(&mut spawner, &mut world, &bodies);
}

/// The starting system in save form.
fn initial_saved_bodies(days_since_j2000: f64) -> Vec<SavedBody> {
    let initial = solar_system_with_moons(days_since_j2000);
    initial
        .iter()
        .map(|b| SavedBody {
            name: b.name.clone(),
            builtin: true,
            color: srgb(default_color(&b.name)),
            radius_km: radius_km(&b.name).unwrap_or(3000.0),
            mass_kg: b.body.mass,
            pos: b.body.pos.to_array(),
            vel: b.body.vel.to_array(),
            parent: b
                .parent
                .as_ref()
                .and_then(|p| initial.iter().position(|x| x.name == *p)),
            star: false,
        })
        .collect()
}

fn srgb(c: Color) -> [f32; 3] {
    let c = c.to_srgba();
    [c.red, c.green, c.blue]
}

/// Replace the world with these bodies (spawning their entities).
fn spawn_saved(spawner: &mut BodySpawner, world: &mut SandboxWorld, bodies: &[SavedBody]) {
    *world = SandboxWorld::default();
    let entities: Vec<Entity> = bodies
        .iter()
        .map(|b| {
            let [r, g, bl] = b.color;
            spawn_sandbox_body(
                spawner,
                &b.name,
                b.radius_km,
                Color::srgb(r, g, bl),
                DVec3::from_array(b.pos),
                b.builtin,
                b.parent.is_none(),
            )
        })
        .collect();
    for (b, &e) in bodies.iter().zip(&entities) {
        let parent = b.parent.map(|p| entities[p]);
        if let Some(p) = parent {
            spawner
                .commands
                .entity(e)
                .insert(crate::scene::ParentBody(p));
        }
        let body = Body {
            pos: DVec3::from_array(b.pos),
            vel: DVec3::from_array(b.vel),
            mass: b.mass_kg,
        };
        world.push(b.name.clone(), body, e, parent, b.radius_km);
        // The real Sun brings its own light; any other star gets it here.
        if b.star && !(b.builtin && b.name == "Sun") {
            spawner
                .commands
                .entity(e)
                .with_child(crate::scene::sun_light());
        }
    }
}

/// The world in save form.
fn snapshot(
    world: &SandboxWorld,
    days_since_j2000: f64,
    markers: &Query<(&BodyMarker, &LineColor)>,
    star: Option<Entity>,
) -> SandboxSave {
    let bodies = (0..world.bodies.len())
        .map(|i| {
            let (builtin, color) = markers
                .get(world.entities[i])
                .map(|(m, c)| (m.builtin, srgb(c.0)))
                .unwrap_or((false, [1.0; 3]));
            let b = world.bodies[i];
            SavedBody {
                name: world.names[i].clone(),
                builtin,
                color,
                radius_km: world.radii_km[i],
                mass_kg: b.mass,
                pos: b.pos.to_array(),
                vel: b.vel.to_array(),
                parent: world.parent_index(i),
                star: star == Some(world.entities[i]),
            }
        })
        .collect();
    SandboxSave {
        version: SAVE_VERSION,
        days_since_j2000,
        bodies,
    }
}

/// A body of the starting system and, for moons, the planet it orbits.
#[derive(Debug, Clone)]
pub struct InitialBody {
    pub name: String,
    pub body: Body,
    pub parent: Option<String>,
}

/// The moons simulated in Sandbox. Phobos and Deimos are left out: their hours-long
/// orbits would force tiny steps on the whole system.
pub const SANDBOX_MOONS: [&str; 6] = ["Moon", "Io", "Europa", "Ganymede", "Callisto", "Titan"];

/// The real solar system with its major moons (SI units), total momentum zero.
pub fn solar_system_with_moons(days_since_j2000: f64) -> Vec<InitialBody> {
    use crate::physics::moons::{moon, moon_offset_km};
    let mut out: Vec<InitialBody> = solar_system_initial(days_since_j2000)
        .into_iter()
        .map(|(name, body)| InitialBody {
            name,
            body,
            parent: None,
        })
        .collect();
    for name in SANDBOX_MOONS {
        let m = moon(name).expect("sandbox moon has elements");
        let Some(parent) = out.iter().find(|b| b.name == m.parent).map(|b| b.body) else {
            continue;
        };
        let pos = moon_offset_km(m, days_since_j2000) * 1000.0;
        let h = 0.01;
        let vel = (moon_offset_km(m, days_since_j2000 + h)
            - moon_offset_km(m, days_since_j2000 - h))
            * 1000.0
            / (2.0 * h * 86_400.0);
        out.push(InitialBody {
            name: name.to_string(),
            body: Body {
                pos: parent.pos + pos,
                vel: parent.vel + vel,
                mass: m.mass_kg,
            },
            parent: Some(m.parent.to_string()),
        });
    }
    // The elements give each planet+moons barycentre: shift every family so its
    // centre of mass (position and velocity) sits exactly there.
    let planets: Vec<String> = out
        .iter()
        .filter_map(|b| b.parent.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    for planet in planets {
        let Some(pi) = out.iter().position(|b| b.name == planet) else {
            continue;
        };
        let kepler = out[pi].body;
        let family: Vec<usize> = (0..out.len())
            .filter(|&i| i == pi || out[i].parent.as_deref() == Some(planet.as_str()))
            .collect();
        let m: f64 = family.iter().map(|&i| out[i].body.mass).sum();
        let (mut dp, mut dv) = (DVec3::ZERO, DVec3::ZERO);
        for &i in &family {
            dp += (out[i].body.pos - kepler.pos) * out[i].body.mass / m;
            dv += (out[i].body.vel - kepler.vel) * out[i].body.mass / m;
        }
        for &i in &family {
            out[i].body.pos -= dp;
            out[i].body.vel -= dv;
        }
    }
    // Re-balance the Sun so the whole system, moons included, has zero momentum.
    let momentum: DVec3 = out[1..].iter().map(|b| b.body.vel * b.body.mass).sum();
    out[0].body.vel = -momentum / out[0].body.mass;
    out
}

/// Advance the bodies by up to `sim_secs`, shrinking the step near close encounters.
/// Returns how much time was actually simulated (less only if the step budget ran out).
pub fn advance_bodies(bodies: &mut [Body], sim_secs: f64) -> f64 {
    advance_with_contacts(bodies, &[], sim_secs)
}

/// Like `advance_bodies`, but stops early as soon as two bodies touch (`radii_m` per body).
pub fn advance_with_contacts(bodies: &mut [Body], radii_m: &[f64], sim_secs: f64) -> f64 {
    let (sign, total) = (sim_secs.signum(), sim_secs.abs());
    let mut done = 0.0;
    let mut steps = 0;
    while done < total && steps < MAX_STEPS_PER_FRAME {
        let dt = (total - done).min(max_stable_dt(bodies));
        step(bodies, sign * dt);
        done += dt;
        steps += 1;
        if first_contact(bodies, radii_m).is_some() {
            break;
        }
    }
    sign * done
}

/// Like `advance_with_contacts`, carrying an optional spaceship along in the same steps.
pub fn advance_with_ship(
    bodies: &mut [Body],
    radii_m: &[f64],
    ship: Option<&mut crate::ship::Ship>,
    sim_secs: f64,
) -> f64 {
    let Some(ship) = ship.filter(|s| s.crashed_into.is_none()) else {
        return advance_with_contacts(bodies, radii_m, sim_secs);
    };
    let (sign, total) = (sim_secs.signum(), sim_secs.abs());
    let mut done = 0.0;
    let mut steps = 0;
    let mut before = bodies.to_vec();
    // The ship takes small steps near planets: allow more of them than the bodies need.
    while done < total && steps < 8 * MAX_STEPS_PER_FRAME {
        let dt = (total - done)
            .min(max_stable_dt(bodies))
            .min(crate::ship::ship_dt(ship, bodies));
        before.copy_from_slice(bodies);
        step(bodies, sign * dt);
        crate::ship::step_ship(ship, &before, bodies, radii_m, sign * dt);
        done += dt;
        steps += 1;
        if ship.crashed_into.is_some() || first_contact(bodies, radii_m).is_some() {
            break;
        }
    }
    sign * done
}

/// Where the ship will coast, sampled as offsets from body `around` (so an orbit draws as
/// a closed loop around it), for `horizon_s` seconds or `max_steps` steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Prediction {
    pub around: usize,
    pub points: Vec<DVec3>,
    pub crashed: bool,
}

pub fn predict_path(
    bodies: &[Body],
    radii_m: &[f64],
    ship: &crate::ship::Ship,
    around: usize,
    horizon_s: f64,
    samples: usize,
    max_steps: usize,
) -> Prediction {
    let mut bodies = bodies.to_vec();
    let mut before = bodies.clone();
    let mut ship = ship.clone();
    ship.throttle = 0.0;
    let rel = |ship: &crate::ship::Ship, bodies: &[Body]| ship.pos - bodies[around].pos;
    let mut points = vec![rel(&ship, &bodies)];
    let every = horizon_s / samples.max(1) as f64;
    let (mut t, mut next, mut steps) = (0.0, every, 0);
    while t < horizon_s && steps < max_steps && around < bodies.len() {
        let dt = (next - t)
            .min(max_stable_dt(&bodies))
            .min(crate::ship::ship_dt(&ship, &bodies));
        before.copy_from_slice(&bodies);
        step(&mut bodies, dt);
        crate::ship::step_ship(&mut ship, &before, &bodies, radii_m, dt);
        t += dt;
        steps += 1;
        if ship.crashed_into.is_some() {
            points.push(rel(&ship, &bodies));
            return Prediction {
                around,
                points,
                crashed: true,
            };
        }
        if t >= next - 1e-9 * every {
            points.push(rel(&ship, &bodies));
            next += every;
        }
    }
    Prediction {
        around,
        points,
        crashed: false,
    }
}

/// A crashed ship is destroyed: note what it hit and how fast.
pub fn settle_crash(world: &mut SandboxWorld) {
    let Some(ship) = &world.ship else { return };
    let Some(i) = ship.crashed_into.filter(|&i| i < world.bodies.len()) else {
        return;
    };
    let speed = (ship.vel - world.bodies[i].vel).length() / 1000.0;
    world.wreck = Some(format!(
        "Crashed into {} at {speed:.2} km/s",
        world.names[i]
    ));
    world.ship = None;
}

/// The first pair of bodies whose surfaces touch, if any (no radii means no contacts).
fn first_contact(bodies: &[Body], radii_m: &[f64]) -> Option<(usize, usize)> {
    if radii_m.len() != bodies.len() {
        return None;
    }
    (0..bodies.len()).find_map(|i| {
        ((i + 1)..bodies.len())
            .find(|&j| bodies[i].pos.distance(bodies[j].pos) < radii_m[i] + radii_m[j])
            .map(|j| (i, j))
    })
}

/// Largest physics step, in seconds.
const MAX_DT: f64 = 3600.0;
/// Fraction of the shortest encounter timescale used as the step.
const STEP_ETA: f64 = 0.01;
/// Step budget per frame; past it the simulation lags the clock instead of freezing the app.
const MAX_STEPS_PER_FRAME: u32 = 20_000;

/// `MAX_DT`, or less when two bodies are close: a fraction of the shortest pairwise
/// free-fall time sqrt(r³ / G(m₁+m₂)) and crossing time r / |v₁ - v₂|.
fn max_stable_dt(bodies: &[Body]) -> f64 {
    use crate::physics::nbody::{G, SOFTENING_M};
    let mut dt = MAX_DT;
    for i in 0..bodies.len() {
        for j in (i + 1)..bodies.len() {
            let r = bodies[i].pos.distance(bodies[j].pos).max(SOFTENING_M);
            let free_fall = (r * r * r / (G * (bodies[i].mass + bodies[j].mass))).sqrt();
            let speed = (bodies[i].vel - bodies[j].vel).length();
            let crossing = if speed > 0.0 {
                r / speed
            } else {
                f64::INFINITY
            };
            dt = dt.min(STEP_ETA * free_fall.min(crossing));
        }
    }
    dt.max(1.0)
}

fn reset_form(mut state: ResMut<FormState>) {
    state.error = None;
    state.save_status = None;
}

/// Moons whose planet is gone (removed, merged, escaped) become ordinary bodies.
fn sync_free_moons(
    mut commands: Commands,
    mut world: ResMut<SandboxWorld>,
    linked: Query<Entity, With<crate::scene::ParentBody>>,
) {
    world.release_escaped_moons();
    for (i, &e) in world.entities.iter().enumerate() {
        if world.parents[i].is_none() && linked.contains(e) {
            commands
                .entity(e)
                .remove::<crate::scene::ParentBody>()
                .insert(Trail::default());
        }
    }
}

/// Merge touching bodies and update the scene to match.
fn resolve_collisions(
    mut commands: Commands,
    mut world: ResMut<SandboxWorld>,
    mut selected: ResMut<Selected>,
    mut markers: Query<&mut BodyMarker>,
    lights: Query<(Entity, &ChildOf), With<PointLight>>,
) {
    // Where each light is, kept up to date through this step's merges (the queued
    // re-parenting has not happened yet, so ChildOf would be stale on a chain of merges).
    let mut holders: Vec<(Entity, Entity)> = lights.iter().map(|(l, p)| (l, p.parent())).collect();
    for (kept, gone) in world.merge_collisions() {
        // A swallowed star's light carries on from the body that swallowed it.
        for (light, holder) in &mut holders {
            if *holder == gone {
                *holder = kept;
                commands.entity(kept).add_child(*light);
            }
        }
        commands.entity(gone).despawn();
        if selected.0 == Some(gone) {
            selected.0 = Some(kept);
        }
        if let Some(i) = world.entities.iter().position(|&e| e == kept)
            && let Ok(mut marker) = markers.get_mut(kept)
        {
            marker.radius_km = world.radii_km[i];
        }
    }
}

/// Where the Sandbox is saved; `None` when the machine has no data folder.
#[derive(Resource, Debug, Clone)]
pub struct SavePath(pub Option<std::path::PathBuf>);

impl Default for SavePath {
    fn default() -> Self {
        SavePath(crate::save::default_path())
    }
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveLoad {
    Save,
    Load,
}

/// Each body's flags and colour, for saving.
type BodyLooks<'w, 's> = Query<'w, 's, (&'static BodyMarker, &'static LineColor)>;
/// The star's light (child of whichever body carries it).
type StarLights<'w, 's> = Query<'w, 's, &'static ChildOf, With<PointLight>>;

fn handle_save_load(
    mut requests: MessageReader<SaveLoad>,
    mut spawner: BodySpawner,
    mut world: ResMut<SandboxWorld>,
    mut state: ResMut<FormState>,
    (mut clock, mut selected): (ResMut<SimClock>, ResMut<Selected>),
    path: Res<SavePath>,
    (markers, lights): (BodyLooks, StarLights),
) {
    for request in requests.read() {
        let Some(path) = &path.0 else {
            state.save_status = Some("No data folder to save in".into());
            continue;
        };
        state.save_status = Some(match request {
            SaveLoad::Save => {
                let star = lights.iter().next().map(|c| c.parent());
                let save = snapshot(&world, clock.days_since_j2000, &markers, star);
                match crate::save::write(path, &save) {
                    Ok(()) => format!("Saved {} bodies", save.bodies.len()),
                    Err(e) => e,
                }
            }
            SaveLoad::Load => match crate::save::read(path) {
                Ok(save) => {
                    for &e in &world.entities {
                        spawner.commands.entity(e).despawn();
                    }
                    spawn_saved(&mut spawner, &mut world, &save.bodies);
                    clock.days_since_j2000 = save.days_since_j2000;
                    selected.0 = None;
                    format!(
                        "Loaded {} bodies ({})",
                        save.bodies.len(),
                        date_from_days(save.days_since_j2000).format("%Y-%m-%d")
                    )
                }
                Err(e) => e,
            },
        });
    }
}

fn simulate(time: Res<Time>, mut clock: ResMut<SimClock>, mut world: ResMut<SandboxWorld>) {
    let before = clock.days_since_j2000;
    advance(&mut clock, time.delta_secs_f64());
    let wanted = (clock.days_since_j2000 - before) * 86_400.0;
    let radii_m = world.radii_m();
    let w = &mut *world;
    let done = advance_with_ship(&mut w.bodies, &radii_m, w.ship.as_mut(), wanted);
    settle_crash(w);
    // If the step budget ran out, keep the shown date honest.
    clock.days_since_j2000 -= (wanted - done) / 86_400.0;
}

/// Centre the drawn world on the selected body (its planet, for a moon).
fn update_origin(
    world: Res<SandboxWorld>,
    selected: Res<Selected>,
    mut origin: ResMut<WorldOrigin>,
    belt: Option<ResMut<crate::belt::BeltCenter>>,
    lights: Query<&ChildOf, With<PointLight>>,
    ships: Query<(), With<crate::flight::ShipModel>>,
    flight: Option<Res<crate::flight::Flight>>,
) {
    // The belt circles whatever carries the Sun's light.
    if let Some(mut belt) = belt {
        let star = lights
            .iter()
            .find_map(|c| world.index_of(c.parent()))
            .map(|i| world_f64(world.bodies[i].pos));
        belt.set_if_neq(crate::belt::BeltCenter(star));
    }
    // Following the ship: centre on the planet it is near (it is drawn like a moon of it),
    // or on the ship itself out in interplanetary space.
    let cockpit = flight.is_some_and(|f| f.cockpit);
    let following = selected.0.is_some_and(|e| ships.contains(e));
    if let Some(ship) = world.ship.as_ref().filter(|_| cockpit || following)
        && let Some((i, around_star)) = crate::flight::local_body(&world, ship)
    {
        let at = if around_star {
            ship.pos
        } else {
            world.bodies[world.parent_index(i).unwrap_or(i)].pos
        };
        origin.set_if_neq(WorldOrigin(world_f64(at)));
        return;
    }
    let anchor = selected
        .0
        .and_then(|e| world.index_of(e))
        .map(|i| world.parent_index(i).unwrap_or(i));
    let new = anchor.map_or(DVec3::ZERO, |i| world_f64(world.bodies[i].pos));
    origin.set_if_neq(WorldOrigin(new));
}

fn place_bodies(
    clock: Res<SimClock>,
    mode: Res<SizeMode>,
    origin: Res<WorldOrigin>,
    world: Res<SandboxWorld>,
    mut transforms: Query<(&BodyMarker, &mut Transform)>,
) {
    for (i, (body, &entity)) in world.bodies.iter().zip(&world.entities).enumerate() {
        let Ok((marker, mut t)) = transforms.get_mut(entity) else {
            continue;
        };
        let moon_offset = world.parent_index(i).map(|p| {
            // Moons are drawn around their planet, pushed out in Enlarged mode.
            let parent = world.bodies[p];
            let offset_km = ((body.pos - parent.pos) / 1000.0).to_array();
            let parent_r = display_radius(world.radii_km[p], false, *mode);
            let offset = moon_display_offset(offset_km, world.radii_km[p], parent_r, *mode);
            (parent.pos, Vec3::from_array(offset))
        });
        t.translation = match moon_offset {
            Some((parent_pos, offset)) => to_world(parent_pos, &origin) + offset,
            None => to_world(body.pos, &origin),
        };
        if marker.builtin {
            t.rotation = match moon_offset {
                // Tidally locked: the near side always faces the planet.
                Some((_, offset)) => crate::scene::tidal_rotation(&marker.name, -offset),
                None => body_rotation(&marker.name, clock.days_since_j2000),
            };
        }
    }
}

fn update_trails(world: Res<SandboxWorld>, mut trails: Query<&mut Trail>) {
    let Some(sun) = world.bodies.first().map(|b| world_f64(b.pos)) else {
        return;
    };
    for (body, &e) in world.bodies.iter().zip(&world.entities) {
        let Ok(mut trail) = trails.get_mut(e) else {
            continue;
        };
        let p = world_f64(body.pos);
        let min_step = ((p - sun).length() * TRAIL_SWEEP as f64).max(0.05);
        if trail
            .0
            .back()
            .is_none_or(|last| last.distance(p) >= min_step)
        {
            trail.0.push_back(p);
            if trail.0.len() > TRAIL_LEN {
                trail.0.pop_front();
            }
        }
    }
}

fn draw_trails(
    mut gizmos: Gizmos,
    origin: Res<WorldOrigin>,
    trails: Query<(&Transform, &Trail, &LineColor)>,
    flight: Option<Res<crate::flight::Flight>>,
) {
    // From the cockpit, trails cut across the view as straight lines; they are for watching.
    if flight.is_some_and(|f| f.cockpit) {
        return;
    }
    for (t, trail, color) in &trails {
        let n = trail.0.len().max(1) as f32;
        let points = trail
            .0
            .iter()
            .map(|p| (*p - origin.0).as_vec3())
            .chain(std::iter::once(t.translation));
        let colors = (0..=trail.0.len()).map(|i| color.0.with_alpha(0.1 + 0.8 * i as f32 / n));
        gizmos.linestrip_gradient(points.zip(colors));
    }
}

fn sandbox_time_bar(
    mut contexts: EguiContexts,
    mut clock: ResMut<SimClock>,
    world: Res<SandboxWorld>,
    mut size_mode: ResMut<crate::scale::SizeMode>,
    mut view: ResMut<crate::ui::ViewOptions>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("time")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -12.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(
                        date_from_days(clock.days_since_j2000)
                            .format("%Y-%m-%d")
                            .to_string(),
                    )
                    .monospace()
                    .size(18.0),
                );
                ui.separator();
                crate::explorer::playback_controls(ui, &mut clock);
                ui.separator();
                crate::ui::view_controls(ui, &mut size_mode, &mut view);
                ui.separator();
                ui.label(format!("{} bodies", world.bodies.len()));
            });
        });

    Ok(())
}

fn sandbox_ui(
    mut contexts: EguiContexts,
    mut commands: Commands,
    mut add: MessageWriter<AddBody>,
    mut save_load: MessageWriter<SaveLoad>,
    mut world: ResMut<SandboxWorld>,
    mut state: ResMut<FormState>,
    mut selected: ResMut<Selected>,
) -> Result {
    let ctx = contexts.ctx_mut()?;

    let state = &mut *state;
    egui::Window::new("New body")
        .anchor(egui::Align2::LEFT_TOP, [12.0, 12.0])
        .resizable(false)
        .default_open(true)
        .show(ctx, |ui| {
            let form = &mut state.form;
            egui::Grid::new("new_body")
                .num_columns(2)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut form.name);
                    ui.end_row();
                    ui.label("Mass (kg)");
                    ui.text_edit_singleline(&mut form.mass_kg);
                    ui.end_row();
                    ui.label("Diameter (km)");
                    ui.text_edit_singleline(&mut form.diameter_km);
                    ui.end_row();
                    ui.label("Colour");
                    ui.color_edit_button_rgb(&mut form.color);
                    ui.end_row();
                    ui.label("Position (AU)");
                    ui.horizontal(|ui| {
                        for v in &mut form.pos_au {
                            ui.add(egui::TextEdit::singleline(v).desired_width(52.0));
                        }
                    });
                    ui.end_row();
                    ui.label("Velocity (km/s)");
                    ui.horizontal(|ui| {
                        for v in &mut form.vel_kms {
                            ui.add(egui::TextEdit::singleline(v).desired_width(52.0));
                        }
                    });
                    ui.end_row();
                });
            ui.small("x, y, z with y pointing up out of the orbital plane");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Add body").clicked() {
                    match validate_new_body(form) {
                        Ok((name, body, diameter_km)) => {
                            let [r, g, b] = form.color;
                            add.write(AddBody {
                                name,
                                body,
                                diameter_km,
                                color: Color::srgb(r, g, b),
                            });
                            state.error = None;
                        }
                        Err(message) => state.error = Some(message),
                    }
                }
                let removable = selected
                    .0
                    .and_then(|e| world.index_of(e))
                    .filter(|&i| i > 0);
                if ui
                    .add_enabled(removable.is_some(), egui::Button::new("Remove selected"))
                    .clicked()
                    && let Some(i) = removable
                {
                    commands.entity(world.entities[i]).despawn();
                    world.remove(i);
                    selected.0 = None;
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .button("💾 Save")
                    .on_hover_text("Save this sandbox (one slot)")
                    .clicked()
                {
                    save_load.write(SaveLoad::Save);
                }
                if ui
                    .button("📂 Load")
                    .on_hover_text("Load the saved sandbox")
                    .clicked()
                {
                    save_load.write(SaveLoad::Load);
                }
            });
            if let Some(status) = &state.save_status {
                ui.label(egui::RichText::new(status).small());
            }
            if let Some(message) = &state.error {
                ui.colored_label(egui::Color32::from_rgb(255, 110, 110), message);
            }
        });

    if let Some(i) = selected.0.and_then(|e| world.index_of(e)) {
        let body = world.bodies[i];
        let sun = world.bodies[0];
        egui::Window::new(world.names[i].clone())
            .id(egui::Id::new("sandbox_live"))
            .anchor(egui::Align2::LEFT_BOTTOM, [12.0, -12.0])
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Mass: {:.3e} kg", body.mass));
                ui.label(format!(
                    "Speed: {:.2} km/s",
                    (body.vel - sun.vel).length() / 1000.0
                ));
                ui.label(format!(
                    "Distance from Sun: {:.3} AU",
                    body.pos.distance(sun.pos) / AU_M
                ));
            });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::nbody::AU_M;

    fn earth_like() -> NewBodyForm {
        NewBodyForm {
            name: "Nova".into(),
            mass_kg: "5.97e24".into(),
            diameter_km: "12756".into(),
            color: [0.2, 0.5, 0.9],
            pos_au: ["1.5".into(), "0".into(), "0".into()],
            vel_kms: ["0".into(), "0".into(), "-24.3".into()],
        }
    }

    #[test]
    fn validate_new_body_accepts_valid_form() {
        let (name, body, diameter) = validate_new_body(&earth_like()).unwrap();
        assert_eq!(name, "Nova");
        assert_eq!(body.pos.x, 1.5 * AU_M);
        assert_eq!(body.vel.z, -24_300.0);
        assert_eq!(body.mass, 5.97e24);
        assert_eq!(diameter, 12756.0);
    }

    #[test]
    fn add_body_message_spawns_and_simulates() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_resource::<SandboxWorld>()
            .init_resource::<FormState>()
            .add_message::<AddBody>()
            .add_systems(Update, handle_add_body);
        let (name, body, diameter_km) = validate_new_body(&earth_like()).unwrap();
        app.world_mut().write_message(AddBody {
            name,
            body,
            diameter_km,
            color: Color::WHITE,
        });
        app.update();
        let world = app.world().resource::<SandboxWorld>();
        assert_eq!(world.names, vec!["Nova".to_string()]);
        assert_eq!(world.bodies.len(), 1);
        let e = world.entities[0];
        assert_eq!(app.world().get::<BodyMarker>(e).unwrap().name, "Nova");
    }

    #[test]
    fn collision_despawns_the_smaller_body_and_grows_the_survivor() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.init_resource::<SandboxWorld>()
            .init_resource::<Selected>();
        let marker = |name: &str, r: f64| BodyMarker {
            name: name.into(),
            radius: 1.0,
            radius_km: r,
            builtin: false,
        };
        let big = app.world_mut().spawn(marker("Big", 6000.0)).id();
        let small = app.world_mut().spawn(marker("Small", 2000.0)).id();
        {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            w.push(
                "Big".into(),
                Body {
                    pos: DVec3::ZERO,
                    vel: DVec3::ZERO,
                    mass: 6e24,
                },
                big,
                None,
                6000.0,
            );
            w.push(
                "Small".into(),
                Body {
                    pos: DVec3::new(7e6, 0.0, 0.0),
                    vel: DVec3::ZERO,
                    mass: 1e22,
                },
                small,
                None,
                2000.0,
            );
        }
        app.world_mut().resource_mut::<Selected>().0 = Some(small);
        app.world_mut().run_system_once(resolve_collisions).unwrap();
        assert!(
            app.world().get_entity(small).is_err(),
            "absorbed body despawned"
        );
        let r = app.world().get::<BodyMarker>(big).unwrap().radius_km;
        assert!((r - (6000f64.powi(3) + 2000f64.powi(3)).cbrt()).abs() < 1e-6);
        assert_eq!(
            app.world().resource::<Selected>().0,
            Some(big),
            "selection follows the merge"
        );
    }

    #[test]
    fn save_then_load_restores_the_sandbox() {
        use crate::save::SandboxSave;
        let dir =
            std::env::temp_dir().join(format!("solar-system-sandbox-test-{}", std::process::id()));
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_resource::<SandboxWorld>()
            .init_resource::<Selected>()
            .init_resource::<FormState>()
            .insert_resource(SavePath(Some(dir.join("sandbox.json"))))
            .add_message::<SaveLoad>()
            .add_systems(Startup, setup)
            .add_systems(Update, handle_save_load);
        app.update();
        let names_before = app.world().resource::<SandboxWorld>().names.clone();
        let date_before = app.world().resource::<SimClock>().days_since_j2000;
        app.world_mut().write_message(SaveLoad::Save);
        app.update();
        let saved: SandboxSave = crate::save::read(&dir.join("sandbox.json")).unwrap();
        assert_eq!(saved.bodies.len(), names_before.len());

        // Change things, then load.
        app.world_mut().resource_mut::<SimClock>().days_since_j2000 += 500.0;
        let gone = app.world().resource::<SandboxWorld>().entities[3];
        app.world_mut().despawn(gone);
        app.world_mut().resource_mut::<SandboxWorld>().remove(3);
        app.world_mut().write_message(SaveLoad::Load);
        app.update();
        app.update();
        let w = app.world().resource::<SandboxWorld>();
        assert_eq!(w.names, names_before);
        let moon = w.names.iter().position(|n| n == "Moon").unwrap();
        let earth = w.names.iter().position(|n| n == "Earth").unwrap();
        assert_eq!(w.parent_index(moon), Some(earth));
        assert_eq!(
            app.world().resource::<SimClock>().days_since_j2000,
            date_before
        );
        let count = app
            .world_mut()
            .query::<&BodyMarker>()
            .iter(app.world())
            .count();
        assert_eq!(
            count,
            names_before.len(),
            "old bodies despawned, saved ones spawned"
        );
        assert!(
            app.world()
                .resource::<FormState>()
                .save_status
                .as_deref()
                .unwrap_or("")
                .starts_with("Loaded")
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn selected_moon_is_drawn_precisely_in_real_sizes() {
        let mut app = App::new();
        app.insert_resource(SimClock::now())
            .insert_resource(SizeMode::True)
            .init_resource::<SandboxWorld>()
            .init_resource::<Selected>()
            .init_resource::<crate::scale::WorldOrigin>()
            .add_systems(Update, (update_origin, place_bodies).chain());
        let marker = |name: &str, r: f64| BodyMarker {
            name: name.into(),
            radius: 1.0,
            radius_km: r,
            builtin: true,
        };
        let earth = app
            .world_mut()
            .spawn((marker("Earth", 6378.0), Transform::default()))
            .id();
        let moon = app
            .world_mut()
            .spawn((marker("Moon", 1737.4), Transform::default()))
            .id();
        let earth_pos = DVec3::new(1.2345678e11, 3.0e6, -9.87654321e10);
        let offset = DVec3::new(3.1e8, 2.0e7, -2.2e8);
        {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            w.push(
                "Earth".into(),
                Body {
                    pos: earth_pos,
                    vel: DVec3::ZERO,
                    mass: 6e24,
                },
                earth,
                None,
                6378.0,
            );
            w.push(
                "Moon".into(),
                Body {
                    pos: earth_pos + offset,
                    vel: DVec3::ZERO,
                    mass: 7e22,
                },
                moon,
                Some(earth),
                1737.4,
            );
        }
        app.world_mut().resource_mut::<Selected>().0 = Some(moon);
        app.update();
        let pos = |e| app.world().get::<Transform>(e).unwrap().translation;
        let want = (offset / AU_M * AU_TO_WORLD).as_vec3();
        let got = pos(moon) - pos(earth);
        assert!(
            pos(earth).length() < 1e-3,
            "Earth drawn at the origin, at {}",
            pos(earth)
        );
        assert!(
            (got - want).length() / want.length() < 1e-5,
            "offset {got} vs {want}"
        );
    }

    #[test]
    fn escaped_moon_is_released() {
        let mut w = SandboxWorld::default();
        let b = |x: f64| Body {
            pos: DVec3::new(x, 0.0, 0.0),
            vel: DVec3::ZERO,
            mass: 1e22,
        };
        w.push("Jupiter".into(), b(0.0), ent(1), None, 71492.0);
        w.push("Io".into(), b(4.2e8), ent(2), Some(ent(1)), 1821.0);
        w.push("Europa".into(), b(0.2 * AU_M), ent(3), Some(ent(1)), 1560.0);
        w.release_escaped_moons();
        assert_eq!(w.parents, vec![None, Some(ent(1)), None]);
    }

    #[test]
    fn freed_moon_gets_a_trail_and_loses_its_parent_link() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.init_resource::<SandboxWorld>();
        let planet = app.world_mut().spawn(Trail::default()).id();
        let moon = app.world_mut().spawn(crate::scene::ParentBody(planet)).id();
        {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            let b = Body {
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                mass: 1.0,
            };
            w.push("Planet".into(), b, planet, None, 1.0);
            w.push("Moon".into(), b, moon, None, 1.0); // already freed in the world
        }
        app.world_mut().run_system_once(sync_free_moons).unwrap();
        assert!(app.world().get::<Trail>(moon).is_some());
        assert!(app.world().get::<crate::scene::ParentBody>(moon).is_none());
    }

    #[test]
    fn swallowing_the_sun_keeps_its_light() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.init_resource::<SandboxWorld>()
            .init_resource::<Selected>();
        let marker = |name: &str, r: f64| BodyMarker {
            name: name.into(),
            radius: 1.0,
            radius_km: r,
            builtin: name == "Sun",
        };
        let sun = app
            .world_mut()
            .spawn((marker("Sun", 696_000.0), Transform::default()))
            .id();
        let light = app
            .world_mut()
            .spawn((PointLight::default(), ChildOf(sun)))
            .id();
        let giant = app
            .world_mut()
            .spawn((marker("Giant", 900_000.0), Transform::default()))
            .id();
        {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            w.push(
                "Sun".into(),
                Body {
                    pos: DVec3::ZERO,
                    vel: DVec3::ZERO,
                    mass: 2e30,
                },
                sun,
                None,
                696_000.0,
            );
            w.push(
                "Giant".into(),
                Body {
                    pos: DVec3::new(1e9, 0.0, 0.0),
                    vel: DVec3::ZERO,
                    mass: 1e33,
                },
                giant,
                None,
                900_000.0,
            );
        }
        app.world_mut().run_system_once(resolve_collisions).unwrap();
        assert!(app.world().get_entity(sun).is_err(), "the Sun was absorbed");
        assert!(app.world().get_entity(light).is_ok(), "its light survives");
        assert_eq!(
            app.world().get::<ChildOf>(light).map(|c| c.parent()),
            Some(giant),
            "and shines from the survivor"
        );
    }

    #[test]
    fn full_sandbox_refuses_new_bodies() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_resource::<SandboxWorld>()
            .init_resource::<FormState>()
            .add_message::<AddBody>()
            .add_systems(Update, handle_add_body);
        {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            let b = Body {
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                mass: 1.0,
            };
            for i in 0..MAX_BODIES as u32 {
                w.push(format!("B{i}"), b, ent(1000 + i), None, 1.0);
            }
        }
        let (name, body, diameter_km) = validate_new_body(&earth_like()).unwrap();
        app.world_mut().write_message(AddBody {
            name,
            body,
            diameter_km,
            color: Color::WHITE,
        });
        app.update();
        assert_eq!(
            app.world().resource::<SandboxWorld>().bodies.len(),
            MAX_BODIES
        );
        let err = app
            .world()
            .resource::<FormState>()
            .error
            .clone()
            .unwrap_or_default();
        assert!(err.contains("full"), "{err}");
    }

    #[test]
    fn light_survives_a_chain_of_merges_in_one_step() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.init_resource::<SandboxWorld>()
            .init_resource::<Selected>();
        let marker = |name: &str| BodyMarker {
            name: name.into(),
            radius: 1.0,
            radius_km: 1.0,
            builtin: false,
        };
        let sun = app
            .world_mut()
            .spawn((marker("Sun"), Transform::default()))
            .id();
        let light = app
            .world_mut()
            .spawn((PointLight::default(), ChildOf(sun)))
            .id();
        let a = app
            .world_mut()
            .spawn((marker("A"), Transform::default()))
            .id();
        let b = app
            .world_mut()
            .spawn((marker("B"), Transform::default()))
            .id();
        {
            let mut w = app.world_mut().resource_mut::<SandboxWorld>();
            let body = |x: f64, m: f64| Body {
                pos: DVec3::new(x, 0.0, 0.0),
                vel: DVec3::ZERO,
                mass: m,
            };
            // The Sun touches A (heavier), and A touches B (heavier still).
            w.push("Sun".into(), body(0.0, 2e30), sun, None, 700_000.0);
            w.push("A".into(), body(1.0e9, 3e30), a, None, 700_000.0);
            w.push("B".into(), body(2.0e9, 1e31), b, None, 700_000.0);
        }
        app.world_mut().run_system_once(resolve_collisions).unwrap();
        assert!(
            app.world().get_entity(light).is_ok(),
            "the light survives both merges"
        );
        assert_eq!(
            app.world().get::<ChildOf>(light).map(|c| c.parent()),
            Some(b)
        );
    }

    #[test]
    fn a_passed_on_light_survives_save_and_load() {
        let dir =
            std::env::temp_dir().join(format!("solar-system-light-test-{}", std::process::id()));
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_resource::<SandboxWorld>()
            .init_resource::<Selected>()
            .init_resource::<FormState>()
            .insert_resource(SavePath(Some(dir.join("sandbox.json"))))
            .add_message::<SaveLoad>()
            .add_systems(Startup, setup)
            .add_systems(Update, handle_save_load);
        app.update();
        // Jupiter swallowed the Sun: the light now hangs on Jupiter and the Sun is gone.
        let (sun, jupiter) = {
            let w = app.world().resource::<SandboxWorld>();
            let at = |n: &str| w.entities[w.names.iter().position(|x| x == n).unwrap()];
            (at("Sun"), at("Jupiter"))
        };
        let light = app
            .world_mut()
            .query_filtered::<Entity, With<PointLight>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(jupiter).add_child(light);
        app.world_mut().despawn(sun);
        app.world_mut().resource_mut::<SandboxWorld>().remove(0);
        app.world_mut().write_message(SaveLoad::Save);
        app.update();
        app.world_mut().write_message(SaveLoad::Load);
        app.update();
        app.update();
        let lights: Vec<Entity> = app
            .world_mut()
            .query_filtered::<&ChildOf, With<PointLight>>()
            .iter(app.world())
            .map(|c| c.parent())
            .collect();
        assert_eq!(lights.len(), 1, "exactly one star light after loading");
        let holder = app.world().get::<BodyMarker>(lights[0]).unwrap();
        assert_eq!(holder.name, "Jupiter");
        std::fs::remove_dir_all(dir).ok();
    }

    fn system_with_ship() -> (Vec<Body>, Vec<f64>, crate::ship::Ship) {
        let sys = solar_system_with_moons(0.0);
        let bodies: Vec<Body> = sys.iter().map(|b| b.body).collect();
        let radii: Vec<f64> = sys
            .iter()
            .map(|b| radius_km(&b.name).unwrap() * 1000.0)
            .collect();
        let earth = sys.iter().position(|b| b.name == "Earth").unwrap();
        let ship = crate::ship::launch(&bodies, earth, 6378.0, crate::ship::ENGINES[0]);
        (bodies, radii, ship)
    }

    #[test]
    fn ship_stays_in_earth_orbit_for_a_day_in_the_full_system() {
        let (mut bodies, radii, mut ship) = system_with_ship();
        let earth = 3;
        let r0 = ship.pos.distance(bodies[earth].pos);
        for _ in 0..24 {
            let done = advance_with_ship(&mut bodies, &radii, Some(&mut ship), 3600.0);
            assert_eq!(done, 3600.0);
        }
        assert!(ship.crashed_into.is_none());
        let r = ship.pos.distance(bodies[earth].pos);
        assert!((r - r0).abs() / r0 < 0.01, "orbit radius {r0} -> {r}");
    }

    #[test]
    fn the_ship_does_not_move_the_planets() {
        let (mut with, radii, mut ship) = system_with_ship();
        let mut without = with.clone();
        // Far out, the ship doesn't shorten the steps, so any difference would be its pull.
        ship.pos = DVec3::new(0.0, 0.0, 1.0e3 * crate::physics::nbody::AU_M);
        for _ in 0..10 {
            advance_with_ship(&mut with, &radii, Some(&mut ship), 3600.0);
            advance_with_ship(&mut without, &radii, None, 3600.0);
        }
        assert_eq!(with, without);
    }

    #[test]
    fn time_runs_backwards_with_a_ship_too() {
        let (mut bodies, radii, mut ship) = system_with_ship();
        let start = ship.pos - bodies[3].pos;
        advance_with_ship(&mut bodies, &radii, Some(&mut ship), 7200.0);
        advance_with_ship(&mut bodies, &radii, Some(&mut ship), -7200.0);
        let back = ship.pos - bodies[3].pos;
        assert!(
            start.distance(back) < 100.0,
            "{} m off",
            start.distance(back)
        );
    }

    #[test]
    fn a_crash_stops_the_step_there() {
        let (mut bodies, radii, mut ship) = system_with_ship();
        ship.vel = bodies[3].vel; // dropped from orbit height with no sideways speed
        let done = advance_with_ship(&mut bodies, &radii, Some(&mut ship), 86_400.0);
        assert_eq!(ship.crashed_into, Some(3));
        assert!(done < 3600.0, "stopped at impact, {done} s in");
    }

    #[test]
    fn predicted_parking_orbit_closes_on_itself() {
        let (bodies, radii, ship) = system_with_ship();
        let earth = 3;
        let r = ship.pos.distance(bodies[earth].pos);
        let period = 2.0
            * std::f64::consts::PI
            * (r.powi(3) / (crate::physics::nbody::G * bodies[earth].mass)).sqrt();
        let p = predict_path(&bodies, &radii, &ship, earth, period, 200, 100_000);
        assert!(!p.crashed);
        assert_eq!(p.points.len(), 201, "start plus one point per sample");
        let (first, last) = (p.points[0], *p.points.last().unwrap());
        assert!(
            first.distance(last) / r < 0.01,
            "loop closes: {} m apart",
            first.distance(last)
        );
        // Halfway round it is on the far side of Earth.
        assert!(p.points[100].dot(first) < -0.9 * r * r);
    }

    #[test]
    fn predicted_fall_ends_in_a_crash() {
        let (bodies, radii, mut ship) = system_with_ship();
        ship.vel = bodies[3].vel;
        let p = predict_path(&bodies, &radii, &ship, 3, 86_400.0, 200, 100_000);
        assert!(p.crashed);
        let end = p.points.last().unwrap().length();
        assert!(end < 6378.0e3 + 50.0e3, "ends at the surface, {end} m");
    }

    #[test]
    fn prediction_respects_the_step_budget() {
        let (bodies, radii, ship) = system_with_ship();
        let p = predict_path(&bodies, &radii, &ship, 3, 365.0 * 86_400.0, 200, 50);
        assert!(
            p.points.len() < 200,
            "stopped early: {} points",
            p.points.len()
        );
    }

    #[test]
    fn a_crash_destroys_the_ship_and_says_what_it_hit() {
        let (bodies, radii, mut ship) = system_with_ship();
        let mut world = SandboxWorld::default();
        for (i, b) in bodies.iter().enumerate() {
            let name = solar_system_with_moons(0.0)[i].name.clone();
            world.push(name, *b, Entity::PLACEHOLDER, None, radii[i] / 1000.0);
        }
        ship.vel = bodies[3].vel;
        world.ship = Some(ship);
        let w = &mut world;
        advance_with_ship(&mut w.bodies, &radii, w.ship.as_mut(), 86_400.0);
        settle_crash(&mut world);
        assert!(world.ship.is_none());
        let wreck = world.wreck.unwrap();
        assert!(wreck.contains("Earth") && wreck.contains("km/s"), "{wreck}");
    }

    fn sun_and_comet(periapsis_au: f64) -> Vec<Body> {
        use crate::physics::nbody::G;
        let (m, ra, rp) = (1.989e30, AU_M, periapsis_au * AU_M);
        let va = (2.0 * G * m * rp / (ra * (ra + rp))).sqrt();
        vec![
            Body {
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                mass: m,
            },
            Body {
                pos: DVec3::new(ra, 0.0, 0.0),
                vel: DVec3::new(0.0, 0.0, -va),
                mass: 1e20,
            },
        ]
    }

    #[test]
    fn moons_stay_bound_for_a_year() {
        let sys = solar_system_with_moons(0.0);
        let idx = |n: &str| sys.iter().position(|b| b.name == n).unwrap();
        assert_eq!(sys[idx("Moon")].parent.as_deref(), Some("Earth"));
        let mut bodies: Vec<Body> = sys.iter().map(|b| b.body).collect();
        let (earth, moon, jup, io) = (idx("Earth"), idx("Moon"), idx("Jupiter"), idx("Io"));
        for _ in 0..365 {
            advance_bodies(&mut bodies, 86_400.0);
        }
        let em = bodies[earth].pos.distance(bodies[moon].pos) / 1000.0;
        assert!((350_000.0..420_000.0).contains(&em), "Earth–Moon {em} km");
        let ji = bodies[jup].pos.distance(bodies[io].pos) / 1000.0;
        assert!((410_000.0..435_000.0).contains(&ji), "Jupiter–Io {ji} km");
    }

    #[test]
    fn planet_and_moons_share_the_planets_orbit() {
        // The orbital elements describe the planet+moons barycentre, so that is what must
        // follow them; Earth itself is offset by the Moon's pull.
        let plain = solar_system_initial(0.0);
        let with = solar_system_with_moons(0.0);
        for planet in ["Earth", "Jupiter"] {
            let kepler = plain.iter().find(|(n, _)| n == planet).unwrap().1;
            let family: Vec<&Body> = with
                .iter()
                .filter(|b| b.name == planet || b.parent.as_deref() == Some(planet))
                .map(|b| &b.body)
                .collect();
            let m: f64 = family.iter().map(|b| b.mass).sum();
            let pos = family.iter().map(|b| b.pos * b.mass).sum::<DVec3>() / m;
            let vel = family.iter().map(|b| b.vel * b.mass).sum::<DVec3>() / m;
            assert!(
                pos.distance(kepler.pos) < 1.0,
                "{planet}: barycentre off by {} m",
                pos.distance(kepler.pos)
            );
            assert!(
                vel.distance(kepler.vel) < 1e-3,
                "{planet}: barycentre velocity off by {} m/s",
                vel.distance(kepler.vel)
            );
        }
    }

    #[test]
    fn system_with_moons_has_zero_momentum() {
        let p: DVec3 = solar_system_with_moons(0.0)
            .iter()
            .map(|b| b.body.vel * b.body.mass)
            .sum();
        assert!(p.length() < 1e20, "{p}");
    }

    #[test]
    fn removing_a_planet_frees_its_moons() {
        let mut w = SandboxWorld::default();
        let b = Body {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            mass: 1.0,
        };
        let (sun, earth, moon) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
            Entity::from_raw_u32(3).unwrap(),
        );
        w.push("Sun".into(), b, sun, None, 696_000.0);
        w.push("Earth".into(), b, earth, None, 6378.0);
        w.push("Moon".into(), b, moon, Some(earth), 1737.4);
        assert_eq!(w.parent_index(2), Some(1));
        w.remove(1);
        assert_eq!(w.names, vec!["Sun".to_string(), "Moon".to_string()]);
        assert_eq!(w.parents, vec![None, None]);
        assert_eq!(w.radii_km, vec![696_000.0, 1737.4]);
        assert_eq!(w.parent_index(1), None);
    }

    #[test]
    fn running_backwards_retraces_the_orbits() {
        let start: Vec<Body> = solar_system_with_moons(0.0)
            .iter()
            .map(|b| b.body)
            .collect();
        let mut bodies = start.clone();
        for _ in 0..30 {
            advance_bodies(&mut bodies, 86_400.0);
        }
        let mut back = 0.0;
        for _ in 0..30 {
            back += advance_bodies(&mut bodies, -86_400.0);
        }
        assert_eq!(back, -30.0 * 86_400.0);
        for (a, b) in start.iter().zip(&bodies) {
            assert!(
                a.pos.distance(b.pos) < 1_000.0,
                "{} m off",
                a.pos.distance(b.pos)
            );
        }
    }

    fn ent(i: u32) -> Entity {
        Entity::from_raw_u32(i).unwrap()
    }

    #[test]
    fn touching_bodies_merge_conserving_mass_and_momentum() {
        let mut w = SandboxWorld::default();
        let big = Body {
            pos: DVec3::ZERO,
            vel: DVec3::new(0.0, 0.0, 1000.0),
            mass: 6e24,
        };
        let small = Body {
            pos: DVec3::new(7.0e6, 0.0, 0.0),
            vel: DVec3::new(-5000.0, 0.0, 0.0),
            mass: 7e22,
        };
        w.push("Earth".into(), big, ent(1), None, 6378.0);
        w.push("Rock".into(), small, ent(2), None, 1737.0);
        let p_before = big.vel * big.mass + small.vel * small.mass;
        let merged = w.merge_collisions();
        assert_eq!(merged, vec![(ent(1), ent(2))]);
        assert_eq!(w.names, vec!["Earth".to_string()]);
        let b = w.bodies[0];
        assert_eq!(b.mass, 6e24 + 7e22);
        assert!((b.vel * b.mass - p_before).length() < 1e10);
        let r = (6378f64.powi(3) + 1737f64.powi(3)).cbrt();
        assert!((w.radii_km[0] - r).abs() < 1e-6);
    }

    #[test]
    fn bodies_apart_do_not_merge() {
        let mut w = SandboxWorld::default();
        let b = |x: f64| Body {
            pos: DVec3::new(x, 0.0, 0.0),
            vel: DVec3::ZERO,
            mass: 1e20,
        };
        w.push("A".into(), b(0.0), ent(1), None, 1000.0);
        w.push("B".into(), b(2.1e6), ent(2), None, 1000.0);
        assert!(w.merge_collisions().is_empty());
        assert_eq!(w.bodies.len(), 2);
    }

    #[test]
    fn fast_impactor_is_caught_mid_frame() {
        // 50 km/s at a 6378 km planet from 1e8 m away: a one-hour frame would pass straight through.
        let mut bodies = vec![
            Body {
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                mass: 6e24,
            },
            Body {
                pos: DVec3::new(1e8, 0.0, 0.0),
                vel: DVec3::new(-50_000.0, 0.0, 0.0),
                mass: 1e15,
            },
        ];
        let radii_m = [6.378e6, 1e3];
        let done = advance_with_contacts(&mut bodies, &radii_m, 3600.0);
        assert!(done < 3600.0, "stopped at contact");
        let d = bodies[0].pos.distance(bodies[1].pos);
        assert!(d <= 6.378e6 + 1e3 && d > 5.0e6, "contact distance {d}");
    }

    #[test]
    fn close_flyby_conserves_energy() {
        use crate::physics::nbody::total_energy;
        // Grazes the Sun at 0.005 AU (~600 km/s at periapsis) a few times in a year.
        let mut b = sun_and_comet(0.005);
        let e0 = total_energy(&b);
        for _ in 0..365 {
            advance_bodies(&mut b, 86_400.0);
        }
        let rel = ((total_energy(&b) - e0) / e0).abs();
        assert!(rel < 1e-3, "relative energy drift {rel}");
    }

    #[test]
    fn advance_covers_the_whole_frame() {
        let mut b = sun_and_comet(0.9);
        assert_eq!(advance_bodies(&mut b, 10_000.0), 10_000.0);
        assert_eq!(advance_bodies(&mut b, 0.0), 0.0);
    }

    #[test]
    fn entering_sandbox_clears_form_error() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.insert_resource(FormState {
            error: Some("Mass must be a number".into()),
            ..default()
        });
        app.world_mut().run_system_once(reset_form).unwrap();
        assert!(app.world().resource::<FormState>().error.is_none());
    }

    #[test]
    fn sandbox_cleanup_on_reenter() {
        use crate::app::{AppState, AppStatePlugin};
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            AssetPlugin::default(),
            bevy::gizmos::GizmoPlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Selected>()
        .init_resource::<SizeMode>()
        .init_resource::<WorldOrigin>()
        .add_plugins((AppStatePlugin, SandboxPlugin));
        let start = 10 + SANDBOX_MOONS.len();
        let go = |app: &mut App, s: AppState| {
            app.world_mut().resource_mut::<NextState<AppState>>().set(s);
            app.update();
            app.update();
        };
        let count = |app: &mut App| {
            app.world_mut()
                .query::<&BodyMarker>()
                .iter(app.world())
                .count()
        };
        go(&mut app, AppState::Sandbox);
        assert_eq!(count(&mut app), start);
        app.world_mut().write_message(AddBody {
            name: "Extra".into(),
            body: Body {
                pos: DVec3::new(AU_M * 2.0, 0.0, 0.0),
                vel: DVec3::ZERO,
                mass: 1e24,
            },
            diameter_km: 1000.0,
            color: Color::WHITE,
        });
        app.update();
        assert_eq!(count(&mut app), start + 1);
        go(&mut app, AppState::Menu);
        assert_eq!(count(&mut app), 0, "bodies despawned on leaving");
        assert!(app.world().resource::<SandboxWorld>().bodies.is_empty());
        go(&mut app, AppState::Sandbox);
        assert_eq!(
            count(&mut app),
            start,
            "fresh solar system, added body gone"
        );
        assert_eq!(app.world().resource::<SandboxWorld>().bodies.len(), start);
    }

    #[test]
    fn validate_new_body_rejects() {
        let cases: [fn(&mut NewBodyForm); 11] = [
            // Bigger than a save file can hold.
            |f| f.diameter_km = "3e9".into(),
            |f| f.name = "  ".into(),
            |f| f.mass_kg = "0".into(),
            |f| f.diameter_km = "-1".into(),
            |f| f.mass_kg = "abc".into(),
            |f| f.pos_au[1] = "".into(),
            |f| f.vel_kms[2] = "inf".into(),
            // Finite as typed, but overflow (or go faster than light) once converted to SI.
            |f| f.pos_au[0] = "1e300".into(),
            |f| f.vel_kms[0] = "1e306".into(),
            |f| f.vel_kms[1] = "300000".into(),
            |f| f.mass_kg = "1e300".into(),
        ];
        for (i, break_it) in cases.iter().enumerate() {
            let mut form = earth_like();
            break_it(&mut form);
            assert!(
                validate_new_body(&form).is_err(),
                "case {i} should be rejected: {form:?}"
            );
        }
    }
}
