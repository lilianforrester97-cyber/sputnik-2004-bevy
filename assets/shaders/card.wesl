// карточки: портреты деревьев дальше 200 м и кресты травы. Тысячи копий одной сеткой, данные из буфера.
// check: VIEW_PROJECTION_PERSPECTIVE, PORTRAIT
// check: VIEW_PROJECTION_PERSPECTIVE, PORTRAIT, ALPHA_TO_COVERAGE
// check: VIEW_PROJECTION_PERSPECTIVE, GRASS
// check: VIEW_PROJECTION_PERSPECTIVE, GRASS, ALPHA_TO_COVERAGE
// check: VIEW_PROJECTION_PERSPECTIVE, GRASS, FLAT, ALPHA_TO_COVERAGE
import super::world::{W, sst, ign, vn, air, cloud_shade, distant, snowy, gust};
import super::lit::{lit, lit_open};
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Card {
    // портрет: место корня и номер плитки; трава: место корня; вид + 4 * ранг + 256, если ковёр редкий
    a: vec4f,
    // портрет: оттенок, ширина, высота, зеркало; трава: cos и sin поворота с размером, высота, оттенок
    b: vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> cards: array<Card>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var pictures: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var turns: texture_2d<f32>;
// ширина и высота четырёх видов травы
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> sizes: array<vec4f, 4>;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) uv: vec2f,
    // портрет: вправо; трава: нормаль плоскости
    @location(2) @interpolate(flat) side: vec3f,
    // оттенок и доля растворения
    @location(3) @interpolate(flat) t: vec2f,
}

const GONE: vec4f = vec4f(2., 2., 2., 1.);

@if(PORTRAIT)
// v: x от -0.5 до 0.5, y от 0 до 1, z номер карточки в квадрате
@vertex
fn vertex(@builtin(instance_index) instance: u32, @location(0) v: vec3f) -> Out {
    let c = cards[mesh_functions::get_tag(instance) + u32(v.z + .5)];
    var o: Out;
    o.position = GONE;
    let fd = sst(W.card - 16., W.card - 2., distance(c.a.xyz, W.cam));
    if c.b.z <= 0. || fd <= 0. { return o; }
    var to = W.cam.xz - c.a.xz;
    to /= max(length(to), .01);
    o.side = vec3f(to.y, 0., -to.x) * c.b.w;
    // низ картинки чуть ниже корня: у плитки пустые края
    let p = c.a.xyz + o.side * v.x * c.b.y + vec3f(0., (v.y - 10. / 256.) * c.b.z, 0.);
    let col = c.a.w - floor(c.a.w / 16.) * 16.;
    o.uv = (vec2f(col, floor(c.a.w / 16.)) + vec2f(v.x + .5, 1. - v.y)) / vec2f(16., 4.);
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.t = vec2f(c.b.x, fd);
    return o;
}

@if(GRASS)
// примятость под машиной и на её следу
fn pressed(g: vec2f) -> vec3f {
    var o = vec3f(0.);
    if W.adv < .5 || distance(g, W.press[0].xy) > 40. { return o; }
    for (var i = 0; i < 16; i++) {
        let d = g - W.press[i].xy;
        let l = length(d);
        let q = W.press[i].z * (1. - sst(.80, 1.35, l));
        if q > o.z { o = vec3f(d / (l + .05), q); }
    }
    return o;
}

@if(GRASS)
// куст сжимается в ноль, где травы нужно меньше, чем его ранг; у края радиуса сжимаются все
fn grown(org: vec2f, code: u32) -> f32 {
    let d = distance(org, W.cam.xz);
    let rank = f32((code >> 2u) & 63u) / 64.;
    var want = 1.;
    var k = 1.;
    if (code & 256u) == 0u { want = 1. - .38 * clamp((d - 26.) / 8., 0., 1.) - .26 * clamp((d - 51.) / 8., 0., 1.) - .36 * clamp((d - 78.) / 12., 0., 1.); }
    else { k = mix(1., sst(76., 90., d), W.two); }
    // за 150 м вместо креста одна карточка, они растут друг из друга
    let far = sst(144., 156., d);
@if(FLAT)
    k *= far;
@if(!FLAT)
    k *= 1. - far;
    return k * sst(rank, rank + .07, want * 1.08) * (1. - sst(W.grass * .72, W.grass, d));
}

@if(GRASS && FLAT)
// одна карточка, повёрнутая к камере: без ветра и примятости
@vertex
fn vertex(@builtin(instance_index) instance: u32, @location(0) v: vec3f) -> Out {
    let c = cards[mesh_functions::get_tag(instance) + u32(v.z + .5)];
    var o: Out;
    o.position = GONE;
    if c.b.z <= 0. { return o; }
    let code = u32(c.a.w + .5);
    let grow = grown(c.a.xz, code);
    if grow <= 0. { return o; }
    let kind = code & 3u;
    let e = normalize(W.cam.xz - c.a.xz);
    let turn = select(-1., 1., fract(c.b.w * 37.) > .5);
    let p = c.a.xyz + (vec3f(e.y, 0., -e.x) * v.x * sizes[kind].x * .5 * turn * length(c.b.xy) + vec3f(0., v.y * sizes[kind].y * c.b.z, 0.)) * grow;
    o.uv = vec2f((f32(kind) * 256. + mix(4.5, 251.5, v.x * .5 + .5)) / 1024., mix(252., 4., v.y) / 256.);
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.side = normalize(vec3f(e.x * .35, 1.15, e.y * .35));
    o.t = vec2f(c.b.w, 1.);
    return o;
}

