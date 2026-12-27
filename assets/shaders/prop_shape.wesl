// lib: вершина предмета. Одна функция для кадра, глубины и теней, иначе по кронам пойдёт рябь.
import super::world::{W, sst, pressed, gust};
import bevy_pbr::render::mesh_functions;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    // место в 16 бит на ось; в w масштаб модели, шаг 1/8 м
    @location(0) position: vec4f,
    // линейный цвет
    @location(1) color: vec4f,
    // вид поверхности, качание, своя тень, код коры и листвы
    @location(2) ax: vec4f,
    // место на плитке коры и листвы, x 1024
    @location(3) au: vec2i,
}
struct Placed {
    world: vec3f,
    local: vec3f,
    org: vec3f,
    tint: f32,
}

fn place(v: Vertex) -> Placed {
    let M = mesh_functions::get_world_from_local(v.instance_index);
    var o: Placed;
    o.local = v.position.xyz * (round(v.position.w * 32767.) / 8.);
    o.world = (M * vec4f(o.local, 1.)).xyz;
    o.org = M[3].xyz;
    o.tint = f32(mesh_functions::get_tag(v.instance_index) & 0xffffu) / 65535. + .5;
@if(GRASS) {
    // под колёсами трава лежит, порывы ветра высветляют её
    o.local.y *= 1. - .84 * pressed(o.org.xz).z;
    o.world = (M * vec4f(o.local, 1.)).xyz;
    o.tint *= mix(1., .92 + .16 * gust(o.org.xz), W.adv);
}
    // в картах теней ветра нет, как и в игре
@if(!VIEW_PROJECTION_ORTHOGRAPHIC) {
    if v.ax.y > 0. {
        let g = v.ax.y * W.wind.w * (1. - sst(90., 122., distance(o.org.xz, W.cam.xz)));
        if g > 0. {
            let a = W.sway.x + o.org.x * .13 + o.org.z * .11 + o.local.x * .08;
            o.world += vec3f(W.wind.x, 0., W.wind.y) * (sin(a) * .5 + sin(a * 1.7 + 1.) * .15 + .55 * W.wind.z) * g;
            if floor(v.ax.x * 255. + .5) == 3. { o.world += M[1].xyz * (g * sin(a * 1.9 + o.local.y * .7) * .05); }
        }
    }
}
@if(GRASS)
    // к краю радиуса куст сжимается в ноль
    o.world = mix(o.world, o.org, sst(W.grass * .72, W.grass, distance(o.org.xz, W.cam.xz)));
    return o;
}

// выбросить пиксель тающего дерева: дырки одной ступени точно закрыты другой
fn melted(org: vec3f, gr: f32) -> bool {
    let d = distance(org, W.cam);
@if(MELT_NEAR)
    return gr < sst(W.mid - 6., W.mid + 5., d);
@if(MELT_FAR)
    return gr >= sst(W.mid - 6., W.mid + 5., d) || gr < sst(W.card - 16., W.card - 2., d);
@if(!MELT_NEAR && !MELT_FAR)
    return false;
}
