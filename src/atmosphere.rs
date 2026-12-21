//! A thin glowing shell around bodies with an atmosphere, brightest at the rim on the
//! sunlit side.

use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Bodies with a visible atmosphere: (name, colour, strength).
pub const ATMOSPHERES: [(&str, [f32; 3], f32); 4] = [
    ("Earth", [0.35, 0.6, 1.0], 1.6),
    ("Venus", [1.0, 0.85, 0.55], 1.4),
    ("Mars", [0.95, 0.55, 0.4], 0.6),
    ("Titan", [1.0, 0.62, 0.25], 1.5),
];

/// Shell radius relative to the body.
const SHELL: f32 = 1.035;

#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct AtmosphereParams {
    pub color: Vec4,
    /// World position of the star (w unused).
    pub sun_position: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct AtmosphereMaterial {
    #[uniform(0)]
    pub params: AtmosphereParams,
}

impl Material for AtmosphereMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://solar_system/atmosphere.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

/// Marks an atmosphere shell.
#[derive(Component)]
pub struct Atmosphere;

/// Give a body its atmosphere shell, if it has one.
pub fn add_atmosphere(
    commands: &mut Commands,
    entity: Entity,
    name: &str,
    materials: &mut Assets<AtmosphereMaterial>,
    meshes: &mut Assets<Mesh>,
) {
    let Some(&(_, [r, g, b], strength)) = ATMOSPHERES.iter().find(|a| a.0 == name) else {
        return;
    };
    let material = materials.add(AtmosphereMaterial {
        params: AtmosphereParams {
            color: Vec4::new(r, g, b, strength),
            sun_position: Vec4::ZERO,
        },
    });
    commands.entity(entity).with_child((
        Atmosphere,
        Mesh3d(meshes.add(crate::scene::planet_mesh(SHELL))),
        MeshMaterial3d(material),
        Transform::default(),
        Pickable::IGNORE,
        bevy::light::NotShadowCaster,
    ));
}

/// World position of the star: whatever carries the point light (the Sun, or whatever
/// swallowed it).
pub fn star_position(
    lights: &Query<&ChildOf, With<PointLight>>,
    holders: &Query<&Transform>,
) -> Option<Vec3> {
    lights
        .iter()
        .find_map(|c| holders.get(c.parent()).ok())
        .map(|t| t.translation)
}

/// Keep every atmosphere lit from wherever the star's light is.
pub fn track_sun(
    lights: Query<&ChildOf, With<PointLight>>,
    holders: Query<&Transform>,
    mut materials: ResMut<Assets<AtmosphereMaterial>>,
) {
    let Some(sun) = star_position(&lights, &holders) else {
        return;
    };
    let target = sun.extend(1.0);
    let ids: Vec<_> = materials.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(mut m) = materials.get_mut(id)
            && m.params.sun_position != target
        {
            m.params.sun_position = target;
        }
    }
}

pub struct AtmospherePlugin;

impl Plugin for AtmospherePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "atmosphere.wesl");
        app.add_plugins(MaterialPlugin::<AtmosphereMaterial>::default())
            .add_systems(PostUpdate, track_sun);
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
            .init_asset::<AtmosphereMaterial>()
            .init_asset::<Image>();
        app
    }

    fn has_atmosphere(app: &App, e: Entity) -> bool {
        app.world()
            .get::<Children>(e)
            .is_some_and(|c| c.iter().any(|c| app.world().get::<Atmosphere>(c).is_some()))
    }

    #[test]
    fn bodies_with_air_get_a_shell_and_others_do_not() {
        let mut app = app();
        let [earth, venus, titan, jupiter, moon] = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| {
                ["Earth", "Venus", "Titan", "Jupiter", "Moon"]
                    .map(|n| s.spawn(n, 1000.0, Color::WHITE))
            })
            .unwrap();
        for e in [earth, venus, titan] {
            assert!(has_atmosphere(&app, e));
        }
        for e in [jupiter, moon] {
            assert!(!has_atmosphere(&app, e));
        }
        // Glow, not matter: a shell must not shade its own planet.
        let mut shells = app
            .world_mut()
            .query_filtered::<Has<bevy::light::NotShadowCaster>, With<Atmosphere>>();
        assert!(shells.iter(app.world()).all(|no_shadow| no_shadow));
    }

    #[test]
    fn user_body_named_earth_gets_no_shell() {
        let mut app = app();
        let fake = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn_custom("Earth", 1000.0, Color::WHITE))
            .unwrap();
        assert!(!has_atmosphere(&app, fake));
    }

    #[test]
    fn atmospheres_are_lit_from_the_star() {
        let mut app = app();
        let star = app
            .world_mut()
            .spawn(Transform::from_xyz(3.0, 0.0, -4.0))
            .id();
        app.world_mut()
            .spawn((PointLight::default(), ChildOf(star)));
        app.world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn("Venus", 6052.0, Color::WHITE))
            .unwrap();
        app.world_mut().run_system_once(track_sun).unwrap();
        let mats = app.world().resource::<Assets<AtmosphereMaterial>>();
        let (_, m) = mats
            .iter()
            .next()
            .expect("Venus has an atmosphere material");
        assert_eq!(m.params.sun_position.truncate(), Vec3::new(3.0, 0.0, -4.0));
    }
}
