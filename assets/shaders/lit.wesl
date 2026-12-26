// lib: солнце с тенями и рассеянный свет. Карты теней делает Bevy, край у них свой: резкий у колёс, мягкий от крон.
import super::world::{W, PI, sst, sat, ign, point_lights};
import bevy_pbr::render::{
    mesh_view_bindings as views,
    shadows::world_to_directional_light_local,
    shadow_sampling::sample_shadow_map_hardware,
};

// точка i из n на диске, повёрнутом на phi
fn disc(i: i32, n: f32, phi: f32) -> vec2f {
    let r = sqrt((f32(i) + .5) / n);
    let a = f32(i) * 2.39996323 + phi;
    return vec2f(cos(a), sin(a)) * r;
}

fn cascade(i: u32, p: vec3f, px: vec2f, soft: bool) -> f32 {
    let q = world_to_directional_light_local(0u, i, vec4f(p, 1.));
    if q.w == 0. { return 1.; }
    let m = views::lights.directional_lights[0].cascades[i].clip_from_world;
    let texel = views::lights.directional_lights[0].cascades[i].texel_size;
    let layer = i32(views::lights.directional_lights[0].depth_texture_base_index + i);
    // долей карты и единиц глубины на метр; глубина обратная: ближе к солнцу больше
    let T = .5 * length(vec3f(m[0].x, m[1].x, m[2].x));
    let Z = length(vec3f(m[0].z, m[1].z, m[2].z));
    let phi = 2. * PI * ign(px);
    let d = q.z + (.05 + texel * 1.2) * Z;
    let r = 2.2 * texel * T;
    var s = 0.;
    for (var k = 0; k < 5; k++) { s += sample_shadow_map_hardware(q.xy + disc(k, 5., phi) * r, d, layer); }
    s *= .2;
    if soft {
        // есть ли заслон выше 2.2 м и выше 8 м
        var a = 0.;
        var b = 0.;
        for (var k = 0; k < 4; k++) {
            let o = disc(k, 4., phi) * T;
            a += sample_shadow_map_hardware(q.xy + o * .30, q.z + 2.2 * Z, layer);
            b += sample_shadow_map_hardware(q.xy + o * .75, q.z + 8. * Z, layer);
        }
        a = 1. - a * .25;
        b = 1. - b * .25;
        if a + b > .01 {
            let w = (.05 + .20 * a + .50 * b) * T;
            var t = 0.;
            for (var k = 0; k < 9; k++) { t += sample_shadow_map_hardware(q.xy + disc(k, 9., phi) * w, d + .02 * Z, layer); }
            s = mix(s, t / 9., sst(0., .25, a + b));
        }
    }
    return s;
}

// 1 на солнце, 0 в тени; n: грань
fn sun_shadow(p0: vec3f, n: vec3f, px: vec2f, soft: bool) -> f32 {
    if W.sun.x + W.sun.y + W.sun.z <= .02 || views::lights.n_directional_lights == 0u { return 1.; }
    if views::lights.directional_lights[0].num_cascades < 2u { return 1.; }
    let z = -(views::view.view_from_world * vec4f(p0, 1.)).z;
    let far = views::lights.directional_lights[0].cascades[1].far_bound;
    if z >= far { return 1.; }
    let near = views::lights.directional_lights[0].cascades[0].far_bound;
    let p = p0 + n * .02;
    var s = 1.;
    let k = clamp((z - near * .9) / (near * .1), 0., 1.);
    if k <= 0. { s = cascade(0u, p, px, soft); }
    else if k >= 1. { s = cascade(1u, p, px, soft); }
    else { s = mix(cascade(0u, p, px, soft), cascade(1u, p, px, soft), k); }
    return mix(s, 1., sst(far * .927, far, z));
}

struct Lit {
    color: vec3f,
    // солнце в этой точке с множителем пи: для бликов и просвечивания листвы
    sun: vec3f,
}
// n: нормаль для солнца и неба; face: грань, для ламп; leaf: 1 у листвы; cl: тень облака
fn lit(albedo: vec3f, n: vec3f, face: vec3f, leaf: f32, p: vec3f, px: vec2f, cl: f32, soft: bool) -> Lit {
    let dq = dot(n, W.sun_dir);
    let k = mix(sat(dq), max(sat(dq), .26 + .46 * sat(-dq)), leaf);
    var sh = cl;
    if k > 0. && cl > 0. { sh *= sun_shadow(p, face, px, soft && W.adv > .5); }
    let s = W.sun * sh;
    var o: Lit;
    o.color = albedo * (s * k + mix(W.amb_g, W.amb, n.y * .5 + .5)) + point_lights(p, normalize(face + vec3f(0., .4, 0.) * leaf)) * albedo * .9;
    o.sun = s * PI;
    return o;
}
// то же без теней: для карточек дальше карт теней
fn lit_open(albedo: vec3f, n: vec3f, leaf: f32, cl: f32) -> Lit {
    let dq = dot(n, W.sun_dir);
    let k = mix(sat(dq), max(sat(dq), .26 + .46 * sat(-dq)), leaf);
    let s = W.sun * cl;
    var o: Lit;
    o.color = albedo * (s * k + mix(W.amb_g, W.amb, n.y * .5 + .5));
    o.sun = s * PI;
    return o;
}
