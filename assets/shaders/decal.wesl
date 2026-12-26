// трещины, заплатки и ямы на асфальте; у ямы видна глубина
// check: VIEW_PROJECTION_PERSPECTIVE
import super::world::{W, sst, air, cloud_shade};
import super::lit::lit;
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var relief: texture_2d<f32>;
// x: глубина ямы, делённая на ширину
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> depth: vec4f;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    // направления ширины и длины по поверхности
    @location(2) tx: vec3f,
    @location(3) ty: vec3f,
}
struct Out {
    @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) uv: vec2f,
    @location(2) tx: vec3f,
    @location(3) ty: vec3f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let p = (mesh_functions::get_world_from_local(v.instance_index) * vec4f(v.position, 1.)).xyz;
    var o: Out;
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.uv = v.uv;
    o.tx = v.tx;
    o.ty = v.ty;
    return o;
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let face = normalize(cross(dpdy(p), dpdx(p)));
    let dx = dpdx(i.uv);
    let dy = dpdy(i.uv);
    let L = distance(p, W.cam);
    let al = textureSampleGrad(picture, smp, i.uv, dx, dy).a * (1. - sst(.35, .8, W.snow)) * sst(160., 90., L);
    if al < .004 { discard; }
    var uv = i.uv;
    if depth.x > 0. && al > .4 {
        let E = (W.cam - p) / max(L, .001);
        let step_ = -vec2f(dot(E, i.tx), dot(E, i.ty)) / max(E.y, .15) * depth.x / 16.;
        var h = 0.;
        for (var k = 0; k < 16; k++) {
            if 1. - textureSampleLevel(relief, smp, uv, 0.).a <= h { break; }
            uv += step_;
            h += 1. / 16.;
        }
        uv = clamp(uv, vec2f(0.), vec2f(1.));
    }
    let c = textureSampleGrad(picture, smp, uv, dx, dy).rgb * (1. - W.wet * .42);
    let t = textureSampleGrad(relief, smp, uv, dx, dy).xyz * 2. - 1.;
    let n = normalize(vec3f(0., 1., 0.) + i.tx * t.x * .9 + i.ty * t.y * .9);
    return vec4f(air(lit(c, n, face, 0., p, i.position.xy, i.world.w, true).color, p), al);
}
