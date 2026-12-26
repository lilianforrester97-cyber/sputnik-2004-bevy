// машины: краска, пыль и грязь, капли, лампы. Данные каждой машины в общем буфере, номер в метке сетки.
// check: VIEW_PROJECTION_PERSPECTIVE
// check: VIEW_PROJECTION_PERSPECTIVE, GLASS
import super::world::{W, sst, h21, pn, air, sky_grad, cloud_shade, paint, snowy};
import super::lit::lit;
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Car {
    // цвет краски
    paint: vec4f,
    // свет: фара, лампочка, противотуманка, красный, левый и правый поворот, задний ход
    lamps: array<vec4f, 7>,
    // пыль, грязь, капли; 1 у своей машины
    dirt: vec4f,
    // плоскость под колёсами: от неё считается высота грязи
    base: vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> cars: array<Car>;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
    // нормаль и блеск
    @location(1) normal: vec4f,
    // половина цвета; вид / 16, у стекла прозрачность
    @location(2) color: vec4f,
}
struct Out {
    @invariant @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) normal: vec4f,
    @location(2) color: vec4f,
    @location(3) local: vec3f,
    @location(4) own: vec3f,
    @location(5) @interpolate(flat) car: u32,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let M = mesh_functions::get_world_from_local(v.instance_index);
    let p = (M * vec4f(v.position, 1.)).xyz;
    var o: Out;
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.normal = vec4f(normalize((M * vec4f(v.normal.xyz, 0.)).xyz), v.normal.w);
    o.color = vec4f(v.color.rgb * 2., v.color.w);
    o.local = v.position;
    o.own = v.normal.xyz;
    o.car = mesh_functions::get_tag(v.instance_index);
    return o;
}

struct Soil { color: vec3f, amount: f32 }

// пыль лежит тонкой плёнкой, внизу гуще; грязь поднимается от порогов и колёс брызгами
fn soil(c0: vec3f, glass: f32, dirt: vec4f, base: vec4f, p: vec3f, op: vec3f, on: vec3f) -> Soil {
    var o = Soil(c0, 0.);
    if W.adv < .5 || dirt.x + dirt.y < .004 { return o; }
    let hy = dot(p, base.xyz) - base.w;
    let n1 = pn(op * 1.6 + 3.);
    let n2 = pn(op * vec3f(4.2, 5., 4.2) + 11.);
    let n3 = pn(op * 14. + 5.);
    let film = .32 + .54 * (1. - sst(.05, 1.4, hy)) + .22 * max(on.y, 0.) + (n1 - .5) * .40 + (n2 - .5) * .20 + (n3 - .5) * .08;
    let du = dirt.x * clamp(film, 0., 1.) * (1. - glass * .5);
    let high = .12 + 1.08 * dirt.y;
    let e = hy + ((n1 - .5) * .60 + (n2 - .5) * .36 + (n3 - .5) * .12) * high;
    let body = 1. - sst(high * .28, high * 1.12, e);
    let spl = sst(.50, .92, n3 * .55 + n2 * .45) * (1. - sst(high * .7, high * 2.2, hy));
    let mu = sst(0., .30, dirt.y) * (body + spl * .7 * (1. - body)) * (.80 + .20 * dirt.y) * (1. - glass * .55);
    o.color = mix(o.color, vec3f(.36, .285, .21) * (.92 + .16 * n2) * (1. - .4 * W.wet), du * .90);
    o.color = mix(o.color, mix(vec3f(.128, .084, .052), vec3f(.062, .042, .027), min(1., W.wet * 1.4)) * (.84 + .32 * n2), mu * .95);
    o.amount = max(du * .8, mu);
    return o;
}

