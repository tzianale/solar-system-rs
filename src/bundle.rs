//! Every image is compiled into the binary, so the app runs from any folder.

use bevy::asset::io::embedded::EmbeddedAssetRegistry;
use bevy::prelude::*;
use std::path::{Path, PathBuf};

macro_rules! bundled {
    ($path:literal) => {
        (
            $path,
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/", $path)),
        )
    };
}

/// (path under `assets/`, file bytes) for every file the app loads.
pub static ASSETS: &[(&str, &[u8])] = &[
    bundled!("skybox/stars_cubemap.png"),
    bundled!("textures/2k_earth_daymap.jpg"),
    bundled!("textures/2k_earth_nightmap.jpg"),
    bundled!("textures/2k_jupiter.jpg"),
    bundled!("textures/2k_mars.jpg"),
    bundled!("textures/2k_mercury.jpg"),
    bundled!("textures/2k_moon.jpg"),
    bundled!("textures/2k_neptune.jpg"),
    bundled!("textures/2k_pluto.jpg"),
    bundled!("textures/2k_saturn.jpg"),
    bundled!("textures/2k_saturn_ring_alpha.png"),
    bundled!("textures/2k_sun.jpg"),
    bundled!("textures/2k_uranus.jpg"),
    bundled!("textures/2k_venus_surface.jpg"),
    bundled!("textures/earth_clouds_alpha.png"),
    bundled!("textures/moon_callisto.jpg"),
    bundled!("textures/moon_deimos.jpg"),
    bundled!("textures/moon_europa.jpg"),
    bundled!("textures/moon_ganymede.jpg"),
    bundled!("textures/moon_io.jpg"),
    bundled!("textures/moon_phobos.jpg"),
    bundled!("textures/moon_titan.jpg"),
];

/// The asset-server path for a bundled file, e.g. `asset("textures/2k_sun.jpg")`.
pub fn asset(path: &str) -> String {
    format!("embedded://{path}")
}

pub fn is_bundled(path: &str) -> bool {
    ASSETS.iter().any(|(p, _)| *p == path)
}

pub struct BundledAssetsPlugin;

impl Plugin for BundledAssetsPlugin {
    fn build(&self, app: &mut App) {
        let registry = app.world().resource::<EmbeddedAssetRegistry>();
        for (path, bytes) in ASSETS {
            let full = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path);
            registry.insert_asset(full, Path::new(path), *bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::planets::planet_table;
    use crate::scene::texture_path;

    #[test]
    fn every_texture_the_app_uses_is_bundled() {
        let mut needed: Vec<String> = planet_table()
            .iter()
            .filter_map(|(n, _)| texture_path(n))
            .collect();
        needed.extend(texture_path("Sun"));
        needed.extend(
            crate::physics::moons::moon_table()
                .iter()
                .filter_map(|m| texture_path(m.name)),
        );
        needed.extend(
            [
                "textures/2k_saturn_ring_alpha.png",
                "skybox/stars_cubemap.png",
            ]
            .map(String::from),
        );
        for path in needed {
            assert!(is_bundled(&path), "{path} is not bundled");
        }
    }

    #[test]
    fn asset_paths_use_embedded_source() {
        assert_eq!(
            asset("textures/2k_sun.jpg"),
            "embedded://textures/2k_sun.jpg"
        );
    }
}