@if(GRASS && !FLAT)
// v: x от -1 до 1, y от 0 до 1, z номер куста * 2 + номер плоскости
@vertex
fn vertex(@builtin(instance_index) instance: u32, @location(0) v: vec3f) -> Out {
    let n = u32(v.z + .5);
    let c = cards[mesh_functions::get_tag(instance) + n / 2u];
    var o: Out;
    o.position = GONE;
    if c.b.z <= 0. { return o; }
    let code = u32(c.a.w + .5);
    let grow = grown(c.a.xz, code);
    if grow <= 0. { return o; }
    let kind = code & 3u;
    let half = sizes[kind].x * .5;
    let second = (n & 1u) == 1u;
    // две плоскости под 0.4 и 0.4 + 90 градусов
    let a = select(.4, 1.9707963, second);
    let ca = cos(a);
    let sa = sin(a);
    let turn = c.b.xy;
    let along = vec2f(ca * turn.x + sa * turn.y, sa * turn.x - ca * turn.y);
    let across = vec2f(-sa * turn.x + ca * turn.y, ca * turn.x + sa * turn.y);
    o.side = normalize(vec3f(across.x, 0., across.y));
    let pk = pressed(c.a.xz);
    let gu = gust(c.a.xz);
    var p = vec3f(along.x * half * v.x, sizes[kind].y * c.b.z * v.y * (1. - .84 * pk.z), along.y * half * v.x);
    if v.y > 0. {
        let s = W.sway.x * 1.2 + c.a.x * .17 + c.a.z * .14;
        let g = W.wind.w * mix(1., .55 + .9 * gu, W.adv) * (1. - pk.z);
        p += vec3f(W.wind.x, 0., W.wind.y) * (sin(s) * .5 + sin(s * 1.5 + 1.) * .15 + .55 * W.wind.z) * g + vec3f(pk.x, 0., pk.y) * pk.z * .42;
    }
    p = c.a.xyz + p * grow;
    // у второй плоскости картинка зеркальна; края плитки отступают на 4.5 точки
    let x = select(v.x, -v.x, second) * .5 + .5;
    o.uv = vec2f((f32(kind) * 256. + mix(4.5, 251.5, x)) / 1024., mix(252., 4., v.y) / 256.);
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.t = vec2f(c.b.w * mix(1., .92 + .16 * gu, W.adv), 1.);
    return o;
}

struct Pixel {
    @location(0) color: vec4f,
}

@fragment
fn fragment(i: Out) -> Pixel {
    let p = i.world.xyz;
    let px = dpdx(i.uv);
    let py = dpdy(i.uv);
    let size = vec2f(textureDimensions(pictures));
    let m = .5 * log2(max(dot(px * size, px * size), dot(py * size, py * size)));
@if(PORTRAIT) {
    let mip = clamp(m, 0., 4.);
    let c = textureSampleLevel(pictures, smp, i.uv, mip);
    var al = c.a * (1. + mip * .24);
    let t = textureSampleLevel(turns, smp, i.uv, min(mip, 2.)).xyz * 2. - 1.;
}
@if(GRASS) {
    let c = textureSample(pictures, smp, i.uv);
    var al = c.a * (1. + max(m, 0.) * .28);
    let t = textureSample(turns, smp, i.uv).xyz * 2. - 1.;
}
    let edge = max(fwidth(al), .0001);
@if(PORTRAIT)
    if ign(i.position.xy) >= i.t.y { discard; }
@if(ALPHA_TO_COVERAGE) {
    // край картинки сглаживается выборками точки
    al = (al - .5) / edge + .5;
    if al < .02 { discard; }
    al = clamp(al, 0., 1.);
}
@if(!ALPHA_TO_COVERAGE) {
    if al < .5 { discard; }
    al = 1.;
}
    var albedo = pow(c.rgb, vec3f(2.2)) * i.t.x;
    let D = distance(p, W.cam);
    let E = (p - W.cam) / max(D, .001);
@if(PORTRAIT) {
    let back = normalize(vec3f(-E.x, 0., -E.z));
    let n = normalize(i.side * t.x + vec3f(0., t.y, 0.) + back * max(t.z, .05));
    albedo = snowy(distant(albedo, D), n, p, .92) * (1. - W.wet * .16);
    let l = lit_open(albedo, n, 1., i.world.w);
    let g = max(dot(E, W.sun_dir), 0.);
    let o = l.color + albedo * vec3f(1.1, 1., .7) * l.sun * (.01 + .11 * g * g * g * g);
}
@if(FLAT) {
    albedo = snowy(albedo, vec3f(0., 1., 0.), p, .75 * sst(-.1, .5, 1. - i.uv.y)) * (1. - W.wet * .16);
    let o = lit(albedo, i.side, i.side, 1., p, i.position.xy, i.world.w, false).color;
}
@if(GRASS && !FLAT) {
    let f = normalize(i.side);
    let front = select(t.z, -t.z, dot(-E, f) < 0.);
    let q = normalize(f * front + vec3f(0., t.y, 0.) + normalize(cross(vec3f(0., 1., 0.), f)) * t.x + 1e-5);
    let n = normalize(vec3f(0., .75, 0.) + q);
    albedo = snowy(albedo, vec3f(0., 1., 0.), p, .75 * sst(-.1, .5, 1. - i.uv.y)) * (1. - W.wet * .16);
    let o = lit(albedo, n, n, 1., p, i.position.xy, i.world.w, true).color;
}
    return Pixel(vec4f(air(o, p), al));
}
