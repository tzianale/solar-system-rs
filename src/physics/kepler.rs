//! Heliocentric planet positions from Keplerian elements (JPL "Approximate Positions").

use super::DVec3;
use super::planets::KeplerElements;
use chrono::{DateTime, Utc};

/// J2000.0 epoch as a Unix timestamp (2000-01-01T12:00:00Z).
const J2000_UNIX_SECS: i64 = 946_728_000;

/// Normalise an angle in degrees to (-180, 180].
fn wrap_deg(a: f64) -> f64 {
    let w = a.rem_euclid(360.0);
    if w > 180.0 { w - 360.0 } else { w }
}

/// Solve Kepler's equation `M = E - e·sin E` (angles in degrees) for E.
pub fn solve_kepler(m_deg: f64, e: f64) -> f64 {
    let m = wrap_deg(m_deg);
    let e_deg = e.to_degrees();
    let mut big_e = m + e_deg * m.to_radians().sin();
    for _ in 0..20 {
        let dm = m - (big_e - e_deg * big_e.to_radians().sin());
        let de = dm / (1.0 - e * big_e.to_radians().cos());
        big_e += de;
        if de.abs() < 1e-10 {
            break;
        }
    }
    big_e
}

/// Heliocentric position in AU at `days_since_j2000`, in Bevy's Y-up frame:
/// ecliptic (x, y, z) maps to (x, z, -y), so the ecliptic is the XZ plane.
pub fn heliocentric_position(el: &KeplerElements, days_since_j2000: f64) -> DVec3 {
    let t = days_since_j2000 / 36525.0;
    let k = |i: usize| el.elements[i] + el.rates[i] * t;
    let (a, e, inc, l, peri, node) = (k(0), k(1), k(2), k(3), k(4), k(5));

    let arg_peri = (peri - node).to_radians();
    let mut m = l - peri;
    if let Some([b, c, s, f]) = el.extra {
        let ft = (f * t).to_radians();
        m += b * t * t + c * ft.cos() + s * ft.sin();
    }
    let big_e = solve_kepler(m, e).to_radians();

    let xp = a * (big_e.cos() - e);
    let yp = a * (1.0 - e * e).sqrt() * big_e.sin();

    let (so, co) = node.to_radians().sin_cos();
    let (si, ci) = inc.to_radians().sin_cos();
    let (sw, cw) = arg_peri.sin_cos();
    let x = (cw * co - sw * so * ci) * xp + (-sw * co - cw * so * ci) * yp;
    let y = (cw * so + sw * co * ci) * xp + (-sw * so + cw * co * ci) * yp;
    let z = (sw * si) * xp + (cw * si) * yp;
    DVec3::new(x, z, -y)
}

/// Sidereal period in days from the semi-major axis (Kepler's third law).
pub fn orbital_period_days(a_au: f64) -> f64 {
    365.25 * a_au.powf(1.5)
}

/// Fractional days since J2000.0.
pub fn days_since_j2000(date: DateTime<Utc>) -> f64 {
    let secs = date.timestamp() - J2000_UNIX_SECS;
    (secs as f64 + date.timestamp_subsec_nanos() as f64 * 1e-9) / 86_400.0
}

/// Inverse of [`days_since_j2000`].
/// Out-of-range values (beyond ±262 000 years) clamp to J2000.
pub fn date_from_days(days_since_j2000: f64) -> DateTime<Utc> {
    let secs = (days_since_j2000 * 86_400.0).round() as i64 + J2000_UNIX_SECS;
    DateTime::from_timestamp(secs, 0)
        .unwrap_or(DateTime::from_timestamp(J2000_UNIX_SECS, 0).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::planets::{planet, planet_table};
    use chrono::TimeZone;

    #[test]
    fn solve_kepler_circular() {
        assert!((solve_kepler(37.0, 0.0) - 37.0).abs() < 1e-9);
    }

    #[test]
    fn solve_kepler_handles_negative_m() {
        let (m, e) = (-170.0_f64, 0.2);
        let big_e = solve_kepler(m, e);
        let back = big_e - e.to_degrees() * big_e.to_radians().sin();
        assert!((back - m).abs() < 1e-8, "E={big_e}, M back={back}");
    }

    #[test]
    fn earth_at_j2000() {
        let r = heliocentric_position(planet("Earth").unwrap(), 0.0).length();
        assert!((0.983..0.984).contains(&r), "r={r}");
    }

    #[test]
    fn earth_returns_after_one_year() {
        let e = planet("Earth").unwrap();
        let d = heliocentric_position(e, 0.0).distance(heliocentric_position(e, 365.256));
        assert!(d < 0.002, "d={d}");
    }

    #[test]
    fn mars_radius_bounds() {
        let m = planet("Mars").unwrap();
        for day in 0..700 {
            let r = heliocentric_position(m, day as f64).length();
            assert!((1.38..=1.67).contains(&r), "day {day}: r={r}");
        }
    }

    #[test]
    fn kepler_far_dates_finite() {
        for (name, el) in planet_table() {
            for d in [-73050.0, 73050.0] {
                assert!(heliocentric_position(el, d).is_finite(), "{name} at {d}");
            }
        }
    }

    #[test]
    fn eccentricity_valid_across_jpl_range() {
        // The elements are fitted for 3000 BC .. 3000 AD; e must stay in [0, 1) there.
        for (name, el) in planet_table() {
            for d in [-1_826_250.0, -73_050.0, 0.0, 73_050.0, 365_250.0] {
                let e = el.elements[1] + el.rates[1] * d / 36525.0;
                assert!((0.0..1.0).contains(&e), "{name} at {d}: e={e}");
                assert!(heliocentric_position(el, d).is_finite(), "{name} at {d}");
            }
        }
    }

    #[test]
    fn solve_kepler_handles_m_above_360() {
        let (m, e) = (725.0_f64, 0.2);
        let big_e = solve_kepler(m, e);
        let back = big_e - e.to_degrees() * big_e.to_radians().sin();
        assert!((back - 5.0).abs() < 1e-8, "E={big_e}, M back={back}");
    }

    #[test]
    fn days_since_j2000_epoch() {
        let t0 = Utc.with_ymd_and_hms(2000, 1, 1, 12, 0, 0).unwrap();
        let t1 = Utc.with_ymd_and_hms(2000, 1, 2, 12, 0, 0).unwrap();
        assert_eq!(days_since_j2000(t0), 0.0);
        assert_eq!(days_since_j2000(t1), 1.0);
    }

    #[test]
    fn date_round_trip() {
        let t = Utc.with_ymd_and_hms(2026, 12, 21, 6, 30, 0).unwrap();
        assert_eq!(date_from_days(days_since_j2000(t)), t);
    }

    #[test]
    fn orbits_lie_near_horizontal_plane() {
        // Ecliptic maps to Bevy's XZ plane (Y up): Earth's height stays ~0.
        let y = heliocentric_position(planet("Earth").unwrap(), 100.0).y;
        assert!(y.abs() < 1e-3, "y={y}");
    }
}
