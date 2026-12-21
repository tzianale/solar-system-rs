//! Shared 3D scene pieces: body meshes, Sun light, skybox, selection.

use crate::camera::MainCamera;
use crate::scale::{SizeMode, display_radius};
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::light::Skybox;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::picking::events::PointerClick;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureViewDescriptor, TextureViewDimension};

/// Bodies that have a texture in `assets/textures`.
const TEXTURED: [&str; 10] = [
    "Sun", "Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune", "Pluto",
];

/// Asset path of the surface texture for a named body, if one exists.
pub fn texture_path(name: &str) -> Option<String> {
    match name {
        "Venus" => Some("textures/2k_venus_surface.jpg".into()),
        "Earth" => Some("textures/2k_earth_daymap.jpg".into()),
        "Moon" => Some("textures/2k_moon.jpg".into()),
        "Phobos" | "Deimos" | "Io" | "Europa" | "Ganymede" | "Callisto" | "Titan" => {
            Some(format!("textures/moon_{}.jpg", name.to_lowercase()))
        }
        n if TEXTURED.contains(&n) => Some(format!("textures/2k_{}.jpg", n.to_lowercase())),
        _ => None,
    }
}

/// A simulated body (Sun, planet or user-added). Lives on the entity with the mesh.
#[derive(Component, Debug, Clone)]
pub struct BodyMarker {
    pub name: String,
    /// Current drawn radius in world units (set from `radius_km` and the [`SizeMode`]).
    pub radius: f32,
    /// True equatorial radius.
    pub radius_km: f64,
    /// The real Sun or a real planet (not a user-made body).
    pub builtin: bool,
}

/// The body the camera is following, if any.
/// A moon's planet, for listing moons under it.
#[derive(Component, Debug, Clone, Copy)]
pub struct ParentBody(pub Entity);

#[derive(Resource, Default, Debug)]
pub struct Selected(pub Option<Entity>);

/// Orbit-line / trail colour of a body.
#[derive(Component, Debug, Clone, Copy)]
pub struct LineColor(pub Color);

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MeshPickingPlugin)
            .init_resource::<Selected>()
            .init_resource::<SizeMode>()
            .init_resource::<crate::scale::WorldOrigin>()
            .add_systems(Update, (apply_size_mode, shadows_follow_size_mode))
            // One shadow map covers the whole system: make it fine enough for moons.
            .insert_resource(bevy::light::PointLightShadowMap {
                size: SHADOW_MAP_SIZE,
            })
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 250.0,
                ..default()
            })
            .add_systems(Startup, load_skybox)
            .add_systems(Update, finish_skybox)
            .add_observer(select_on_click);
    }
}

/// Fallback line colour per planet (roughly each texture's average colour).
pub fn default_color(name: &str) -> Color {
    match name {
        "Sun" => Color::srgb(1.0, 0.8, 0.3),
        "Mercury" => Color::srgb(0.6, 0.58, 0.55),
        "Venus" => Color::srgb(0.85, 0.7, 0.45),
        "Earth" => Color::srgb(0.3, 0.5, 0.85),
        "Mars" => Color::srgb(0.8, 0.4, 0.25),
        "Jupiter" => Color::srgb(0.8, 0.7, 0.55),
        "Saturn" => Color::srgb(0.85, 0.78, 0.6),
        "Uranus" => Color::srgb(0.6, 0.85, 0.9),
        "Neptune" => Color::srgb(0.3, 0.45, 0.9),
        "Pluto" => Color::srgb(0.75, 0.65, 0.55),
        "Moon" | "Phobos" | "Deimos" | "Callisto" | "Ganymede" => Color::srgb(0.65, 0.65, 0.65),
        "Io" => Color::srgb(0.85, 0.75, 0.35),
        "Europa" => Color::srgb(0.85, 0.8, 0.7),
        "Titan" => Color::srgb(0.85, 0.6, 0.25),
        _ => Color::srgb(0.7, 0.7, 0.7),
    }
}

/// Everything needed to spawn a body.
#[derive(SystemParam)]
pub struct BodySpawner<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub materials: ResMut<'w, Assets<StandardMaterial>>,
    pub assets: Res<'w, AssetServer>,
    /// Present in the app (absent in some tests); gives Earth its night lights and clouds.
    pub earth_materials: Option<ResMut<'w, Assets<crate::earth::EarthMaterial>>>,
    /// Present in the app (absent in some tests); gives bodies with air their glow.
    pub atmospheres: Option<ResMut<'w, Assets<crate::atmosphere::AtmosphereMaterial>>>,
}

