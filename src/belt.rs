//! The main asteroid belt: thousands of small bodies on Kepler orbits between Mars and
//! Jupiter, drawn as points. Decorative: they feel no gravity and exert none.

use crate::app::AppState;
use crate::physics::DVec3;
use crate::physics::planets::KeplerElements;
use crate::scale::{AU_TO_WORLD, WorldOrigin};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

/// Where the Sun is (world units, full precision), so the belt circles it; `None` hides
/// the belt (say, the Sun was swallowed in Sandbox). Each mode sets it.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct BeltCenter(pub Option<DVec3>);

/// The belt's point mesh and its asteroids' orbits.
#[derive(Component)]
pub struct Belt(Vec<KeplerElements>);

pub struct BeltPlugin;

impl Plugin for BeltPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BeltCenter>()
            .add_systems(OnEnter(AppState::Explorer), spawn_belt::<0>)
            .add_systems(OnEnter(AppState::Sandbox), spawn_belt::<1>)
            .add_systems(
                PostUpdate,
                update_belt.run_if(not(in_state(AppState::Menu))),
            );
    }
}

/// Spawn the belt for Explorer (`MODE` 0) or Sandbox (1).
fn spawn_belt<const MODE: u8>(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut mesh = Mesh::new(PrimitiveTopology::PointList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; BELT_SIZE]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; BELT_SIZE]);
    let state = if MODE == 0 {
        AppState::Explorer
    } else {
        AppState::Sandbox
    };
    commands.spawn((
        Belt(belt_elements(0x5EED, BELT_SIZE)),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.62, 0.58, 0.52),
            unlit: true,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
        // Points move every frame; skip culling against a stale bounding box.
        NoFrustumCulling,
        Pickable::IGNORE,
        DespawnOnExit(state),
    ));
}

/// Move every asteroid to the current date, around the Sun, relative to the origin.
fn update_belt(
    center: Res<BeltCenter>,
    origin: Res<WorldOrigin>,
    clock: Option<Res<crate::explorer::SimClock>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut belts: Query<(&Belt, &Mesh3d, &mut Visibility)>,
) {
    let Some(clock) = clock else { return };
    for (belt, mesh, mut vis) in &mut belts {
        let Some(sun) = center.0 else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let d = clock.days_since_j2000;
        let points: Vec<[f32; 3]> = belt
            .0
            .iter()
            .map(|el| {
                (sun + asteroid_position(el, d) * AU_TO_WORLD - origin.0)
                    .as_vec3()
                    .to_array()
            })
            .collect();
        if let Some(mut m) = meshes.get_mut(&mesh.0) {
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, points);
        }
    }
}

/// Asteroids drawn.
pub const BELT_SIZE: usize = 3000;
/// Inner and outer edge of the belt, AU.
pub const BELT_AU: (f64, f64) = (2.1, 3.3);
/// Kirkwood gaps (resonances with Jupiter: 3:1, 5:2, 7:3, 2:1), AU, and their half-width.
pub const KIRKWOOD_GAPS: [f64; 4] = [2.50, 2.82, 2.95, 3.27];
pub const GAP_HALF_WIDTH: f64 = 0.025;

/// Deterministic orbital elements for `n` belt asteroids, in the planets' JPL format.
pub fn belt_elements(seed: u64, n: usize) -> Vec<KeplerElements> {
    // SplitMix64: small, fast and the same on every machine.
    let mut state = seed;
    let mut uniform = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    };
    let in_gap = |a: f64| KIRKWOOD_GAPS.iter().any(|g| (a - g).abs() < GAP_HALF_WIDTH);
    (0..n)
        .map(|_| {
            let a = loop {
                let a = BELT_AU.0 + (BELT_AU.1 - BELT_AU.0) * uniform();
                if !in_gap(a) {
                    break a;
                }
            };
            let e = 0.25 * uniform().powf(1.5);
            // Roughly half-normal inclinations, most within ~10°.
            let i = ((uniform() + uniform() + uniform() - 1.5).abs() * 14.0).min(30.0);
            let node = 360.0 * uniform();
            let peri = 360.0 * uniform();
            let l = 360.0 * uniform();
            let degrees_per_century = 36_000.0 / a.powf(1.5);
            KeplerElements {
                elements: [a, e, i, l, peri, node],
                rates: [0.0, 0.0, 0.0, degrees_per_century, 0.0, 0.0],
                extra: None,
            }
        })
        .collect()
}

