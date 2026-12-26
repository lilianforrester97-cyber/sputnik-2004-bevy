// провода и тросы парома: линии в один пиксель; ЛЭП и тросы вдали тают, провода деревни нет
// check: VIEW_PROJECTION_PERSPECTIVE
import super::world::{W, air};
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Out {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) solid: f32,
}

@vertex
fn vertex(@builtin(instance_index) instance: u32, @location(0) position: vec3f) -> Out {
    let p = (mesh_functions::get_world_from_local(instance) * vec4f(position, 1.)).xyz;
    return Out(position_world_to_clip(p), p, f32(mesh_functions::get_tag(instance)));
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    return vec4f(air(W.amb * mix(.24, .22, i.solid), i.world), max(i.solid, min(1., 160. / distance(i.world, W.cam))));
}
