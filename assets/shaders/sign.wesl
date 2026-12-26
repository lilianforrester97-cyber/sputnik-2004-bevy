// картинки на вывесках и дорожных знаках: светятся в ответ на фары
// check: VIEW_PROJECTION_PERSPECTIVE
import super::world::{W, air, cloud_shade, head_light, snowy};
import super::lit::lit;
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;

// rgb: оттенок картинки; w: собственное свечение ночью, у номеров; у знаков 0, они отражают фары
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> tint: vec4f;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
}
struct Out {
    @invariant @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) uv: vec2f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let p = (mesh_functions::get_world_from_local(v.instance_index) * vec4f(v.position, 1.)).xyz;
    var o: Out;
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.uv = v.uv;
    return o;
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let face = normalize(cross(dpdy(p), dpdx(p)));
    var c = textureSample(picture, picture_sampler, i.uv).rgb * tint.rgb;
    c = snowy(c, face, p, 0.) * (1. - W.wet * .36);
    var o = lit(c, face, face, 0., p, i.position.xy, i.world.w, true).color;
    let E = normalize(p - W.cam);
    if tint.w > 0. { return vec4f(air(o + c * W.night * tint.w, p), 1.); }
    o += c * head_light(p, face, W.hp[0], W.hd[0]) * max(dot(-E, face), 0.) * .9;
    return vec4f(air(o, p), 1.);
}
