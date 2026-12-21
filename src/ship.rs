//! A flyable spaceship for Sandbox: a test particle under the real gravity of every body,
//! with an engine that obeys the rocket equation. Its own pull on the planets is ignored.

use crate::physics::DVec3;
use crate::physics::nbody::{Body, G};
use bevy::math::DQuat;

/// Standard gravity, for specific impulse.
pub const G0: f64 = 9.806_65;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Engine {
    pub name: &'static str,
    pub thrust_n: f64,
    /// Specific impulse, seconds: exhaust speed is `isp_s × G0`.
    pub isp_s: f64,
    pub dry_kg: f64,
    pub fuel_kg: f64,
}

pub const ENGINES: [Engine; 2] = [
    // A realistic upper stage: about 7 km/s of Δv, a quarter-hour of burning.
    Engine {
        name: "Chemical rocket",
        thrust_n: 100e3,
        isp_s: 450.0,
        dry_kg: 5_000.0,
        fuel_kg: 20_000.0,
    },
    // Science fiction: a fusion torch that pushes at ~1.5 g for days.
    Engine {
        name: "Fusion torch",
        thrust_n: 300e3,
        isp_s: 1.0e6,
        dry_kg: 10_000.0,
        fuel_kg: 10_000.0,
    },
];

#[derive(Clone, Debug, PartialEq)]
pub struct Ship {
    pub pos: DVec3,
    pub vel: DVec3,
    /// Nose along local −Z (Bevy's forward).
    pub orientation: DQuat,
    pub engine: Engine,
    pub fuel_kg: f64,
    /// 0 (off) to 1 (full).
    pub throttle: f64,
    /// Index of the body it hit, once crashed.
    pub crashed_into: Option<usize>,
}

impl Ship {
    pub fn mass(&self) -> f64 {
        self.engine.dry_kg + self.fuel_kg
    }

    pub fn forward(&self) -> DVec3 {
        self.orientation * DVec3::NEG_Z
    }

    /// Δv left if all remaining fuel is burned (rocket equation).
    pub fn delta_v_left(&self) -> f64 {
        self.engine.isp_s * G0 * (self.mass() / self.engine.dry_kg).ln()
    }

    pub fn is_thrusting(&self) -> bool {
        self.throttle > 0.0 && self.fuel_kg > 0.0
    }
}

/// Unsoftened gravitational acceleration at `pos` (m/s²).
pub fn gravity(pos: DVec3, bodies: &[Body]) -> DVec3 {
    bodies
        .iter()
        .map(|b| {
            let d = b.pos - pos;
            let r2 = d.length_squared();
            if r2 > 0.0 {
                d * (G * b.mass / (r2 * r2.sqrt()))
            } else {
                DVec3::ZERO
            }
        })
        .sum()
}

/// Fraction of the shortest free-fall or crossing time used as the step.
const SHIP_ETA: f64 = 0.01;
/// Longest ship step, and the longest while the engine runs (so turning stays smooth).
const SHIP_MAX_DT: f64 = 3600.0;
const SHIP_MAX_BURN_DT: f64 = 10.0;

/// Largest stable step for the ship near these bodies, seconds.
pub fn ship_dt(ship: &Ship, bodies: &[Body]) -> f64 {
    let mut dt = SHIP_MAX_DT;
    for b in bodies {
        let r = b.pos.distance(ship.pos).max(1.0);
        let free_fall = (r * r * r / (G * b.mass)).sqrt();
        let speed = (ship.vel - b.vel).length();
        let crossing = if speed > 0.0 {
            r / speed
        } else {
            f64::INFINITY
        };
        dt = dt.min(SHIP_ETA * free_fall.min(crossing));
    }
    if ship.is_thrusting() {
        dt = dt.min(SHIP_MAX_BURN_DT);
    }
    dt.max(0.01)
}

/// Advance the ship by `dt` while the bodies move from `before` to `after` (same order),
/// burning fuel at the current throttle; flags a crash into any body (`radii_m`).
pub fn step_ship(ship: &mut Ship, before: &[Body], after: &[Body], radii_m: &[f64], dt: f64) {
    if ship.crashed_into.is_some() {
        return;
    }
    // Engine: the exact rocket-equation Δv for the fuel burned this step (dt runs either
    // way in time; the burn only forward).
    let mut dv = DVec3::ZERO;
    if ship.is_thrusting() && dt > 0.0 {
        let mass_flow = ship.engine.thrust_n * ship.throttle / (ship.engine.isp_s * G0);
        let burned = (mass_flow * dt).min(ship.fuel_kg);
        let m0 = ship.mass();
        ship.fuel_kg = if burned >= ship.fuel_kg {
            0.0
        } else {
            ship.fuel_kg - burned
        };
        dv = ship.forward() * ship.engine.isp_s * G0 * (m0 / ship.mass()).ln();
    }
    // Velocity Verlet in the field of the bodies before and after their own step.
    ship.vel += gravity(ship.pos, before) * (0.5 * dt) + dv * 0.5;
    ship.pos += ship.vel * dt;
    ship.vel += gravity(ship.pos, after) * (0.5 * dt) + dv * 0.5;
    ship.crashed_into = after
        .iter()
        .zip(radii_m)
        .position(|(b, r)| b.pos.distance(ship.pos) < *r);
}