// капли на своей машине: наклон нормали
fn drops(amount: f32, op: vec3f, on: vec3f, px: f32) -> vec3f {
    if W.adv < .5 || amount <= .02 { return vec3f(0.); }
    let a = abs(on);
    let roof = a.y > .62;
    let q = select(vec2f(op.x + op.z, op.y), op.xz, roof);
    let g = q * 30.;
    let i = floor(g);
    let f = fract(g) - .5;
    let h = h21(i);
    let r = .12 + .30 * fract(h * 17.);
    let lf = fract(W.time * .07 + h * 5.);
    let o = f - (vec2f(h21(i + 3.1), h21(i + 8.7)) - .5) * .45;
    var n = vec2f(0.);
    if length(o) / r < 1. { n = o / r * step(h, amount * .75) * sst(0., .1, lf) * (1. - sst(.8, 1., lf)); }
    if !roof {
        let g2 = vec2f(q.x * 13., q.y * 2.2 + W.time * .55 * (.4 + h21(vec2f(floor(q.x * 13.), 1.))));
        let f2 = fract(g2) - .5;
        if h21(floor(g2) + 41.) < amount * .5 && abs(f2.x) < .16 * (.6 + f2.y) { n += vec2f(f2.x * 5., .1); }
    }
    n *= (1. - sst(.16, .42, px * 30.)) * .42;
    if roof { return vec3f(n.x, 0., n.y); }
    return vec3f(n.x * sign(on.z + .001) * a.z, n.y, n.x * a.x);
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let face = normalize(cross(dpdy(p), dpdx(p)));
    let px = max(length(dpdx(i.local)), length(dpdy(i.local)));
    let D = distance(p, W.cam);
    let N = normalize(i.normal.xyz);
    let gloss = i.normal.w;
    let dirt = cars[i.car].dirt;
    let own = dirt.w > .5;
@if(GLASS) {
    let glass = 1.;
    let kind = 0.;
}
@if(!GLASS) {
    let kind = floor(i.color.w * 16. + .5);
    let glass = select(0., .6, kind >= 2.);
}
    var c = i.color.rgb;
    if kind == 1. { c *= cars[i.car].paint.rgb; }
    let s = soil(c, glass, dirt, cars[i.car].base, p, i.local, i.own);
    c = s.color;
    var drop = vec3f(0.);
    if own {
        drop = drops(dirt.z, i.local, i.own, px);
        if dirt.z > .02 && W.adv > .5 { c *= 1. - .14 * dirt.z * (1. - glass); }
    }
@if(!GLASS) {
    c = paint(c, i.local, select(.02, .035, kind == 1.), D);
    c = snowy(c, face, p, 0.);
    c *= 1. - W.wet * .09;
}
    let l = lit(c, N, face, 0., p, i.position.xy, i.world.w, true);

    // небо в краске: слабый блеск, не зеркало
    let n = normalize(N + drop * .8);
    let E = (p - W.cam) / max(D, .001);
    let R = reflect(E, n);
    let e = 1. - clamp(dot(-E, n), 0., 1.);
    let fz = e * e * e * e;
    var gs = gloss * (1. + W.wet * .5);
    let sky = mix(W.amb_g * .55, select(W.amb_g * .5, sky_grad(vec3f(R.x, max(R.y, 0.), R.z)), R.y > -.05), sst(-.12, .10, R.y));
    var k = gs * (.16 + select(.84, .50, kind == 1.) * fz);
    if own { k *= .45 - s.amount * .4; gs *= .22 - s.amount * .2; }
    else { k *= 1. - s.amount * .85; gs *= 1. - s.amount * .9; }
    let g = max(dot(R, W.sun_dir), 0.);
    let shine = sky * k + l.sun * pow(g, 80.) * gs * 1.5 + l.sun * step(.02, dot(drop, drop)) * pow(g, 24.) * .25;
@if(GLASS) {
    let al = clamp(i.color.w + fz * .28 + s.amount * .6, 0., .94);
    return vec4f(air((l.color * al + shine) / max(al, .02), p) * al, al);
}
@if(!GLASS) {
    var o = l.color + shine;
    if kind >= 2. { o += cars[i.car].lamps[u32(kind) - 2u].rgb; }
    return vec4f(air(o, p), 1.);
}
}