/// Heliocentric position in AU (Bevy axes) of an asteroid.
pub fn asteroid_position(el: &KeplerElements, days_since_j2000: f64) -> DVec3 {
    crate::physics::kepler::heliocentric_position(el, days_since_j2000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belt_app() -> App {
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<WorldOrigin>()
            .init_resource::<BeltCenter>()
            .insert_resource(crate::explorer::SimClock::now())
            .add_systems(Startup, spawn_belt::<0>)
            .add_systems(Update, update_belt);
        app
    }

    fn mesh_points(app: &mut App) -> (Visibility, Vec<[f32; 3]>) {
        use bevy::mesh::VertexAttributeValues as V;
        let (vis, handle) = app
            .world_mut()
            .query_filtered::<(&Visibility, &Mesh3d), With<Belt>>()
            .single(app.world())
            .map(|(v, m)| (*v, m.0.clone()))
            .unwrap();
        let meshes = app.world().resource::<Assets<Mesh>>();
        let Some(V::Float32x3(p)) = meshes
            .get(&handle)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions")
        };
        (vis, p.clone())
    }

    #[test]
    fn belt_circles_the_sun_relative_to_the_origin() {
        let mut app = belt_app();
        let sun = DVec3::new(10.0, 0.0, -5.0);
        let origin = DVec3::new(300.0, 1.0, 40.0);
        app.world_mut().resource_mut::<BeltCenter>().0 = Some(sun);
        app.world_mut().resource_mut::<WorldOrigin>().0 = origin;
        app.update();
        let (vis, points) = mesh_points(&mut app);
        assert_eq!(vis, Visibility::Inherited);
        assert_eq!(points.len(), BELT_SIZE);
        for p in points.iter().take(50) {
            let r_au = ((DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64) + origin - sun)
                / AU_TO_WORLD)
                .length();
            assert!(
                (1.5..4.2).contains(&r_au),
                "asteroid {r_au} AU from the Sun"
            );
        }
    }

    #[test]
    fn belt_hides_without_a_sun() {
        let mut app = belt_app();
        app.world_mut().resource_mut::<BeltCenter>().0 = None;
        app.update();
        assert_eq!(mesh_points(&mut app).0, Visibility::Hidden);
    }

    #[test]
    fn belt_is_deterministic_and_full() {
        let a = belt_elements(7, BELT_SIZE);
        let b = belt_elements(7, BELT_SIZE);
        assert_eq!(a.len(), BELT_SIZE);
        assert!(
            a.iter()
                .zip(&b)
                .all(|(x, y)| x.elements == y.elements && x.rates == y.rates)
        );
    }

    #[test]
    fn belt_respects_its_edges_and_the_kirkwood_gaps() {
        for el in belt_elements(7, BELT_SIZE) {
            let a = el.elements[0];
            assert!((BELT_AU.0..=BELT_AU.1).contains(&a), "a = {a}");
            for gap in KIRKWOOD_GAPS {
                assert!(
                    (a - gap).abs() >= GAP_HALF_WIDTH,
                    "a = {a} inside the gap at {gap}"
                );
            }
            assert!((0.0..0.3).contains(&el.elements[1]), "e");
            assert!((0.0..=30.0).contains(&el.elements[2]), "i");
        }
    }

    #[test]
    fn asteroids_stay_on_their_orbits() {
        for el in belt_elements(3, 200) {
            let (a, e) = (el.elements[0], el.elements[1]);
            for d in [0.0, 400.0, 9000.0] {
                let r = asteroid_position(&el, d).length();
                assert!(r.is_finite() && r >= a * (1.0 - e) - 1e-9 && r <= a * (1.0 + e) + 1e-9);
            }
        }
    }

    #[test]
    fn asteroids_follow_keplers_third_law() {
        let el = &belt_elements(11, 1)[0];
        let period = crate::physics::kepler::orbital_period_days(el.elements[0]);
        let p0 = asteroid_position(el, 100.0);
        let p1 = asteroid_position(el, 100.0 + period);
        assert!(p0.angle_between(p1).to_degrees() < 0.5);
    }
}
