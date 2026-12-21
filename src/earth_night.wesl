// Earth: standard PBR lighting, plus city lights on the side facing away from the Sun.
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
};

struct NightParams {
    sun_position: vec4<f32>,
    strength: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var night_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var night_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> night: NightParams;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);

    // 1 on the night side, 0 in daylight, with a soft band at the terminator.
    let to_sun = normalize(night.sun_position.xyz - in.world_position.xyz);
    let facing = dot(normalize(in.world_normal), to_sun);
    let darkness = 1.0 - smoothstep(-0.12, 0.08, facing);
    let lights = textureSample(night_texture, night_sampler, in.uv).rgb;
    out.color = vec4(out.color.rgb + lights * darkness * night.strength, out.color.a);

    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
