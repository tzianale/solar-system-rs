// Atmosphere shell: additive glow, strongest where the line of sight grazes the shell
// (the limb) and only on the side facing the star.
import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::view,
};

struct AtmosphereParams {
    color: vec4<f32>,
    sun_position: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> atmo: AtmosphereParams;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let v = normalize(view.world_position - in.world_position.xyz);
    let l = normalize(atmo.sun_position.xyz - in.world_position.xyz);
    let rim = pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 3.0);
    let day = smoothstep(-0.25, 0.45, dot(n, l));
    // Capped at white so the shell alone never crosses the bloom threshold (only the Sun glows).
    let glow = min(atmo.color.rgb * atmo.color.a * rim * day, vec3(1.0));
    // Bevy draws AlphaMode::Add as premultiplied blending: alpha 0 means "add the colour".
    return vec4(glow, 0.0);
}