impl BodySpawner<'_, '_> {
    /// Spawn a body sphere at the origin; the caller's mode systems move it.
    /// The Sun gets an unlit emissive material and the scene's point light.
    pub fn spawn(&mut self, name: &str, radius_km: f64, color: Color) -> Entity {
        let e = spawn_body(
            &mut self.commands,
            &mut self.meshes,
            &mut self.materials,
            &self.assets,
            name,
            radius_km,
            color,
        );
        if let Some(atmospheres) = self.atmospheres.as_deref_mut() {
            crate::atmosphere::add_atmosphere(
                &mut self.commands,
                e,
                name,
                atmospheres,
                &mut self.meshes,
            );
        }
        if name == "Earth"
            && let Some(earth_materials) = self.earth_materials.as_deref_mut()
        {
            crate::earth::decorate_earth(
                &mut self.commands,
                e,
                earth_materials,
                &mut self.materials,
                &mut self.meshes,
                &self.assets,
            );
        }
        e
    }

    /// A user-made body: plain coloured sphere, no texture, light or rings, whatever its name.
    pub fn spawn_custom(&mut self, name: &str, radius_km: f64, color: Color) -> Entity {
        let material = StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.9,
            reflectance: 0.1,
            ..default()
        };
        self.commands
            .spawn((
                BodyMarker {
                    name: name.to_string(),
                    radius: 1.0,
                    radius_km,
                    builtin: false,
                },
                LineColor(color),
                Mesh3d(self.meshes.add(planet_mesh(1.0))),
                MeshMaterial3d(self.materials.add(material)),
                Transform::default(),
            ))
            .id()
    }
}

/// The Sun's light (also handed to whatever swallows the Sun).
pub fn sun_light() -> PointLight {
    PointLight {
        intensity: 1.5e9,
        range: 1.0e6,
        radius: 0.5,
        shadow_maps_enabled: false,
        ..default()
    }
}

fn spawn_body(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    name: &str,
    radius_km: f64,
    color: Color,
) -> Entity {
    let texture: Option<Handle<Image>> =
        texture_path(name).map(|p| assets.load(crate::bundle::asset(&p)));
    let is_sun = name == "Sun";
    let material = if is_sun {
        StandardMaterial {
            // Unlit shows base colour × texture; above 1.0 so the camera's bloom makes it glow.
            base_color: Color::LinearRgba(LinearRgba::rgb(2.6, 2.1, 1.5)),
            base_color_texture: texture,
            unlit: true,
            ..default()
        }
    } else {
        StandardMaterial {
            base_color: if texture.is_some() {
                Color::WHITE
            } else {
                color
            },
            base_color_texture: texture,
            perceptual_roughness: 0.9,
            reflectance: 0.1,
            ..default()
        }
    };
    let mut entity = commands.spawn((
        BodyMarker {
            builtin: true,
            name: name.to_string(),
            radius: 1.0,
            radius_km,
        },
        LineColor(color),
        Mesh3d(meshes.add(planet_mesh(1.0))),
        MeshMaterial3d(materials.add(material)),
        Transform::default(),
    ));
    if is_sun {
        entity.with_child(sun_light());
    }
    if name == "Saturn" {
        let ring = materials.add(StandardMaterial {
            base_color_texture: Some(
                assets.load(crate::bundle::asset("textures/2k_saturn_ring_alpha.png")),
            ),
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            perceptual_roughness: 1.0,
            ..default()
        });
        entity.with_child((
            Mesh3d(meshes.add(ring_mesh(1.24, 2.27, 128))),
            MeshMaterial3d(ring),
            Pickable::IGNORE,
        ));
    }
    entity.id()
}

/// Drawn offset of a moon from its planet at a date, for the given size mode.
pub fn moon_world_offset(
    m: &crate::physics::moons::MoonElements,
    days_since_j2000: f64,
    parent_radius_km: f64,
    parent_display_radius: f32,
    mode: SizeMode,
) -> Vec3 {
    let km = crate::physics::moons::moon_offset_km(m, days_since_j2000);
    Vec3::from_array(crate::scale::moon_display_offset(
        km.to_array(),
        parent_radius_km,
        parent_display_radius,
        mode,
    ))
}