/// A ship in a low circular orbit around body `i`, nose prograde.
pub fn launch(bodies: &[Body], i: usize, radius_km: f64, engine: Engine) -> Ship {
    let body = bodies[i];
    let r = (radius_km + parking_altitude_km(radius_km)) * 1000.0;
    let speed = (G * body.mass / r).sqrt();
    // Prograde: counter-clockwise seen from above the ecliptic (+Y), like the planets.
    let mut ship = Ship {
        pos: body.pos + DVec3::new(r, 0.0, 0.0),
        vel: body.vel + DVec3::new(0.0, 0.0, -speed),
        orientation: DQuat::IDENTITY,
        engine,
        fuel_kg: engine.fuel_kg,
        throttle: 0.0,
        crashed_into: None,
    };
    point_along(&mut ship, DVec3::new(0.0, 0.0, -1.0));
    ship
}

/// Orbit height above `radius_km` used by `launch`.
pub fn parking_altitude_km(radius_km: f64) -> f64 {
    (0.06 * radius_km).max(200.0)
}

/// The body whose sphere of influence the ship is in (the smallest one containing it);
/// moons' spheres are measured against their planet (`parents`), others against the
/// heaviest body.
pub fn dominant_body(pos: DVec3, bodies: &[Body], parents: &[Option<usize>]) -> usize {
    let Some(heaviest) =
        (0..bodies.len()).max_by(|&a, &b| bodies[a].mass.total_cmp(&bodies[b].mass))
    else {
        return 0;
    };
    let mut best = (heaviest, f64::INFINITY);
    for (i, b) in bodies.iter().enumerate() {
        if i == heaviest {
            continue;
        }
        let reference = parents.get(i).copied().flatten().unwrap_or(heaviest);
        let anchor = bodies[reference];
        if anchor.mass <= b.mass {
            continue;
        }
        let soi = b.pos.distance(anchor.pos) * (b.mass / anchor.mass).powf(0.4);
        if b.pos.distance(pos) < soi && soi < best.1 {
            best = (i, soi);
        }
    }
    best.0
}

/// Two-body orbit of the ship about one body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub periapsis_m: f64,
    /// `None` on an escape trajectory.
    pub apoapsis_m: Option<f64>,
    pub eccentricity: f64,
}

pub fn orbit_about(pos: DVec3, vel: DVec3, body: &Body) -> Orbit {
    let mu = G * body.mass;
    let r = pos - body.pos;
    let v = vel - body.vel;
    let rl = r.length();
    // Eccentricity vector: exact zero for a circle (no cancellation).
    let e_vec = (r * (v.length_squared() - mu / rl) - v * r.dot(v)) / mu;
    let e = e_vec.length();
    let h2 = r.cross(v).length_squared();
    let semi_latus = h2 / mu;
    let periapsis_m = semi_latus / (1.0 + e);
    let apoapsis_m = (e < 1.0).then(|| semi_latus / (1.0 - e));
    Orbit {
        periapsis_m,
        apoapsis_m,
        eccentricity: e,
    }
}

/// Turn the ship so its nose points along `dir` (the smallest turn, so roll is kept).
pub fn point_along(ship: &mut Ship, dir: DVec3) {
    let Some(dir) = dir.try_normalize() else {
        return;
    };
    ship.orientation =
        (DQuat::from_rotation_arc(ship.forward(), dir) * ship.orientation).normalize();
}

#[cfg(test)]
mod tests {
    use super::*;

    const EARTH_M: f64 = 5.972e24;
    const EARTH_R_KM: f64 = 6378.0;

    fn earth() -> Vec<Body> {
        vec![Body {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            mass: EARTH_M,
        }]
    }

    /// Fly with the bodies standing still (a static field is enough for these tests).
    fn fly(ship: &mut Ship, bodies: &[Body], seconds: f64) {
        let radii = [EARTH_R_KM * 1000.0];
        let mut t = 0.0;
        while t < seconds && ship.crashed_into.is_none() {
            let dt = ship_dt(ship, bodies).min(seconds - t);
            step_ship(ship, bodies, bodies, &radii[..bodies.len().min(1)], dt);
            t += dt;
        }
    }

