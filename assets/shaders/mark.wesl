// обводка выбранного в редакторе карты и круг кисти: линии поверх всего
// check: VIEW_PROJECTION_PERSPECTIVE
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

@vertex
fn vertex(@builtin(instance_index) instance: u32, @location(0) position: vec3f) -> @builtin(position) vec4f {
    return position_world_to_clip((mesh_functions::get_world_from_local(instance) * vec4f(position, 1.)).xyz);
}

@fragment
fn fragment() -> @location(0) vec4f {
    return vec4f(2.4, .95, .16, 1.);
}