/// Position of a real body in the facts table (Sun, planets outwards, then moons).
pub fn facts_index(name: &str) -> Option<usize> {
    BODY_FACTS.iter().position(|f| f.0 == name)
}

/// Local direction (on the unit planet mesh) of the texture's centre, u = v = 0.5:
/// the near side of a tidally locked moon.
pub fn texture_center_dir() -> Vec3 {
    use bevy::mesh::VertexAttributeValues as V;
    static DIR: std::sync::OnceLock<Vec3> = std::sync::OnceLock::new();
    *DIR.get_or_init(|| {
        let mesh = planet_mesh(1.0);
        let (Some(V::Float32x3(pos)), Some(V::Float32x2(uv))) = (
            mesh.attribute(Mesh::ATTRIBUTE_POSITION),
            mesh.attribute(Mesh::ATTRIBUTE_UV_0),
        ) else {
            return Vec3::X;
        };
        let closest = uv
            .iter()
            .enumerate()
            .min_by(|a, b| {
                let d = |u: &[f32; 2]| (u[0] - 0.5).powi(2) + (u[1] - 0.5).powi(2);
                d(a.1).total_cmp(&d(b.1))
            })
            .map_or(0, |(i, _)| i);
        Vec3::from_array(pos[closest]).normalize()
    })
}

/// Rotation of a tidally locked moon: tilted as usual, turned so its near side faces
/// `to_parent` (world direction from the moon to its planet).
pub fn tidal_rotation(name: &str, to_parent: Vec3) -> Quat {
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or(Vec3::X);
    axial_tilt(name) * Quat::from_rotation_arc(flat(texture_center_dir()), flat(to_parent))
}

/// Rotation that tilts a body's spin axis (and equator) by its axial tilt.
pub fn axial_tilt(name: &str) -> Quat {
    facts(name).map_or(Quat::IDENTITY, |f| Quat::from_rotation_z(f.3.to_radians()))
}

/// Width of each face of the Sun's shadow cube map, in texels.
pub const SHADOW_MAP_SIZE: usize = 2048;

/// Shadows (eclipses, ring shadows) in Enlarged mode only: at true size bodies are far
/// smaller than one texel of the Sun's shadow map.
pub fn shadows_follow_size_mode(mode: Res<SizeMode>, mut lights: Query<&mut PointLight>) {
    let on = *mode == SizeMode::Enlarged;
    for mut light in &mut lights {
        if light.shadow_maps_enabled != on {
            light.shadow_maps_enabled = on;
        }
    }
}

/// Size every body for the current [`SizeMode`] (meshes are unit spheres).
pub fn apply_size_mode(mode: Res<SizeMode>, mut bodies: Query<(&mut BodyMarker, &mut Transform)>) {
    for (mut body, mut t) in &mut bodies {
        let is_sun = body.builtin && body.name == "Sun";
        let r = display_radius(body.radius_km, is_sun, *mode);
        if body.radius != r {
            body.radius = r;
        }
        t.scale = Vec3::splat(r);
    }
}

/// UV sphere with its poles on Y (north = +Y = top of the texture), as the planet
/// textures and `body_rotation` expect. Bevy's own UV sphere has its poles on Z.
pub fn planet_mesh(radius: f32) -> Mesh {
    Sphere::new(radius)
        .mesh()
        .uv(64, 32)
        .rotated_by(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
}

/// Flat annulus in the XZ plane with u running from the inner (0) to the outer (1) edge,
/// matching the 1-D radial ring texture.
pub fn ring_mesh(inner: f32, outer: f32, segments: u32) -> Mesh {
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        positions.push([c * inner, 0.0, s * inner]);
        positions.push([c * outer, 0.0, s * outer]);
        let v = i as f32 / segments as f32;
        uvs.push([0.0, v]);
        uvs.push([1.0, v]);
    }
    for i in 0..segments {
        let b = i * 2;
        indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

#[derive(Resource)]
struct SkyboxImage {
    handle: Handle<Image>,
    ready: bool,
}

fn load_skybox(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(SkyboxImage {
        handle: assets.load(crate::bundle::asset("skybox/stars_cubemap.png")),
        ready: false,
    });
}

/// The six faces are stacked vertically in one PNG; reinterpret it as a cube map once loaded.
fn finish_skybox(
    mut commands: Commands,
    mut sky: ResMut<SkyboxImage>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<Entity, With<MainCamera>>,
) {
    if sky.ready {
        return;
    }
    let Some(mut image) = images.get_mut(&sky.handle) else {
        return;
    };
    if image.texture_descriptor.array_layer_count() == 1 {
        let layers = image.height() / image.width();
        if image.reinterpret_stacked_2d_as_array(layers).is_err() {
            error!("skybox image is not six stacked square faces");
            sky.ready = true;
            return;
        }
        image.texture_view_descriptor = Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::Cube),
            ..default()
        });
    }
    commands.entity(*camera).insert(Skybox {
        image: Some(sky.handle.clone()),
        brightness: 400.0,
        ..default()
    });
    sky.ready = true;
}

