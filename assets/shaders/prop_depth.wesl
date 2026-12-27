// глубина предметов: для отбора закрытого и для карт теней
// check: DEPTH_PREPASS, PREPASS_PIPELINE, VIEW_PROJECTION_PERSPECTIVE
// check: DEPTH_PREPASS, PREPASS_PIPELINE, VIEW_PROJECTION_PERSPECTIVE, GRASS
// check: DEPTH_PREPASS, PREPASS_PIPELINE, VIEW_PROJECTION_ORTHOGRAPHIC, MELT_NEAR, MAY_DISCARD
// check: DEPTH_PREPASS, PREPASS_PIPELINE, VIEW_PROJECTION_PERSPECTIVE, MELT_FAR, MAY_DISCARD
import super::prop_shape::{Vertex, place, melted};
import super::world::ign;
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct Out {
    @invariant @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) org: vec3f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let p = place(v);
    var o: Out;
    o.position = position_world_to_clip(p.world);
    o.org = p.org;
    return o;
}

@fragment
fn fragment(i: Out) {
    if melted(i.org, ign(i.position.xy)) { discard; }
}
