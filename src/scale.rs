//! Conversions between physical units and world (render) units.

/// World units per astronomical unit.
pub const AU_TO_WORLD: f64 = 100.0;

/// Exaggerated render radius (world units) for a body of the given radius in km.
pub fn render_radius(radius_km: f64) -> f32 {
    ((radius_km / EARTH_RADIUS_KM).cbrt() * 2.0) as f32
}

/// Equatorial radius of Earth in km; renders as 2 world units.
pub const EARTH_RADIUS_KM: f64 = 6378.0;

/// Render radius of the Sun (fixed, it would otherwise swallow the inner planets).
pub const SUN_RENDER_RADIUS: f32 = 8.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_render_radius_is_two() {
        assert!((render_radius(6378.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn jupiter_render_radius_in_range() {
        let r = render_radius(69911.0);
        assert!((4.4..4.5).contains(&r), "got {r}");
    }
}