/// Quick left-click on a body selects it (longer presses are camera drags).
fn select_on_click(
    click: On<PointerClick>,
    bodies: Query<(), With<BodyMarker>>,
    mut selected: ResMut<Selected>,
) {
    if click.button == PointerButton::Primary
        && click.duration.as_secs_f32() < 0.3
        && bodies.contains(click.entity)
    {
        selected.0 = Some(click.entity);
    }
}

/// (name, equatorial radius km, sidereal rotation hours, axial tilt deg).
/// Tilts above 90° encode retrograde spin, so the hours are all positive.
const BODY_FACTS: [(&str, f64, f64, f32); 18] = [
    ("Sun", 696_000.0, 609.12, 7.25),
    ("Mercury", 2440.0, 1407.6, 0.03),
    ("Venus", 6052.0, 5832.5, 177.4),
    ("Earth", 6378.0, 23.934, 23.44),
    ("Mars", 3396.0, 24.62, 25.19),
    ("Jupiter", 71492.0, 9.925, 3.13),
    ("Saturn", 60268.0, 10.656, 26.73),
    ("Uranus", 25559.0, 17.24, 97.77),
    ("Neptune", 24764.0, 16.11, 28.32),
    ("Pluto", 1188.0, 153.3, 122.53),
    // Moons spin once per orbit (tidally locked); tilt is relative to the reference plane.
    // The Moon's axis is 1.54° from the ecliptic pole (6.68° from its own orbit's).
    ("Moon", 1737.4, 655.72, 1.54),
    ("Phobos", 11.27, 7.654, 0.0),
    ("Deimos", 6.2, 30.30, 0.0),
    ("Io", 1821.6, 42.46, 0.0),
    ("Europa", 1560.8, 85.23, 0.0),
    ("Ganymede", 2634.1, 171.71, 0.0),
    ("Callisto", 2410.3, 400.54, 0.0),
    ("Titan", 2574.7, 382.69, 0.0),
];

fn facts(name: &str) -> Option<&'static (&'static str, f64, f64, f32)> {
    BODY_FACTS.iter().find(|f| f.0 == name)
}

/// Equatorial radius in km of the Sun and planets.
pub fn radius_km(name: &str) -> Option<f64> {
    facts(name).map(|f| f.1)
}

