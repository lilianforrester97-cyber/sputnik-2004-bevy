// глубина земли, дорог и прочих сеток без ветра: место в вершине не сжато, иначе на стыках плиток были бы щели
// check: DEPTH_PREPASS, PREPASS_PIPELINE, VIEW_PROJECTION_PERSPECTIVE
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Out { @invariant @builtin(position) position: vec4f }

@vertex
fn vertex(@builtin(instance_index) instance_index: u32, @location(0) position: vec3f) -> Out {
    return Out(position_world_to_clip((mesh_functions::get_world_from_local(instance_index) * vec4f(position, 1.)).xyz));
}
