//! Explorer mode: the real planets placed by date from JPL Keplerian elements.

use crate::app::AppState;
use crate::physics::kepler::{
    date_from_days, days_since_j2000, heliocentric_position, orbital_period_days,
};
use crate::physics::moons::{MoonElements, moon_table};
use crate::physics::planets::{KeplerElements, planet_table};
use crate::scale::{AU_TO_WORLD, SizeMode, WorldOrigin, display_radius};
use crate::scene::{
    BodyMarker, BodySpawner, LineColor, body_rotation, default_color, moon_world_offset, radius_km,
};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use chrono::{NaiveDate, Utc};

/// Slowest and fastest simulation speeds, in days per real second.
/// Slowest time rate: real time (1 second per second), for flying the ship.
pub const MIN_RATE: f64 = 1.0 / 86_400.0;
pub const MAX_RATE: f64 = 365.25;
/// Points in each closed orbit line.
const ORBIT_POINTS: usize = 360;
/// Orbit lines are rebuilt when the date has moved this far (elements drift slowly).
const ORBIT_REFRESH_DAYS: f64 = 3652.5;

/// Simulation date and speed, shared by Explorer and Sandbox.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct SimClock {
    pub days_since_j2000: f64,
    pub days_per_sec: f64,
    pub paused: bool,
    /// Time runs backwards.
    pub reverse: bool,
}

/// Move the clock forward by `dt_secs` of real time.
pub fn advance(clock: &mut SimClock, dt_secs: f64) {
    if !clock.paused {
        let sign = if clock.reverse { -1.0 } else { 1.0 };
        clock.days_since_j2000 += sign * clock.days_per_sec * dt_secs;
    }
}

/// Whether the date lies in the JPL elements' fitted range, 3000 BC to 3000 AD.
pub fn in_valid_range(days_since_j2000: f64) -> bool {
    (VALID_FROM_DAYS..=VALID_TO_DAYS).contains(&days_since_j2000)
}

/// 3000 BC and 3000 AD as days since J2000 (5000 and 1000 Julian years).
const VALID_FROM_DAYS: f64 = -1_826_250.0;
const VALID_TO_DAYS: f64 = 365_250.0;

/// Parse `YYYY-MM-DD` (midnight UTC) or `YYYY-MM-DD HH:MM` (UTC) into days since J2000.
pub fn parse_date(text: &str) -> Option<f64> {
    let text = text.trim();
    let when = match chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M") {
        Ok(t) => t,
        Err(_) => NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .ok()?
            .and_hms_opt(0, 0, 0)?,
    };
    Some(days_since_j2000(when.and_utc()))
}

/// A time rate for people: "1 s/s", "10 min/s", "6.0 h/s", "1.0 days/s".
pub fn format_rate(days_per_sec: f64) -> String {
    let secs = days_per_sec * 86_400.0;
    if secs < 60.0 {
        format!("{secs:.0} s/s")
    } else if secs < 3600.0 {
        format!("{:.0} min/s", secs / 60.0)
    } else if secs < 86_400.0 {
        format!("{:.1} h/s", secs / 3600.0)
    } else {
        format!("{days_per_sec:.1} days/s")
    }
}

/// Read back what `format_rate` shows (a bare number is days per second).
pub fn parse_rate(text: &str) -> Option<f64> {
    let mut parts = text.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let days = match parts.next() {
        None | Some("days/s") | Some("d/s") => value,
        Some("h/s") => value / 24.0,
        Some("min/s") => value / 1440.0,
        Some("s/s") => value / 86_400.0,
        Some(_) => return None,
    };
    (days > 0.0 && parts.next().is_none()).then_some(days)
}

impl SimClock {
    /// Today (UTC) at 1 day per second, running.
    pub fn now() -> Self {
        SimClock {
            days_since_j2000: days_since_j2000(Utc::now()),
            days_per_sec: 1.0,
            paused: false,
            reverse: false,
        }
    }
}

