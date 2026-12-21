//! Earth's extras: city lights on the night side (a small shader on top of the standard
//! material) and a separate, slowly turning cloud layer.

use crate::scene::BodyMarker;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Standard material plus night lights.
pub type EarthMaterial = ExtendedMaterial<StandardMaterial, NightLights>;

#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct NightParams {
    /// World position of the Sun (w unused).
    pub sun_position: Vec4,
    /// Brightness of the city lights.
    pub strength: f32,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct NightLights {
    #[texture(100)]
    #[sampler(101)]
    pub night_texture: Handle<Image>,
    #[uniform(102)]
    pub params: NightParams,
}

impl MaterialExtension for NightLights {
    fn fragment_shader() -> ShaderRef {
        "embedded://solar_system/earth_night.wesl".into()
    }
}

/// Marks the cloud sphere around Earth.
#[derive(Component)]
pub struct Clouds;

/// Give a freshly spawned Earth its night-light material and cloud layer.
pub fn decorate_earth(
    commands: &mut Commands,
    entity: Entity,
    earth_materials: &mut Assets<EarthMaterial>,
    materials: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    assets: &AssetServer,
) {
    use crate::bundle::asset;
    let material = earth_materials.add(EarthMaterial {
        base: StandardMaterial {
            base_color_texture: Some(assets.load(asset("textures/2k_earth_daymap.jpg"))),
            perceptual_roughness: 0.8,
            reflectance: 0.15,
            ..default()
        },
        extension: NightLights {
            night_texture: assets.load(asset("textures/2k_earth_nightmap.jpg")),
            params: NightParams {
                sun_position: Vec4::ZERO,
                strength: NIGHT_LIGHT_STRENGTH,
            },
        },
    });
    let clouds = materials.add(StandardMaterial {
        base_color_texture: Some(assets.load(asset("textures/earth_clouds_alpha.png"))),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        ..default()
    });
    commands
        .entity(entity)
        .remove::<MeshMaterial3d<StandardMaterial>>()
        .insert(MeshMaterial3d(material))
        .with_child((
            Clouds,
            Mesh3d(meshes.add(crate::scene::planet_mesh(CLOUD_HEIGHT))),
            MeshMaterial3d(clouds),
            Transform::default(),
            Pickable::IGNORE,
        ));
}

/// How bright the city lights are.
const NIGHT_LIGHT_STRENGTH: f32 = 4.0;
/// Cloud sphere radius relative to the surface.
const CLOUD_HEIGHT: f32 = 1.012;
/// Extra cloud turns per Earth day, so the clouds drift over the surface.
const CLOUD_DRIFT: f64 = 0.05;

/// Keep every Earth material pointed at the Sun.
pub fn track_sun(
    lights: Query<&ChildOf, With<PointLight>>,
    holders: Query<&Transform>,
    mut materials: ResMut<Assets<EarthMaterial>>,
) {
    // The star is whatever carries the point light (the Sun, or whatever swallowed it).
    let Some(sun) = lights.iter().find_map(|c| holders.get(c.parent()).ok()) else {
        return;
    };
    let target = sun.translation.extend(1.0);
    let ids: Vec<_> = materials.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(mut m) = materials.get_mut(id)
            && m.extension.params.sun_position != target
        {
            m.extension.params.sun_position = target;
        }
    }
}

/// Clouds drift slowly relative to the ground.
fn drift_clouds(
    clock: Option<Res<crate::explorer::SimClock>>,
    mut clouds: Query<&mut Transform, With<Clouds>>,
) {
    let Some(clock) = clock else { return };
    let turns = (clock.days_since_j2000 * CLOUD_DRIFT).rem_euclid(1.0);
    for mut t in &mut clouds {
        t.rotation = Quat::from_rotation_y((turns * std::f64::consts::TAU) as f32);
    }
}

pub struct EarthPlugin;

impl Plugin for EarthPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "earth_night.wesl");
        app.add_plugins(MaterialPlugin::<EarthMaterial>::default())
            .add_systems(PostUpdate, (track_sun, drift_clouds));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::BodySpawner;
    use bevy::ecs::system::RunSystemOnce;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<EarthMaterial>()
            .init_asset::<Image>();
        app
    }

    #[test]
    fn earth_gets_night_lights_and_clouds() {
        let mut app = app();
        let earth = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn("Earth", 6378.0, Color::WHITE))
            .unwrap();
        let w = app.world();
        assert!(
            w.get::<MeshMaterial3d<EarthMaterial>>(earth).is_some(),
            "Earth uses the night-light material"
        );
        assert!(w.get::<MeshMaterial3d<StandardMaterial>>(earth).is_none());
        let children = w.get::<Children>(earth).expect("Earth has children");
        assert!(
            children.iter().any(|c| w.get::<Clouds>(c).is_some()),
            "Earth has a cloud layer"
        );
    }

    #[test]
    fn night_lights_follow_whatever_holds_the_light() {
        let mut app = app();
        let star = app
            .world_mut()
            .spawn(Transform::from_xyz(-7.0, 1.0, 2.0))
            .id();
        app.world_mut()
            .spawn((PointLight::default(), ChildOf(star)));
        app.world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn("Earth", 6378.0, Color::WHITE))
            .unwrap();
        app.world_mut().run_system_once(track_sun).unwrap();
        let mats = app.world().resource::<Assets<EarthMaterial>>();
        let (_, m) = mats.iter().next().unwrap();
        assert_eq!(
            m.extension.params.sun_position.truncate(),
            Vec3::new(-7.0, 1.0, 2.0)
        );
    }

    #[test]
    fn night_lights_track_the_sun() {
        let mut app = app();
        let (sun, _earth) = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| {
                (
                    s.spawn("Sun", 696_000.0, Color::WHITE),
                    s.spawn("Earth", 6378.0, Color::WHITE),
                )
            })
            .unwrap();
        app.world_mut()
            .get_mut::<Transform>(sun)
            .unwrap()
            .translation = Vec3::new(5.0, 0.0, -3.0);
        app.world_mut().run_system_once(track_sun).unwrap();
        let mats = app.world().resource::<Assets<EarthMaterial>>();
        let (_, m) = mats.iter().next().expect("one Earth material");
        assert_eq!(
            m.extension.params.sun_position.truncate(),
            Vec3::new(5.0, 0.0, -3.0)
        );
    }
}