/// Axial tilt then spin about the body's own axis, at the given simulation date.
pub fn body_rotation(name: &str, days_since_j2000: f64) -> Quat {
    let Some(&(_, _, hours, tilt)) = facts(name) else {
        return Quat::IDENTITY;
    };
    let turns = (days_since_j2000 * 24.0 / hours).rem_euclid(1.0);
    Quat::from_rotation_z(tilt.to_radians())
        * Quat::from_rotation_y((turns * std::f64::consts::TAU) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_spin_repeats_each_sidereal_day() {
        let a = body_rotation("Earth", 10.0);
        let b = body_rotation("Earth", 10.0 + 23.934 / 24.0);
        assert!(a.angle_between(b) < 1e-3, "angle {}", a.angle_between(b));
        let half = body_rotation("Earth", 10.0 + 0.5 * 23.934 / 24.0);
        assert!(a.angle_between(half) > 3.0);
    }

    #[test]
    fn earth_axis_tilted_23_degrees() {
        let axis = body_rotation("Earth", 0.0) * Vec3::Y;
        let tilt = axis.angle_between(Vec3::Y).to_degrees();
        assert!((tilt - 23.44).abs() < 0.01, "tilt {tilt}");
    }

    fn click(entity: Entity, secs: f32) -> PointerClick {
        use bevy::camera::NormalizedRenderTarget;
        use bevy::picking::backend::HitData;
        use bevy::picking::events::Pointer;
        use bevy::picking::pointer::{Location, PointerId};
        PointerClick {
            entity,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 1,
                        height: 1,
                    },
                    position: Vec2::ZERO,
                },
            ),
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 1.0, None, None),
            duration: std::time::Duration::from_secs_f32(secs),
            count: 1,
        }
    }

    fn click_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Selected>()
            .add_observer(select_on_click);
        let body = app
            .world_mut()
            .spawn(BodyMarker {
                name: "Mars".into(),
                radius: 1.0,
                radius_km: 3396.0,
                builtin: true,
            })
            .id();
        (app, body)
    }

    #[test]
    fn quick_click_selects_body() {
        let (mut app, body) = click_app();
        app.world_mut().trigger(click(body, 0.1));
        assert_eq!(app.world().resource::<Selected>().0, Some(body));
    }

    #[test]
    fn long_press_is_a_drag_not_a_selection() {
        let (mut app, body) = click_app();
        app.world_mut().trigger(click(body, 0.8));
        assert_eq!(app.world().resource::<Selected>().0, None);
    }

    #[test]
    fn planet_mesh_north_pole_is_up() {
        use bevy::mesh::VertexAttributeValues;
        let mesh = planet_mesh(1.0);
        let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!()
        };
        for (p, t) in pos.iter().zip(uv) {
            if t[1] == 0.0 {
                assert!(
                    (p[1] - 1.0).abs() < 1e-5,
                    "top texture row should sit at +Y, got {p:?}"
                );
            }
        }
    }

    fn spawn_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>();
        app
    }

    fn has_light(app: &App, e: Entity) -> bool {
        app.world().get::<Children>(e).is_some_and(|c| {
            c.iter()
                .any(|child| app.world().get::<PointLight>(child).is_some())
        })
    }

    #[test]
    fn size_mode_rescales_bodies() {
        use crate::scale::SizeMode;
        use bevy::ecs::system::RunSystemOnce;
        let mut app = spawn_app();
        app.init_resource::<SizeMode>();
        let earth = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn("Earth", 6378.0, Color::WHITE))
            .unwrap();
        app.world_mut().run_system_once(apply_size_mode).unwrap();
        assert_eq!(
            app.world().get::<Transform>(earth).unwrap().scale,
            Vec3::splat(2.0)
        );
        assert_eq!(app.world().get::<BodyMarker>(earth).unwrap().radius, 2.0);
        *app.world_mut().resource_mut::<SizeMode>() = SizeMode::True;
        app.world_mut().run_system_once(apply_size_mode).unwrap();
        let s = app.world().get::<Transform>(earth).unwrap().scale.x;
        assert!((s - 0.004_263_4).abs() < 1e-6, "scale {s}");
    }

    #[test]
    fn sun_casts_shadows_only_in_enlarged_mode() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = spawn_app();
        app.init_resource::<SizeMode>();
        let sun = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn("Sun", 696_000.0, Color::WHITE))
            .unwrap();
        let light = app
            .world()
            .get::<Children>(sun)
            .unwrap()
            .iter()
            .find(|c| app.world().get::<PointLight>(*c).is_some())
            .unwrap();
        app.world_mut()
            .run_system_once(shadows_follow_size_mode)
            .unwrap();
        assert!(
            app.world()
                .get::<PointLight>(light)
                .unwrap()
                .shadow_maps_enabled
        );
        *app.world_mut().resource_mut::<SizeMode>() = SizeMode::True;
        app.world_mut()
            .run_system_once(shadows_follow_size_mode)
            .unwrap();
        assert!(
            !app.world()
                .get::<PointLight>(light)
                .unwrap()
                .shadow_maps_enabled,
            "bodies are far below a shadow texel at true size"
        );
    }

    #[test]
    fn shadow_map_fits_modest_gpus() {
        // Six depth faces, 4 bytes per texel, always allocated.
        let bytes = 6 * SHADOW_MAP_SIZE * SHADOW_MAP_SIZE * 4;
        assert!(bytes <= 100 << 20, "{} MiB of video memory", bytes >> 20);
    }

    #[test]
    fn sun_is_bright_enough_to_bloom() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = spawn_app();
        let sun = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| s.spawn("Sun", 696_000.0, Color::WHITE))
            .unwrap();
        let handle = app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(sun)
            .unwrap()
            .0
            .clone();
        let mats = app.world().resource::<Assets<StandardMaterial>>();
        let c = mats.get(&handle).unwrap().base_color.to_linear();
        assert!(
            c.red > 1.0 && c.green > 1.0,
            "HDR colour so bloom picks it up: {c:?}"
        );
    }

    #[test]
    fn custom_body_named_sun_gets_no_builtin_extras() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = spawn_app();
        let (real, fake) = app
            .world_mut()
            .run_system_once(|mut s: BodySpawner| {
                (
                    s.spawn("Sun", 8.0, Color::WHITE),
                    s.spawn_custom("Sun", 2.0, Color::WHITE),
                )
            })
            .unwrap();
        assert!(app.world().get::<BodyMarker>(real).unwrap().builtin);
        assert!(has_light(&app, real));
        let marker = app.world().get::<BodyMarker>(fake).unwrap();
        assert!(!marker.builtin);
        assert!(
            !has_light(&app, fake),
            "a user body called Sun must not light the scene"
        );
        let mat = app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(fake)
            .unwrap()
            .0
            .clone();
        let mat = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(&mat)
            .unwrap();
        assert!(
            mat.base_color_texture.is_none(),
            "no real-Sun texture on a user body"
        );
    }

    #[test]
    fn moons_have_textures_and_radii() {
        assert_eq!(
            texture_path("Moon").as_deref(),
            Some("textures/2k_moon.jpg")
        );
        assert_eq!(texture_path("Io").as_deref(), Some("textures/moon_io.jpg"));
        for m in crate::physics::moons::moon_table() {
            assert_eq!(radius_km(m.name), Some(m.radius_km), "{}", m.name);
            assert!(texture_path(m.name).is_some(), "{}", m.name);
        }
    }

    #[test]
    fn titan_orbit_follows_saturns_equator() {
        use crate::physics::moons::moon;
        let titan = moon("Titan").unwrap();
        let max_lat = (0..64)
            .map(|i| {
                let o =
                    moon_world_offset(titan, i as f64 * 0.25, 60_268.0, 4.0, SizeMode::Enlarged);
                (o.y / o.length()).asin().to_degrees().abs()
            })
            .fold(0.0, f32::max);
        assert!((26.0..27.5).contains(&max_lat), "max latitude {max_lat}");
    }

    #[test]
    fn enlarged_io_clears_jupiter() {
        let io = crate::physics::moons::moon("Io").unwrap();
        let o = moon_world_offset(io, 0.0, 71_492.0, 4.44, SizeMode::Enlarged);
        assert!(o.length() > 4.44 + 0.3, "{}", o.length());
    }

    #[test]
    fn moons_keep_their_near_side_towards_the_planet() {
        let near = texture_center_dir();
        for dir in [
            Vec3::X,
            Vec3::new(-0.3, 0.0, 1.0),
            Vec3::new(0.5, 0.05, -0.7),
        ] {
            let q = tidal_rotation("Moon", dir);
            let facing = (q * near).angle_between(dir).to_degrees();
            assert!(
                facing < 4.0,
                "near side {facing}° off the planet direction {dir}"
            );
        }
    }

    #[test]
    fn moon_axis_is_close_to_the_ecliptic_pole() {
        let up = tidal_rotation("Moon", Vec3::X) * Vec3::Y;
        let tilt = up.angle_between(Vec3::Y).to_degrees();
        assert!((tilt - 1.54).abs() < 0.05, "tilt {tilt}");
    }

    #[test]
    fn known_radii() {
        assert_eq!(radius_km("Earth"), Some(6378.0));
        assert_eq!(radius_km("Jupiter"), Some(71492.0));
        assert_eq!(radius_km("Custom"), None);
    }

    #[test]
    fn texture_path_for_names() {
        assert_eq!(
            texture_path("Venus").as_deref(),
            Some("textures/2k_venus_surface.jpg")
        );
        assert_eq!(
            texture_path("Earth").as_deref(),
            Some("textures/2k_earth_daymap.jpg")
        );
        assert_eq!(
            texture_path("Jupiter").as_deref(),
            Some("textures/2k_jupiter.jpg")
        );
        assert_eq!(texture_path("Sun").as_deref(), Some("textures/2k_sun.jpg"));
        assert_eq!(texture_path("Custom"), None);
    }
}