/// A planet whose position comes from its Keplerian elements.
#[derive(Component)]
struct KeplerBody(&'static KeplerElements);

/// Cached closed orbit line in world coordinates.
#[derive(Component, Default)]
struct OrbitPath {
    /// World units, full precision (re-centred on the origin when drawn).
    points: Vec<crate::physics::DVec3>,
    computed_at: f64,
}

/// Text in the "Go to date" box, and whether the last attempt failed.
#[derive(Resource, Default)]
struct DateInput {
    text: String,
    invalid: bool,
}

/// Jump to the typed date (then clear the field), or flag it as invalid.
fn go_to(input: &mut DateInput, clock: &mut SimClock) {
    match parse_date(&input.text) {
        Some(d) => {
            clock.days_since_j2000 = d;
            input.text.clear();
        }
        None => input.invalid = true,
    }
}

/// Speed to apply once a mode has started (from the `--speed N` flag).
#[derive(Resource)]
pub struct StartSpeed(pub f64);

fn apply_start_speed(
    mut commands: Commands,
    speed: Option<Res<StartSpeed>>,
    mut clock: ResMut<SimClock>,
) {
    if let Some(speed) = speed {
        clock.days_per_sec = speed.0.clamp(MIN_RATE, MAX_RATE);
        commands.remove_resource::<StartSpeed>();
    }
}

pub struct ExplorerPlugin;

impl Plugin for ExplorerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(SimClock::now())
            .init_resource::<DateInput>()
            .add_systems(OnEnter(AppState::Explorer), setup)
            .add_systems(
                Update,
                (
                    tick_clock,
                    update_origin,
                    place_planets,
                    place_moons,
                    draw_orbits,
                    draw_moon_orbits,
                )
                    .chain()
                    .run_if(in_state(AppState::Explorer)),
            )
            .add_systems(
                Update,
                apply_start_speed.run_if(not(in_state(AppState::Menu))),
            )
            .add_systems(
                EguiPrimaryContextPass,
                time_bar.run_if(in_state(AppState::Explorer)),
            );
    }
}

fn setup(mut spawner: BodySpawner, mut date_input: ResMut<DateInput>) {
    spawner.commands.insert_resource(SimClock::now());
    *date_input = DateInput::default();

    let sun = spawner.spawn(
        "Sun",
        radius_km("Sun").unwrap_or(696_000.0),
        default_color("Sun"),
    );
    spawner
        .commands
        .entity(sun)
        .insert(DespawnOnExit(AppState::Explorer));

    let mut planets = std::collections::HashMap::new();
    for (name, elements) in planet_table() {
        let e = spawner.spawn(name, radius_km(name).unwrap_or(3000.0), default_color(name));
        spawner.commands.entity(e).insert((
            KeplerBody(elements),
            OrbitPath {
                points: Vec::new(),
                computed_at: f64::NAN,
            },
            DespawnOnExit(AppState::Explorer),
        ));
        planets.insert(*name, e);
    }
    for m in moon_table() {
        let Some(&parent) = planets.get(m.parent) else {
            continue;
        };
        let e = spawner.spawn(m.name, m.radius_km, default_color(m.name));
        spawner.commands.entity(e).insert((
            MoonOf {
                parent,
                elements: m,
            },
            crate::scene::ParentBody(parent),
            DespawnOnExit(AppState::Explorer),
        ));
    }
}

/// A moon placed analytically around its planet's entity.
#[derive(Component)]
struct MoonOf {
    parent: Entity,
    elements: &'static MoonElements,
}

/// Points in each moon orbit line.
const MOON_ORBIT_POINTS: usize = 96;

fn place_moons(
    clock: Res<SimClock>,
    mode: Res<SizeMode>,
    planets: Query<(&Transform, &BodyMarker), Without<MoonOf>>,
    mut moons: Query<(&MoonOf, &BodyMarker, &mut Transform)>,
) {
    let d = clock.days_since_j2000;
    for (moon, marker, mut t) in &mut moons {
        let Ok((parent_t, parent)) = planets.get(moon.parent) else {
            continue;
        };
        let parent_r = display_radius(parent.radius_km, false, *mode);
        let offset = moon_world_offset(moon.elements, d, parent.radius_km, parent_r, *mode);
        t.translation = parent_t.translation + offset;
        // Tidally locked: the near side always faces the planet.
        t.rotation = crate::scene::tidal_rotation(&marker.name, -offset);
    }
}

fn draw_moon_orbits(
    clock: Res<SimClock>,
    mode: Res<SizeMode>,
    mut gizmos: Gizmos,
    planets: Query<(&Transform, &BodyMarker), Without<MoonOf>>,
    moons: Query<(&MoonOf, &LineColor)>,
) {
    let d = clock.days_since_j2000;
    for (moon, color) in &moons {
        let Ok((parent_t, parent)) = planets.get(moon.parent) else {
            continue;
        };
        let parent_r = display_radius(parent.radius_km, false, *mode);
        let period = 360.0 / moon.elements.n_deg_day;
        let points = (0..=MOON_ORBIT_POINTS).map(|i| {
            let t = d + period * i as f64 / MOON_ORBIT_POINTS as f64;
            parent_t.translation
                + moon_world_offset(moon.elements, t, parent.radius_km, parent_r, *mode)
        });
        gizmos.linestrip(points, color.0.with_alpha(0.35));
    }
}