    #[test]
    fn burning_all_fuel_gives_the_rocket_equation_delta_v() {
        for engine in ENGINES {
            for dt in [1.0, 37.0, 1.0e7] {
                let mut ship = launch(&earth(), 0, EARTH_R_KM, engine);
                ship.pos = DVec3::ZERO;
                ship.vel = DVec3::ZERO;
                ship.throttle = 1.0;
                let expected = ship.delta_v_left();
                let want = engine.isp_s * G0 * (engine.fuel_kg / engine.dry_kg + 1.0).ln();
                assert!((expected - want).abs() / want < 1e-12);
                let burn_s = engine.fuel_kg / (engine.thrust_n / (engine.isp_s * G0));
                let mut t = 0.0;
                while t < burn_s * 1.01 {
                    step_ship(&mut ship, &[], &[], &[], dt);
                    t += dt;
                }
                assert_eq!(ship.fuel_kg, 0.0);
                let got = ship.vel.length();
                assert!(
                    (got - want).abs() / want < 1e-9,
                    "{}: dt {dt}: {got} vs {want}",
                    engine.name
                );
            }
        }
    }

    #[test]
    fn no_fuel_no_thrust() {
        let mut ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        ship.pos = DVec3::ZERO;
        ship.vel = DVec3::ZERO;
        ship.fuel_kg = 0.0;
        ship.throttle = 1.0;
        step_ship(&mut ship, &[], &[], &[], 100.0);
        assert_eq!(ship.vel, DVec3::ZERO);
    }

    #[test]
    fn launch_is_a_circular_parking_orbit() {
        let ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        let r = ship.pos.length();
        assert!((r / 1000.0 - (EARTH_R_KM + parking_altitude_km(EARTH_R_KM))).abs() < 1e-6);
        let o = orbit_about(ship.pos, ship.vel, &earth()[0]);
        assert!(o.eccentricity < 1e-9, "e = {}", o.eccentricity);
        assert!(
            ship.forward().angle_between(ship.vel) < 1e-6,
            "nose prograde"
        );
    }

    #[test]
    fn parking_orbit_holds_for_two_revolutions() {
        let mut ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        let r0 = ship.pos.length();
        let period = 2.0 * std::f64::consts::PI * (r0.powi(3) / (G * EARTH_M)).sqrt();
        fly(&mut ship, &earth(), 2.0 * period);
        assert!(ship.crashed_into.is_none());
        assert!(
            (ship.pos.length() - r0).abs() / r0 < 1e-3,
            "drifted to {}",
            ship.pos.length()
        );
    }

    #[test]
    fn prograde_burn_raises_the_far_side() {
        let mut ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        let r0 = ship.pos.length();
        ship.throttle = 1.0;
        fly(&mut ship, &earth(), 60.0);
        ship.throttle = 0.0;
        let o = orbit_about(ship.pos, ship.vel, &earth()[0]);
        // ~245 m/s at 7.7 km/s: the far side rises by about 4·r·Δv/v ≈ 860–950 km.
        let raised = o.apoapsis_m.unwrap() - r0;
        assert!(
            (8.0e5..1.0e6).contains(&raised),
            "apoapsis raised by {raised} m"
        );
        assert!(
            (o.periapsis_m - r0).abs() < 5.0e4,
            "periapsis stays near the burn point"
        );
        assert!(ship.fuel_kg < ENGINES[0].fuel_kg);
    }

    #[test]
    fn retrograde_burn_brings_the_ship_down_and_it_crashes() {
        let mut ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        let back = -ship.vel;
        point_along(&mut ship, back);
        assert!(ship.forward().angle_between(back) < 1e-9);
        ship.throttle = 1.0;
        fly(&mut ship, &earth(), 4000.0);
        assert_eq!(ship.crashed_into, Some(0));
    }

    #[test]
    fn escape_shows_no_apoapsis() {
        let ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        let o = orbit_about(ship.pos, ship.vel * 1.5, &earth()[0]);
        assert!(o.apoapsis_m.is_none() && o.eccentricity > 1.0);
    }

    #[test]
    fn sphere_of_influence_picks_the_local_body() {
        let au = crate::physics::nbody::AU_M;
        let sun = Body {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            mass: 1.989e30,
        };
        let earth = Body {
            pos: DVec3::new(au, 0.0, 0.0),
            vel: DVec3::ZERO,
            mass: EARTH_M,
        };
        let moon = Body {
            pos: earth.pos + DVec3::new(3.844e8, 0.0, 0.0),
            vel: DVec3::ZERO,
            mass: 7.342e22,
        };
        let bodies = [sun, earth, moon];
        let parents = [None, None, Some(1)];
        assert_eq!(
            dominant_body(earth.pos + DVec3::new(0.0, 0.0, 7.0e6), &bodies, &parents),
            1
        );
        assert_eq!(
            dominant_body(moon.pos + DVec3::new(0.0, 0.0, 2.0e6), &bodies, &parents),
            2
        );
        assert_eq!(
            dominant_body(DVec3::new(0.5 * au, 0.0, 0.0), &bodies, &parents),
            0
        );
    }

    #[test]
    fn step_size_shrinks_near_a_body() {
        let ship = launch(&earth(), 0, EARTH_R_KM, ENGINES[0]);
        let near = ship_dt(&ship, &earth());
        let mut far = ship.clone();
        far.pos *= 100.0;
        assert!(near < 30.0 && near > 0.0, "LEO step {near} s");
        assert!(ship_dt(&far, &earth()) > near * 10.0);
    }
}
