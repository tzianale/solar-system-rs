//! Newtonian N-body gravity in SI units (m, kg, s).

use super::DVec3;

pub const G: f64 = 6.674_30e-11;
/// Plummer softening length, keeps coincident bodies finite.
pub const SOFTENING_M: f64 = 1.0e6;
/// Metres per astronomical unit.
pub const AU_M: f64 = 1.495_978_707e11;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub pos: DVec3,
    pub vel: DVec3,
    pub mass: f64,
}

/// Masses in kg, Sun first, then Mercury..Pluto (same names as `planet_table`).
pub const MASSES_KG: [(&str, f64); 10] = [
    ("Sun", 1.989e30),
    ("Mercury", 3.301e23),
    ("Venus", 4.867e24),
    ("Earth", 5.972e24),
    ("Mars", 6.417e23),
    ("Jupiter", 1.898e27),
    ("Saturn", 5.683e26),
    ("Uranus", 8.681e25),
    ("Neptune", 1.024e26),
    ("Pluto", 1.303e22),
];

fn accelerations(bodies: &[Body]) -> Vec<DVec3> {
    let eps2 = SOFTENING_M * SOFTENING_M;
    let mut acc = vec![DVec3::ZERO; bodies.len()];
    for i in 0..bodies.len() {
        for j in (i + 1)..bodies.len() {
            let r = bodies[j].pos - bodies[i].pos;
            let d2 = r.length_squared() + eps2;
            let inv3 = 1.0 / (d2 * d2.sqrt());
            acc[i] += r * (G * bodies[j].mass * inv3);
            acc[j] -= r * (G * bodies[i].mass * inv3);
        }
    }
    acc
}

/// Advance all bodies by `dt` seconds (velocity Verlet, kick-drift-kick).
pub fn step(bodies: &mut [Body], dt: f64) {
    let a0 = accelerations(bodies);
    for (b, a) in bodies.iter_mut().zip(&a0) {
        b.vel += *a * (0.5 * dt);
        b.pos += b.vel * dt;
    }
    let a1 = accelerations(bodies);
    for (b, a) in bodies.iter_mut().zip(&a1) {
        b.vel += *a * (0.5 * dt);
    }
}

/// Kinetic plus (softened) potential energy, in joules.
pub fn total_energy(bodies: &[Body]) -> f64 {
    let eps2 = SOFTENING_M * SOFTENING_M;
    let mut e: f64 = bodies
        .iter()
        .map(|b| 0.5 * b.mass * b.vel.length_squared())
        .sum();
    for i in 0..bodies.len() {
        for j in (i + 1)..bodies.len() {
            let d = (bodies[j].pos.distance_squared(bodies[i].pos) + eps2).sqrt();
            e -= G * bodies[i].mass * bodies[j].mass / d;
        }
    }
    e
}

/// The real solar system at the given date, in SI units. Planet positions come from
/// the Kepler model, velocities from its central difference over ±0.5 day. The Sun
/// gets the velocity that makes the total momentum zero, so the system doesn't drift.
pub fn solar_system_initial(days_since_j2000: f64) -> Vec<(String, Body)> {
    use super::kepler::heliocentric_position;
    use super::planets::planet;

    let mut out = vec![(
        "Sun".to_string(),
        Body {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            mass: MASSES_KG[0].1,
        },
    )];
    for &(name, mass) in &MASSES_KG[1..] {
        let el = planet(name).expect("every massed planet has elements");
        let pos = heliocentric_position(el, days_since_j2000) * AU_M;
        let ahead = heliocentric_position(el, days_since_j2000 + 0.5);
        let behind = heliocentric_position(el, days_since_j2000 - 0.5);
        let vel = (ahead - behind) * AU_M / 86_400.0;
        out.push((name.to_string(), Body { pos, vel, mass }));
    }
    let momentum: DVec3 = out.iter().map(|(_, b)| b.vel * b.mass).sum();
    out[0].1.vel = -momentum / out[0].1.mass;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUN_KG: f64 = 1.989e30;
    const YEAR_S: f64 = 365.25 * 86_400.0;

    #[test]
    fn two_body_circular_orbit_stays_circular() {
        let v = (G * SUN_KG / AU_M).sqrt();
        let mut b = [
            Body {
                pos: DVec3::ZERO,
                vel: DVec3::ZERO,
                mass: SUN_KG,
            },
            Body {
                pos: DVec3::new(AU_M, 0.0, 0.0),
                vel: DVec3::new(0.0, 0.0, -v),
                mass: 5.972e24,
            },
        ];
        for _ in 0..(YEAR_S / 3600.0) as usize {
            step(&mut b, 3600.0);
        }
        let r = b[1].pos.distance(b[0].pos);
        assert!((r / AU_M - 1.0).abs() < 1e-3, "r = {} AU", r / AU_M);
    }

    #[test]
    fn energy_conserved_solar_system() {
        let mut b: Vec<Body> = solar_system_initial(0.0)
            .into_iter()
            .map(|(_, b)| b)
            .collect();
        let e0 = total_energy(&b);
        for _ in 0..(10.0 * YEAR_S / 3600.0) as usize {
            step(&mut b, 3600.0);
        }
        let rel = ((total_energy(&b) - e0) / e0).abs();
        assert!(rel < 1e-5, "relative energy drift {rel}");
    }

    #[test]
    fn nbody_coincident_bodies_finite() {
        let p = DVec3::new(1e9, 0.0, 0.0);
        let mut b = [
            Body {
                pos: p,
                vel: DVec3::ZERO,
                mass: 1e24,
            },
            Body {
                pos: p,
                vel: DVec3::ZERO,
                mass: 1e24,
            },
        ];
        step(&mut b, 3600.0);
        assert!(b.iter().all(|x| x.pos.is_finite() && x.vel.is_finite()));
    }

    #[test]
    fn initial_earth_speed() {
        let sys = solar_system_initial(0.0);
        let earth = sys.iter().find(|(n, _)| n == "Earth").unwrap().1;
        let kms = earth.vel.length() / 1000.0;
        assert!((29.0..30.5).contains(&kms), "{kms} km/s");
    }

    #[test]
    fn initial_system_has_zero_momentum() {
        let sys = solar_system_initial(0.0);
        let p: DVec3 = sys.iter().map(|(_, b)| b.vel * b.mass).sum();
        assert!(p.length() < 1e20, "net momentum {p}");
    }
}
