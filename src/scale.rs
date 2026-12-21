//! Conversions between physical units and world (render) units.

/// World units per astronomical unit.
pub const AU_TO_WORLD: f64 = 100.0;

/// Exaggerated render radius (world units) for a body of the given radius in km.
pub fn render_radius(radius_km: f64) -> f32 {
    (((radius_km / EARTH_RADIUS_KM).cbrt() * 2.0) as f32).max(MIN_RENDER_RADIUS)
}

/// Equatorial radius of Earth in km; renders as 2 world units.
pub const EARTH_RADIUS_KM: f64 = 6378.0;

/// Smallest render radius, so tiny bodies still get a visible, valid mesh.
pub const MIN_RENDER_RADIUS: f32 = 0.05;

/// Render radius of the Sun (fixed, it would otherwise swallow the inner planets).
pub const SUN_RENDER_RADIUS: f32 = 8.0;

/// Kilometres per astronomical unit.
pub const AU_KM: f64 = 149_597_870.7;

/// The point (world units, f64) that is drawn at the origin: the selected body, or its
/// planet for a moon. Keeping what you look at near zero keeps f32 positions precise.
#[derive(bevy::prelude::Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct WorldOrigin(pub glam::DVec3);

/// How body sizes (and moon distances) are drawn. Planet distances are always true.
#[derive(bevy::prelude::Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeMode {
    /// Bodies enlarged so they are visible; moons pushed out to clear their planet.
    #[default]
    Enlarged,
    /// Everything at true scale.
    True,
}

/// Drawn radius in world units of a body with the given true radius.
pub fn display_radius(radius_km: f64, is_sun: bool, mode: SizeMode) -> f32 {
    match mode {
        SizeMode::Enlarged if is_sun => SUN_RENDER_RADIUS,
        SizeMode::Enlarged => render_radius(radius_km),
        SizeMode::True => ((radius_km / AU_KM * AU_TO_WORLD) as f32).max(1e-7),
    }
}

/// Drawn offset of a moon from its planet, given the true offset in km (Bevy axes).
/// True mode: to scale. Enlarged mode: same direction, distance
/// `parent_display_radius * sqrt(distance / parent_radius_km)`, so moons clear the enlarged planet.
pub fn moon_display_offset(
    offset_km: [f64; 3],
    parent_radius_km: f64,
    parent_display_radius: f32,
    mode: SizeMode,
) -> [f32; 3] {
    let [x, y, z] = offset_km;
    let dist = (x * x + y * y + z * z).sqrt();
    let world = match mode {
        SizeMode::True => dist / AU_KM * AU_TO_WORLD,
        SizeMode::Enlarged => parent_display_radius as f64 * (dist / parent_radius_km).sqrt(),
    };
    if dist == 0.0 {
        return [0.0; 3];
    }
    let k = world / dist;
    [(x * k) as f32, (y * k) as f32, (z * k) as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len(v: [f32; 3]) -> f32 {
        (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
    }

    #[test]
    fn true_size_earth() {
        let r = display_radius(6378.0, false, SizeMode::True);
        assert!((r - 0.004_263_4).abs() < 1e-6, "r={r}");
    }

    #[test]
    fn enlarged_sizes_match_render_radius() {
        assert_eq!(display_radius(6378.0, false, SizeMode::Enlarged), 2.0);
        assert_eq!(
            display_radius(696_000.0, true, SizeMode::Enlarged),
            SUN_RENDER_RADIUS
        );
        assert!((display_radius(696_000.0, true, SizeMode::True) - 0.465).abs() < 0.001);
    }

    #[test]
    fn moon_offset_true_mode_is_to_scale() {
        let o = moon_display_offset([384_400.0, 0.0, 0.0], 6378.0, 0.004, SizeMode::True);
        assert!((o[0] - (384_400.0 / AU_KM * AU_TO_WORLD) as f32).abs() < 1e-6);
    }

    #[test]
    fn enlarged_moons_clear_their_planet() {
        // (offset km, parent radius km, moon radius km)
        for (a, parent_km, moon_km) in [
            (384_400.0, 6378.0, 1737.4),
            (9376.0, 3396.0, 11.3),
            (421_700.0, 71_492.0, 1821.6),
        ] {
            let parent = display_radius(parent_km, false, SizeMode::Enlarged);
            let moon = display_radius(moon_km, false, SizeMode::Enlarged);
            let d = len(moon_display_offset(
                [0.0, 0.0, a],
                parent_km,
                parent,
                SizeMode::Enlarged,
            ));
            assert!(d > parent + moon, "a={a}: {d} <= {parent} + {moon}");
        }
    }

    #[test]
    fn enlarged_offset_keeps_direction() {
        let o = moon_display_offset([3.0e5, 0.0, 4.0e5], 6378.0, 2.0, SizeMode::Enlarged);
        assert!((o[0] / o[2] - 0.75).abs() < 1e-5);
    }

    #[test]
    fn earth_render_radius_is_two() {
        assert!((render_radius(6378.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn render_radius_has_floor() {
        assert!(render_radius(1e-300) >= MIN_RENDER_RADIUS);
        assert!(render_radius(0.0) >= MIN_RENDER_RADIUS);
    }

    #[test]
    fn jupiter_render_radius_in_range() {
        let r = render_radius(69911.0);
        assert!((4.4..4.5).contains(&r), "got {r}");
    }
}