/// Space pauses, T reverses time (ignored while typing).
pub fn clock_keys(
    keys: Res<ButtonInput<KeyCode>>,
    typing: Res<crate::app::TextInputFocused>,
    clock: Option<ResMut<SimClock>>,
) {
    let Some(mut clock) = clock else { return };
    if typing.0 {
        return;
    }
    if keys.just_pressed(KeyCode::Space) {
        clock.paused = !clock.paused;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        clock.reverse = !clock.reverse;
    }
}

/// Reverse, play/pause and speed controls, shared by both modes' time bars.
pub fn playback_controls(ui: &mut egui::Ui, clock: &mut SimClock) {
    let reverse = egui::Button::new(if clock.reverse {
        "⏪ Reverse"
    } else {
        "⏩ Forward"
    })
    .selected(clock.reverse);
    if ui
        .add(reverse)
        .on_hover_text("T: run time backwards")
        .clicked()
    {
        clock.reverse = !clock.reverse;
    }
    let label = if clock.paused {
        "▶ Play"
    } else {
        "⏸ Pause"
    };
    if ui.button(label).on_hover_text("Space").clicked() {
        clock.paused = !clock.paused;
    }
    ui.add(
        egui::Slider::new(&mut clock.days_per_sec, MIN_RATE..=MAX_RATE)
            .logarithmic(true)
            .custom_formatter(|v, _| format_rate(v))
            .custom_parser(parse_rate),
    );
}

/// Centre the drawn world on the selected body (its planet, for a moon).
fn update_origin(
    clock: Res<SimClock>,
    selected: Res<crate::scene::Selected>,
    planets: Query<&KeplerBody>,
    moons: Query<&MoonOf>,
    mut origin: ResMut<WorldOrigin>,
    belt: Option<ResMut<crate::belt::BeltCenter>>,
) {
    // The Sun sits at the true origin, so the belt circles it there.
    if let Some(mut belt) = belt {
        belt.set_if_neq(crate::belt::BeltCenter(Some(crate::physics::DVec3::ZERO)));
    }
    let anchor = selected
        .0
        .map(|e| moons.get(e).map_or(e, |m| m.parent))
        .and_then(|e| planets.get(e).ok());
    let new = anchor.map_or(crate::physics::DVec3::ZERO, |k| {
        heliocentric_position(k.0, clock.days_since_j2000) * AU_TO_WORLD
    });
    origin.set_if_neq(WorldOrigin(new));
}

fn tick_clock(time: Res<Time>, mut clock: ResMut<SimClock>) {
    advance(&mut clock, time.delta_secs_f64());
}

/// Position in world units, full precision (before re-centring on the origin).
fn to_world_f64(au: crate::physics::DVec3) -> crate::physics::DVec3 {
    au * AU_TO_WORLD
}

/// Bodies without an orbit of their own (the Sun).
type FixedBodies = (Without<KeplerBody>, Without<MoonOf>);

fn place_planets(
    clock: Res<SimClock>,
    origin: Res<WorldOrigin>,
    mut planets: Query<(&KeplerBody, &BodyMarker, &mut Transform)>,
    mut sun: Query<(&BodyMarker, &mut Transform), FixedBodies>,
) {
    let d = clock.days_since_j2000;
    // The Sun sits at the true origin, so it is drawn at minus the re-centring offset.
    for (marker, mut transform) in &mut sun {
        if marker.builtin && marker.name == "Sun" {
            transform.translation = (-origin.0).as_vec3();
            transform.rotation = body_rotation("Sun", d);
        }
    }
    for (body, marker, mut transform) in &mut planets {
        transform.translation =
            (to_world_f64(heliocentric_position(body.0, d)) - origin.0).as_vec3();
        transform.rotation = body_rotation(&marker.name, d);
    }
}

fn draw_orbits(
    clock: Res<SimClock>,
    origin: Res<WorldOrigin>,
    mut gizmos: Gizmos,
    mut paths: Query<(&KeplerBody, &LineColor, &mut OrbitPath)>,
) {
    let d = clock.days_since_j2000;
    for (body, color, mut path) in &mut paths {
        if path.points.is_empty() || (d - path.computed_at).abs() > ORBIT_REFRESH_DAYS {
            let period = orbital_period_days(body.0.elements[0]);
            path.points = (0..=ORBIT_POINTS)
                .map(|i| {
                    to_world_f64(heliocentric_position(
                        body.0,
                        d + period * i as f64 / ORBIT_POINTS as f64,
                    ))
                })
                .collect();
            path.computed_at = d;
        }
        let points = path.points.iter().map(|p| (*p - origin.0).as_vec3());
        gizmos.linestrip(points, color.0.with_alpha(0.6));
    }
}

