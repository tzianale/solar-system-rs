//! Mean orbital elements for the major moons. Positions are relative to the parent planet.
//! The Moon's elements (with node and perigee precession) follow the usual mean lunar
//! theory and are good to a few degrees; the other moons' phases are approximate.

use super::DVec3;

/// Which plane a moon's inclination and node are measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    Ecliptic,
    /// The parent planet's equator (the caller tilts the result by the planet's axial tilt).
    ParentEquator,
}

#[derive(Debug, Clone, Copy)]
pub struct MoonElements {
    pub name: &'static str,
    pub parent: &'static str,
    pub a_km: f64,
    pub e: f64,
    pub i_deg: f64,
    pub node_deg: f64,
    pub node_rate: f64,
    pub peri_deg: f64,
    pub peri_rate: f64,
    pub m0_deg: f64,
    /// Mean motion, degrees per day.
    pub n_deg_day: f64,
    pub radius_km: f64,
    pub mass_kg: f64,
    pub plane: Plane,
    /// Axial tilt of the parent (degrees) for `ParentEquator` moons; tilts the orbit with
    /// the planet's equator the same way the planet's spin axis is tilted (about Z).
    pub ref_tilt_deg: f64,
}

#[allow(clippy::too_many_arguments)]
const fn m(
    name: &'static str,
    parent: &'static str,
    a_km: f64,
    e: f64,
    i_deg: f64,
    period_days: f64,
    m0_deg: f64,
    radius_km: f64,
    mass_kg: f64,
    ref_tilt_deg: f64,
) -> MoonElements {
    MoonElements {
        name,
        parent,
        a_km,
        e,
        i_deg,
        node_deg: 0.0,
        node_rate: 0.0,
        peri_deg: 0.0,
        peri_rate: 0.0,
        m0_deg,
        n_deg_day: 360.0 / period_days,
        radius_km,
        mass_kg,
        plane: Plane::ParentEquator,
        ref_tilt_deg,
    }
}

static MOONS: [MoonElements; 8] = [
    MoonElements {
        name: "Moon",
        parent: "Earth",
        a_km: 384_400.0,
        e: 0.0549,
        i_deg: 5.145,
        node_deg: 125.045,
        node_rate: -0.052_953_8,
        peri_deg: 318.308,
        peri_rate: 0.164_354,
        m0_deg: 134.963,
        n_deg_day: 13.064_993,
        radius_km: 1737.4,
        mass_kg: 7.342e22,
        plane: Plane::Ecliptic,
        ref_tilt_deg: 0.0,
    },
    m(
        "Phobos", "Mars", 9376.0, 0.0151, 1.08, 0.318_91, 92.5, 11.27, 1.0659e16, 25.19,
    ),
    m(
        "Deimos", "Mars", 23_463.2, 0.000_33, 1.79, 1.262_44, 296.2, 6.2, 1.4762e15, 25.19,
    ),
    m(
        "Io", "Jupiter", 421_700.0, 0.0041, 0.05, 1.769_138, 106.077, 1821.6, 8.9319e22, 3.13,
    ),
    m(
        "Europa", "Jupiter", 671_034.0, 0.009, 0.47, 3.551_181, 175.732, 1560.8, 4.7998e22, 3.13,
    ),
    m(
        "Ganymede",
        "Jupiter",
        1_070_412.0,
        0.0013,
        0.20,
        7.154_553,
        120.559,
        2634.1,
        1.4819e23,
        3.13,
    ),
    m(
        "Callisto",
        "Jupiter",
        1_882_709.0,
        0.0074,
        0.192,
        16.689_018,
        84.445,
        2410.3,
        1.0759e23,
        3.13,
    ),
    m(
        "Titan",
        "Saturn",
        1_221_870.0,
        0.0288,
        0.348_54,
        15.945_421,
        163.3,
        2574.7,
        1.3452e23,
        26.73,
    ),
];

/// The Moon, Phobos, Deimos, the Galilean moons and Titan.
pub fn moon_table() -> &'static [MoonElements] {
    &MOONS
}

pub fn moon(name: &str) -> Option<&'static MoonElements> {
    moon_table().iter().find(|m| m.name == name)
}

/// Offset from the parent in km at `days_since_j2000`, in Bevy axes (reference plane = XZ).
pub fn moon_offset_km(m: &MoonElements, days_since_j2000: f64) -> DVec3 {
    let d = days_since_j2000;
    let big_e = super::kepler::solve_kepler(m.m0_deg + m.n_deg_day * d, m.e).to_radians();
    let xp = m.a_km * (big_e.cos() - m.e);
    let yp = m.a_km * (1.0 - m.e * m.e).sqrt() * big_e.sin();
    let (so, co) = (m.node_deg + m.node_rate * d).to_radians().sin_cos();
    let (si, ci) = m.i_deg.to_radians().sin_cos();
    let (sw, cw) = (m.peri_deg + m.peri_rate * d).to_radians().sin_cos();
    let x = (cw * co - sw * so * ci) * xp + (-sw * co - cw * so * ci) * yp;
    let y = (cw * so + sw * co * ci) * xp + (-sw * so + cw * co * ci) * yp;
    let z = (sw * si) * xp + (cw * si) * yp;
    let v = DVec3::new(x, z, -y);
    if m.plane == Plane::ParentEquator {
        glam::DQuat::from_rotation_z(m.ref_tilt_deg.to_radians()) * v
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angle_deg(a: DVec3, b: DVec3) -> f64 {
        a.angle_between(b).to_degrees()
    }

    #[test]
    fn all_major_moons_present() {
        for name in [
            "Moon", "Phobos", "Deimos", "Io", "Europa", "Ganymede", "Callisto", "Titan",
        ] {
            assert!(moon(name).is_some(), "{name}");
        }
    }

    #[test]
    fn moon_distance_between_perigee_and_apogee() {
        let m = moon("Moon").unwrap();
        for d in 0..60 {
            let r = moon_offset_km(m, d as f64 * 0.5).length();
            assert!((356_000.0..407_000.0).contains(&r), "day {d}: {r} km");
        }
    }

    #[test]
    fn moon_returns_after_sidereal_month() {
        let m = moon("Moon").unwrap();
        let a = moon_offset_km(m, 100.0);
        let b = moon_offset_km(m, 100.0 + 27.321_661);
        assert!(angle_deg(a, b) < 3.0, "{}", angle_deg(a, b));
    }

    #[test]
    fn io_returns_after_its_period() {
        let m = moon("Io").unwrap();
        let a = moon_offset_km(m, 10.0);
        let b = moon_offset_km(m, 10.0 + 1.769_138);
        assert!(angle_deg(a, b) < 0.5, "{}", angle_deg(a, b));
    }

    #[test]
    fn moon_orbit_tilted_about_five_degrees() {
        let m = moon("Moon").unwrap();
        let max_lat = (0..120)
            .map(|i| {
                let o = moon_offset_km(m, i as f64 * 0.25);
                (o.y / o.length()).asin().to_degrees().abs()
            })
            .fold(0.0, f64::max);
        assert!((4.8..5.4).contains(&max_lat), "max latitude {max_lat}");
    }

    #[test]
    fn every_moon_stays_near_its_semi_major_axis() {
        for m in moon_table() {
            for i in 0..50 {
                let r = moon_offset_km(m, i as f64 * 0.37).length();
                assert!(r.is_finite());
                assert!(
                    r > m.a_km * (1.0 - m.e) * 0.999 && r < m.a_km * (1.0 + m.e) * 1.001,
                    "{}: {r}",
                    m.name
                );
            }
        }
    }
}
