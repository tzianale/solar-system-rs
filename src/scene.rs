//! Shared 3D scene pieces: body meshes, Sun light, skybox, selection.

use crate::camera::MainCamera;
use bevy::asset::RenderAssetUsages;
use bevy::light::Skybox;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::picking::events::PointerClick;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureViewDescriptor, TextureViewDimension};

/// Bodies that have a texture in `assets/textures`.
const TEXTURED: [&str; 10] =
    ["Sun", "Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune", "Pluto"];

/// Asset path of the surface texture for a named body, if one exists.
pub fn texture_path(name: &str) -> Option<String> {
    match name {
        "Venus" => Some("textures/2k_venus_surface.jpg".into()),
        "Earth" => Some("textures/2k_earth_daymap.jpg".into()),
        n if TEXTURED.contains(&n) => Some(format!("textures/2k_{}.jpg", n.to_lowercase())),
        _ => None,
    }
}

/// A simulated body (Sun, planet or user-added). Lives on the entity with the mesh.
#[derive(Component, Debug, Clone)]
pub struct BodyMarker {
    pub name: String,
    pub radius: f32,
}

/// The body the camera is following, if any.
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
            .insert_resource(GlobalAmbientLight { color: Color::WHITE, brightness: 60.0, ..default() })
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
        _ => Color::srgb(0.7, 0.7, 0.7),
    }
}

/// Spawn a body sphere at the origin; the caller's mode systems move it.
/// The Sun gets an unlit emissive material and the scene's point light.
pub fn spawn_body(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    name: &str,
    radius_world: f32,
    color: Color,
) -> Entity {
    let texture: Option<Handle<Image>> = texture_path(name).map(|p| assets.load(p));
    let is_sun = name == "Sun";
    let material = if is_sun {
        StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: texture.clone(),
            emissive: LinearRgba::rgb(4.0, 3.2, 2.0),
            emissive_texture: texture,
            unlit: true,
            ..default()
        }
    } else {
        StandardMaterial {
            base_color: if texture.is_some() { Color::WHITE } else { color },
            base_color_texture: texture,
            perceptual_roughness: 0.9,
            reflectance: 0.1,
            ..default()
        }
    };
    let mut entity = commands.spawn((
        BodyMarker { name: name.to_string(), radius: radius_world },
        LineColor(color),
        Mesh3d(meshes.add(Sphere::new(radius_world).mesh().uv(64, 32))),
        MeshMaterial3d(materials.add(material)),
        Transform::default(),
    ));
    if is_sun {
        entity.with_child(PointLight {
            intensity: 1.0e10,
            range: 1.0e6,
            radius: radius_world,
            shadow_maps_enabled: false,
            ..default()
        });
    }
    if name == "Saturn" {
        let ring = materials.add(StandardMaterial {
            base_color_texture: Some(assets.load("textures/2k_saturn_ring_alpha.png")),
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            perceptual_roughness: 1.0,
            ..default()
        });
        entity.with_child((
            Mesh3d(meshes.add(ring_mesh(radius_world * 1.24, radius_world * 2.27, 128))),
            MeshMaterial3d(ring),
            Pickable::IGNORE,
        ));
    }
    entity.id()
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
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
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
    commands.insert_resource(SkyboxImage { handle: assets.load("skybox/stars_cubemap.png"), ready: false });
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
    let Some(mut image) = images.get_mut(&sky.handle) else { return };
    if image.texture_descriptor.array_layer_count() == 1 {
        let layers = image.height() / image.width();
        if image.reinterpret_stacked_2d_as_array(layers).is_err() {
            error!("skybox image is not six stacked square faces");
            sky.ready = true;
            return;
        }
        image.texture_view_descriptor =
            Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    }
    commands.entity(*camera).insert(Skybox { image: Some(sky.handle.clone()), brightness: 400.0, ..default() });
    sky.ready = true;
}

/// Quick left-click on a body selects it (longer presses are camera drags).
fn select_on_click(click: On<PointerClick>, bodies: Query<(), With<BodyMarker>>, mut selected: ResMut<Selected>) {
    if click.button == PointerButton::Primary
        && click.duration.as_secs_f32() < 0.3
        && bodies.contains(click.entity)
    {
        selected.0 = Some(click.entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_path_for_names() {
        assert_eq!(texture_path("Venus").as_deref(), Some("textures/2k_venus_surface.jpg"));
        assert_eq!(texture_path("Earth").as_deref(), Some("textures/2k_earth_daymap.jpg"));
        assert_eq!(texture_path("Jupiter").as_deref(), Some("textures/2k_jupiter.jpg"));
        assert_eq!(texture_path("Sun").as_deref(), Some("textures/2k_sun.jpg"));
        assert_eq!(texture_path("Custom"), None);
    }
}