fn time_bar(
    mut contexts: EguiContexts,
    mut clock: ResMut<SimClock>,
    mut input: ResMut<DateInput>,
    mut size_mode: ResMut<crate::scale::SizeMode>,
    mut view: ResMut<crate::ui::ViewOptions>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let input = &mut *input;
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
                playback_controls(ui, &mut clock);
                if ui.button("Today").clicked() {
                    clock.days_since_j2000 = days_since_j2000(Utc::now());
                }
                ui.separator();
                crate::ui::view_controls(ui, &mut size_mode, &mut view);
                ui.separator();
                ui.label("Go to");
                let invalid_before = input.invalid;
                let mut edit = egui::TextEdit::singleline(&mut input.text)
                    .hint_text("YYYY-MM-DD [HH:MM]")
                    .desired_width(96.0);
                if invalid_before {
                    edit = edit.text_color(egui::Color32::from_rgb(255, 110, 110));
                }
                let response = ui.add_sized([128.0, 20.0], edit);
                if response.changed() {
                    input.invalid = false;
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go_to(input, &mut clock);
                }
                if input.invalid {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 110, 110),
                        "Use YYYY-MM-DD or YYYY-MM-DD HH:MM (UTC)",
                    );
                }
                if !in_valid_range(clock.days_since_j2000) {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 190, 90),
                        "⚠ Approximate: outside 3000 BC–3000 AD",
                    )
                    .on_hover_text("The JPL orbital elements are fitted for 3000 BC to 3000 AD.");
                }
            });
        });
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn go_to_clears_the_field_after_a_jump() {
        let mut clock = SimClock::now();
        let mut input = DateInput {
            text: "2030-06-01".into(),
            invalid: false,
        };
        go_to(&mut input, &mut clock);
        assert_eq!(
            date_from_days(clock.days_since_j2000)
                .format("%Y-%m-%d")
                .to_string(),
            "2030-06-01"
        );
        assert!(input.text.is_empty(), "ready for the next date");
        input.text = "garbage".into();
        go_to(&mut input, &mut clock);
        assert!(input.invalid);
        assert_eq!(input.text, "garbage", "a bad date stays so it can be fixed");
    }

    #[test]
    fn sun_moves_with_the_origin() {
        use crate::scene::Selected;
        let mut app = App::new();
        app.insert_resource(SimClock {
            days_since_j2000: 9000.0,
            days_per_sec: 1.0,
            paused: true,
            reverse: false,
        })
        .init_resource::<Selected>()
        .init_resource::<WorldOrigin>()
        .add_systems(Update, (update_origin, place_planets).chain());
        let marker = |name: &str| BodyMarker {
            name: name.into(),
            radius: 1.0,
            radius_km: 1.0,
            builtin: true,
        };
        let sun = app
            .world_mut()
            .spawn((marker("Sun"), Transform::default()))
            .id();
        let mars_el = &planet_table().iter().find(|(n, _)| *n == "Mars").unwrap().1;
        let mars = app
            .world_mut()
            .spawn((KeplerBody(mars_el), marker("Mars"), Transform::default()))
            .id();
        app.world_mut().resource_mut::<Selected>().0 = Some(mars);
        app.update();
        let origin = app.world().resource::<WorldOrigin>().0;
        assert!(origin.length() > 100.0);
        let sun_at = app.world().get::<Transform>(sun).unwrap().translation;
        assert!(
            (sun_at + origin.as_vec3()).length() < 1e-3,
            "Sun drawn at {sun_at}, origin {origin}"
        );
    }

    #[test]
    fn selected_moon_is_placed_precisely_in_real_sizes() {
        use crate::physics::moons::moon;
        use crate::scene::Selected;
        let d = 9000.0;
        let mut app = App::new();
        app.insert_resource(SimClock {
            days_since_j2000: d,
            days_per_sec: 1.0,
            paused: true,
            reverse: false,
        })
        .insert_resource(SizeMode::True)
        .init_resource::<Selected>()
        .init_resource::<WorldOrigin>()
        .add_systems(Update, (update_origin, place_planets, place_moons).chain());
        let mars_el = &planet_table().iter().find(|(n, _)| *n == "Mars").unwrap().1;
        let marker = |name: &str, r: f64| BodyMarker {
            name: name.into(),
            radius: 1.0,
            radius_km: r,
            builtin: true,
        };
        let mars = app
            .world_mut()
            .spawn((
                KeplerBody(mars_el),
                marker("Mars", 3396.0),
                Transform::default(),
            ))
            .id();
        let phobos_el = moon("Phobos").unwrap();
        let phobos = app
            .world_mut()
            .spawn((
                MoonOf {
                    parent: mars,
                    elements: phobos_el,
                },
                marker("Phobos", 11.27),
                Transform::default(),
            ))
            .id();
        app.world_mut().resource_mut::<Selected>().0 = Some(phobos);
        app.update();
        app.update();
        let pos = |e| app.world().get::<Transform>(e).unwrap().translation;
        let got = pos(phobos) - pos(mars);
        let want = moon_world_offset(
            phobos_el,
            d,
            3396.0,
            display_radius(3396.0, false, SizeMode::True),
            SizeMode::True,
        );
        assert!(
            pos(phobos).length() < 0.1,
            "Phobos drawn near the origin, at {}",
            pos(phobos)
        );
        assert!(
            (got - want).length() / want.length() < 1e-5,
            "offset {got} vs {want}"
        );
    }

    #[test]
    fn space_pauses_and_t_reverses_unless_typing() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::app::TextInputFocused>()
            .insert_resource(SimClock::now())
            .add_systems(Update, clock_keys);
        let press = |app: &mut App, k: KeyCode| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(k);
            app.update();
        };
        press(&mut app, KeyCode::Space);
        press(&mut app, KeyCode::KeyT);
        let c = *app.world().resource::<SimClock>();
        assert!(c.paused && c.reverse);
        app.world_mut()
            .resource_mut::<crate::app::TextInputFocused>()
            .0 = true;
        press(&mut app, KeyCode::Space);
        assert!(
            app.world().resource::<SimClock>().paused,
            "typing a space must not unpause"
        );
    }

    #[test]
    fn reversed_clock_runs_backwards() {
        let mut c = SimClock {
            days_since_j2000: 100.0,
            days_per_sec: 10.0,
            paused: false,
            reverse: true,
        };
        advance(&mut c, 0.5);
        assert_eq!(c.days_since_j2000, 95.0);
    }

    use super::*;

    #[test]
    fn validity_range_of_jpl_elements() {
        assert!(in_valid_range(0.0));
        assert!(in_valid_range(365_000.0));
        assert!(!in_valid_range(400_000.0));
        assert!(!in_valid_range(-2_000_000.0));
    }

    #[test]
    fn rates_read_naturally_and_round_trip() {
        assert_eq!(format_rate(MIN_RATE), "1 s/s");
        assert_eq!(format_rate(60.0 / 86_400.0), "1 min/s");
        assert_eq!(format_rate(600.0 / 86_400.0), "10 min/s");
        assert_eq!(format_rate(1.0 / 4.0), "6.0 h/s");
        assert_eq!(format_rate(1.0), "1.0 days/s");
        assert_eq!(format_rate(MAX_RATE), "365.2 days/s");
        for rate in [MIN_RATE, 60.0 / 86_400.0, 0.25, 1.0, 30.0] {
            let back = parse_rate(&format_rate(rate)).unwrap();
            assert!((back - rate).abs() / rate < 1e-9, "{rate} -> {back}");
        }
        assert_eq!(parse_rate("2"), Some(2.0));
        assert_eq!(parse_rate("fast"), None);
        const { assert!(MIN_RATE * 86_400.0 == 1.0, "slowest is real time") };
    }

    #[test]
    fn parse_date_valid_and_invalid() {
        assert_eq!(parse_date("2000-01-02"), Some(0.5));
        assert_eq!(parse_date(" 2000-01-02 "), Some(0.5));
        assert_eq!(parse_date("2000-13-01"), None);
        assert_eq!(parse_date("tomorrow"), None);
        // An optional UTC time of day.
        assert_eq!(parse_date("2000-01-02 12:00"), Some(1.0));
        assert_eq!(parse_date("2000-01-02 06:00"), Some(0.75));
        assert_eq!(parse_date("2000-01-02 25:00"), None);
    }

    fn clock() -> SimClock {
        SimClock {
            days_since_j2000: 100.0,
            days_per_sec: 10.0,
            paused: false,
            reverse: false,
        }
    }

    #[test]
    fn advance_respects_pause() {
        let mut c = SimClock {
            paused: true,
            ..clock()
        };
        advance(&mut c, 0.5);
        assert_eq!(c.days_since_j2000, 100.0);
    }

    #[test]
    fn advance_scales_by_rate() {
        let mut c = clock();
        advance(&mut c, 0.5);
        assert_eq!(c.days_since_j2000, 105.0);
    }
}
