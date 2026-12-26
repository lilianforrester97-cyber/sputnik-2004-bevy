// частицы: каждая считается из своего номера и времени, процессор меняет только общие значения (fx.js, docs/spec-sky-terrain-fx.md, 6)
// check: VIEW_PROJECTION_PERSPECTIVE, RAIN
// check: VIEW_PROJECTION_PERSPECTIVE, SPLASH
// check: VIEW_PROJECTION_PERSPECTIVE, SNOW
// check: VIEW_PROJECTION_PERSPECTIVE, DRIFT
// check: VIEW_PROJECTION_PERSPECTIVE, LEAVES
// check: VIEW_PROJECTION_PERSPECTIVE, WISPS
// check: VIEW_PROJECTION_PERSPECTIVE, WINGS
// check: VIEW_PROJECTION_PERSPECTIVE, MOTHS
// check: VIEW_PROJECTION_PERSPECTIVE, SOFT
// check: VIEW_PROJECTION_PERSPECTIVE, HARD
// check: VIEW_PROJECTION_PERSPECTIVE, TRACKS
// check: VIEW_PROJECTION_PERSPECTIVE, SMOKE
// check: VIEW_PROJECTION_PERSPECTIVE, HALO
// check: VIEW_PROJECTION_PERSPECTIVE, GLOW
// check: VIEW_PROJECTION_PERSPECTIVE, BLOB
// check: VIEW_PROJECTION_PERSPECTIVE, LIGHTS
// check: VIEW_PROJECTION_PERSPECTIVE, FIRE
// check: VIEW_PROJECTION_PERSPECTIVE, CRANES
import super::world::{W, sst, vn, air};
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct Fx {
    // камера и 9 м вперёд от неё; секунды
    ctr: vec3f, t: f32,
    // своя машина; метров в пикселе на метр расстояния
    car: vec3f, pix: f32,
    // куда она едет; сила фар
    dir: vec3f, lamp: f32,
    wind: vec3f, tail: f32,
    // скорость относительно камеры, сдвиг коробки, сила слоя
    rain_rel: vec3f, rain: f32,
    rain_off: vec3f, splash: f32,
    snow_rel: vec3f, snow: f32,
    snow_off: vec3f, drift: f32,
    drift_off: vec3f, wisps: f32,
    leaf_off: vec3f, fall: f32,
    wisp_off: vec3f, moths: f32,
    // стая птиц, их размер, бабочки
    flock: vec3f, birds: f32,
    head: vec2f, flies: f32, gust: f32,
    // сколько частиц рисовать: дождь, всплески, снег, позёмка; листья, туман, мошки
    count: vec4f,
    more: vec4f,
    // след машины для листьев: x, z, сила, время
    trail: array<vec4f, 14>,
    // блики фар и стоп-сигналов: место и размер, цвет и сила
    glow: array<vec4f, 8>,
    // верх машины; пятно под ней: половина длины, половина ширины, сдвиг вперёд
    up: vec4f,
    blob: vec4f,
    // журавли: первая птица, летят ли; куда
    crane: vec4f,
    crane_dir: vec4f,
    // высоты земли вокруг, клетка 2 м, адрес по кругу
    heights: array<f32, 4096>,
}
struct Bit { a: array<vec4f, 5> }
struct Mark { p: vec4f, s: vec4f }

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> F: Fx;
@if(SOFT || HARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> bits: array<Bit>;
@if(TRACKS)
// место и время; вбок x, z, вид, плотность (дробная часть вида это путь)
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> marks: array<Mark>;
@if(SMOKE || HALO || LIGHTS || FIRE)
// трубы: место и дым; лампы и костры: место и сила; дальние огни: сила, у фонарей на 10 больше
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<storage, read> pipes: array<vec4f>;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) u: vec2f,
    @location(2) color: vec4f,
    @location(3) @interpolate(flat) s: vec4f,
}

const GONE: vec4f = vec4f(2., 2., 2., 1.);

fn h1(n: f32) -> f32 { return fract(sin(n * 127.1) * 43758.5453); }
fn h3(n: f32) -> vec3f { return fract(sin(vec3f(n, n + 1.7, n + 4.1) * vec3f(127.1, 269.5, 419.2)) * 43758.5453); }
fn cell(x: i32, y: i32) -> f32 { return F.heights[(y & 63) * 64 + (x & 63)]; }
fn ground(p: vec2f) -> f32 {
    let g = p * .5;
    let f = fract(g);
    let i = vec2i(floor(g));
    return mix(mix(cell(i.x, i.y), cell(i.x + 1, i.y), f.x), mix(cell(i.x, i.y + 1), cell(i.x + 1, i.y + 1), f.x), f.y);
}
fn wrap3(b: vec3f, L: vec3f, c: vec3f) -> vec3f { return b + L * floor((c - b) / L + .5); }
fn wrap2(b: vec2f, L: f32, c: vec2f) -> vec2f { return b + L * floor((c - b) / L + .5); }
fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3. - 2. * f);
    let k = vec2f(127.1, 311.7);
    let a = fract(sin(vec4f(dot(i, k), dot(i + vec2f(1., 0.), k), dot(i + vec2f(0., 1.), k), dot(i + 1., k))) * 43758.5453);
    return mix(mix(a.x, a.y, f.x), mix(a.z, a.w, f.x), f.y);
}
// свет фар: два слившихся ближних пучка, и красный отсвет стоп-сигналов позади
fn lamps(p: vec3f) -> vec3f {
    let q = p - (F.car + F.dir * 2.1 + vec3f(0., .62, 0.));
    let d = length(q) + .001;
    let a = F.lamp * sst(.80, .985, dot(q / d, F.dir)) * exp(-d * .042) * sst(.2, 1.2, d);
    let b = p - (F.car - F.dir * 2.4 + vec3f(0., .75, 0.));
    return vec3f(1., .86, .62) * a * 1.5 + vec3f(1., .07, .03) * F.tail * exp(-dot(b, b) * .22);
}
fn base() -> vec3f { return W.amb + W.sun * .6 * max(0., 1. - W.night) + vec3f(.55, .6, .8) * W.flash; }
// оси к камере
fn right(f: vec3f) -> vec3f { return normalize(cross(vec3f(0., 1., 0.), f)); }

@if(LEAVES)
fn turned(a0: vec3f, t: f32) -> mat3x3f {
    let a = normalize(a0);
    let c = cos(t);
    let s = sin(t);
    let k = 1. - c;
    return mat3x3f(c + a.x * a.x * k, a.y * a.x * k + a.z * s, a.z * a.x * k - a.y * s, a.x * a.y * k - a.z * s, c + a.y * a.y * k, a.z * a.y * k + a.x * s, a.x * a.z * k + a.y * s, a.y * a.z * k - a.x * s, c + a.z * a.z * k);
}

// v: x от -1 до 1, y от 0 до 1, z номер частицы с нуля
@vertex
fn vertex(@location(0) v: vec3f) -> Out {
    let id = floor(v.z + 1.5);
    let q = vec2f(v.x, v.y * 2. - 1.);
    var o: Out;
    o.position = GONE;
    o.u = q;
    var p = vec3f(0.);
@if(RAIN) {
    if id > F.count.x { return o; }
    let L = vec3f(26., 14., 26.);
    let s = h3(id);
    let c = wrap3(s * L + F.rain_off * (.9 + .2 * h1(id + 9.)), L, F.ctr);
    let d = distance(c, W.cam);
    let ax = F.rain_rel * (.017 + .008 * h1(id * 3.));
    let w = .0045 + .003 * s.x;
    let B = max(w, F.pix * d * .62);
    p = c + ax * q.y * .5 + normalize(cross(c - W.cam, ax)) * B * q.x;
    let e = abs(c - F.ctr) / L * 2.;
    o.color = vec4f(base() * vec3f(1.22, 1.30, 1.44) + lamps(c) * 2., F.rain * (.30 + .28 * h1(id * 7.)) * min(1., w / B * 1.9) * sst(.7, 2.4, d) * (1. - sst(.72, 1., max(e.x, e.z))));
}
@if(SPLASH) {
    if id > F.count.y { return o; }
    let T = .34 + .3 * h1(id);
    let k = F.t / T + h1(id + 3.);
    let n = floor(k);
    let t = k - n;
    let s = h3(id * 1.37 + n * 7.13);
    let b = wrap2(s.xy * 30., 30., F.ctr.xz);
    let ring = id - floor(id / 2.) * 2.;
    let c = vec3f(b.x, ground(b), b.y);
    let d = distance(c, W.cam);
    var R = mix(.028, .062, s.z);
    let r = normalize(cross(vec3f(0., 1., 0.), W.cam - c) + vec3f(1e-4, 0., 0.));
    if ring > .5 {
        R *= .5 + 1.5 * t;
        p = c + vec3f(q.x * R, .022, q.y * R);
    } else {
        p = c + r * q.x * R * (.5 + t) + vec3f(0., .01 + R * 1.3 * sin(min(1., t * 1.6) * 3.14) * (q.y * .5 + .5), 0.);
    }
    o.s = vec4f(ring, t, 0., 0.);
    o.color = vec4f(base() * vec3f(.95, 1., 1.08) + lamps(c) * 1.3, F.splash * (1. - t) * (1. - sst(9., 15., d)) * mix(.36, .34 * clamp(W.wet * 1.5, 0., 1.), ring) * sst(1.5, 4., d));
}
@if(SNOW) {
    if id > F.count.z { return o; }
    let L = vec3f(30., 15., 30.);
    let s = h3(id);
    let b = h1(id + 5.);
    let big = b * b * b;
    let c = wrap3(s * L + F.snow_off * vec3f(1., .75 + .5 * h1(id + 2.), 1.) + vec3f(sin(F.t * (1. + s.x) + id), 0., cos(F.t * (.8 + s.y) + id * 2.)) * .28, L, F.ctr);
    let d = distance(c, W.cam);
    let r = mix(.011, .034, big);
    let R = max(r, F.pix * d * .75);
    let f = normalize(W.cam - c);
    let rt = right(f);
    let up = cross(f, rt);
    var st = F.snow_rel * .0036;
    st -= f * dot(st, f);
    let at = rt * q.x + up * q.y;
    p = c + at * R + st * sign(dot(at, st)) * .5;
    let e = abs(c - F.ctr) / L * 2.;
    o.color = vec4f(min(vec3f(1.15), base() * vec3f(1.12, 1.14, 1.2)) + lamps(c) * 1.1, F.snow * (.62 + .3 * big) * min(1., r / R * 1.5) * sst(.6, 2.2, d) * (1. - sst(.75, 1., max(e.x, e.z))));
}
@if(DRIFT) {
    if id > F.count.w { return o; }
    let s = h3(id);
    let c = wrap2(s.xy * 60. + F.drift_off.xz * (.8 + .4 * s.z), 60., F.ctr.xz);
    let dir = normalize(F.wind.xz + 1e-4);
    let g = c + dir * q.x * (2.4 + 3.2 * s.z) + vec2f(-dir.y, dir.x) * (q.y * (.22 + .3 * s.x) + .35 * sin(q.x * 2. + F.t * 2. + id));
    p = vec3f(g.x, ground(g) + .05 + .03 * s.y, g.y);
    let d = distance(vec3f(c.x, p.y, c.y), W.cam);
    o.s = vec4f(id, 0., 0., 0.);
    o.color = vec4f(min(vec3f(1.05), base() * vec3f(1.05, 1.08, 1.16)) + lamps(p) * .8, F.drift * .42 * sst(3., 7., d) * (1. - sst(20., 29., d)));
}
@if(WISPS) {
    if id > F.more.y { return o; }
    let s = h3(id * 1.3);
    let b = wrap2(s.xy * 116. + F.wisp_off.xz * (.6 + .8 * s.z), 116., F.ctr.xz);
    let g = ground(b);
    let h = 2. + 2.4 * s.x;
    let c = vec3f(b.x, g + h * .62, b.y);
    var f = W.cam - c;
    f.y = 0.;
    let d = length(f);
    p = c + right(f / d) * q.x * (11. + 13. * s.z) + vec3f(0., q.y * h, 0.);
    let low = 1. - sst(-1.5, 3.5, g - (F.car.y - .3));
    let a = F.wisps * mix(.35, 1., low) * sst(13., 26., d) * (1. - sst(44., 57., d));
    if a < .006 { return o; }
    o.s = vec4f(id, 0., 0., 0.);
    o.color = vec4f(min(vec3f(1.1), base() * vec3f(.92, .94, 1.)) + lamps(c) * .35, a);
}
@if(MOTHS) {
    if id > F.more.z { return o; }
    let s = h3(id * 1.9);
    let w = vec3f(sin(F.t * 3.1 * (.6 + s.x) + id), sin(F.t * 4.3 * (.6 + s.y) + id * 2.), cos(F.t * 2.7 * (.6 + s.z) + id * 3.)) * vec3f(.5, .3, .5) + .12 * sin(F.t * vec3f(17., 23., 19.) + id * 5.);
    let L = vec3f(15., 2.4, 15.);
    let c = wrap3(s * L + w, L, F.car + F.dir * 8.5 + vec3f(0., 1.15, 0.));
    let d = distance(c, W.cam);
    let r = .009 + .010 * s.z;
    let R = max(r, F.pix * d * .7);
    let f = normalize(W.cam - c);
    let rt = right(f);
    p = c + (rt * q.x + cross(f, rt) * q.y) * R;
    o.color = vec4f(1., .92, .72, F.moths * min(1., r / R * 1.6) * clamp(lamps(c).g * 2.4, 0., 1.) * (.55 + .45 * sin(F.t * 31. + id * 9.)));
}
@if(LEAVES) {
    if id > F.more.x { return o; }
    let s = h3(id);
    var sz = .05 + .045 * s.z;
    var turn = 0.;
    var ax: vec3f;
    var c: vec3f;
    if h1(id + 11.) <= F.fall {
        // летит
        let B = vec3f(34., 13., 34.);
        c = wrap3(s * B + F.leaf_off * vec3f(1., .7 + .6 * s.x, 1.) + vec3f(sin(F.t * 1.7 + id * 3.), 0., cos(F.t * 1.4 + id)) * (.35 + .3 * F.gust), B, F.ctr);
        turn = F.t * (1.6 + 2.4 * s.y) + id;
        ax = vec3f(s.x - .5, .35, s.z - .5);
        let e = abs(c - F.ctr) / B * 2.;
        sz *= 1. - sst(.8, 1., max(e.x, e.z));
    } else {
        // лежит, машина его поднимает
        let L = 44.;
        let b = wrap2(s.xy * L, L, F.ctr.xz);
        var up = 0.;
        var best = 0.;
        var push = vec2f(0.);
        for (var i = 0; i < 14; i++) {
            let age = F.t - F.trail[i].w;
            if age < 0. || age > 40. { continue; }
            let g = b - F.trail[i].xy;
            let near = exp(-dot(g, g) * .16) * F.trail[i].z;
            if near < .02 { continue; }
            let k = near * (1. - exp(-age * 2.2));
            if k > best {
                best = k;
                push = normalize(g + .01) * k * (1.1 + 1.3 * s.z);
                up = near * (.35 + .9 * s.x) * sin(3.1416 * clamp(age / (1.1 + s.y), 0., 1.));
                turn = age * 7. * (1. - sst(.8, 1.6 + s.y, age));
            }
        }
        let g = b + push;
        c = vec3f(g.x, ground(g) + .02 + up, g.y);
        ax = vec3f(s.x - .5, .2, s.z - .5) * step(.01, up) + vec3f(0., 1., 0.);
        turn += s.y * 6.28;
        sz *= 1. - sst(L * .36, L * .48, distance(c, W.cam));
    }
    if sz < .001 { return o; }
    let M = turned(ax, turn);
    // лист: ромб из двух граней, бока чуть приподняты
    var g = vec3f(0., 0., select(-1., 1., v.y > .5));
    if (v.x > 0.) != (v.y > .5) { g = vec3f(sign(v.x) * .62, .22, .1); }
    p = c + M * (g * vec3f(sz, sz, sz * 1.15));
    let k = h1(id + 21.);
    var col = vec3f(.42, .36, .09);
    if k < .5 { col = mix(vec3f(.78, .42, .05), vec3f(.85, .56, .10), s.x); }
    else if k < .82 { col = mix(vec3f(.62, .20, .03), vec3f(.74, .30, .05), s.y); }
    o.color = vec4f(col * (.8 + .4 * s.z), 1.);
    o.s = vec4f(M * normalize(vec3f(-g.x * .5, 1., 0.)), 0.);
}
@if(WINGS) {
    // восемь углов на птицу: две половины крыла по четыре
    let n0 = floor(v.z + .5);
    let who = floor(n0 / 2.) + 1.;
    let half = n0 - floor(n0 / 2.) * 2.;
    let s = h3(who * 2.1);
    let across = (v.x * .5 + .5) * select(-1., 1., half > .5);
    var g = vec3f(across, 0., mix(-.24, .26, v.y) * (1. - .75 * abs(across)) - abs(across) * .22);
    let w = abs(g.x);
    if who < 18.5 {
        if F.birds <= 0. { return o; }
        let side = (who - floor(who / 2.) * 2.) * 2. - 1.;
        let n = floor(who * .5);
        let f = F.head;
        let r = vec2f(-f.y, f.x);
        let fl = sin(F.t * (7. + 2. * s.x) + who * 1.9);
        g.y += w * mix(fl * .62, .16, sst(.1, .6, sin(F.t * .5 + n * .4))) * select(1., 1.1, w > .7);
        g *= 1.05 * F.birds;
        let at = -f * (n * 2.6 + s.x * 1.5) + r * side * (n * 2. + s.y * 1.3);
        let c = F.flock + vec3f(at.x, sin(F.t * .7 + who) * .8 + s.z * 1.6, at.y);
        let z = g.z * f + g.x * r;
        p = c + vec3f(z.x, g.y, z.y);
        o.color = vec4f(vec3f(.05, .05, .07) + W.amb * .10, 1.);
    } else if who < 34.5 {
        if F.flies <= 0. { return o; }
        let m = vec2f(sin(F.t * .9 * (1. + s.x) + who) + .5 * sin(F.t * 2.3 + who * 3.), cos(F.t * .8 * (1. + s.y) + who * 2.)) * 1.1;
        let b = wrap2(s.xy * 34., 34., F.ctr.xz) + m;
        let a = atan2(m.y, m.x) + who;
        let f = vec2f(cos(a), sin(a));
        let r = vec2f(-f.y, f.x);
        let fl = .35 + .95 * abs(sin(F.t * 11. + who * 5.));
        g.y = w * fl;
        g.x *= 1.15 - .45 * fl;
        let d = distance(vec3f(b.x, W.cam.y, b.y), W.cam);
        g *= .075 * F.flies * sst(2., 4., d) * (1. - sst(12., 16.5, d));
        let z = g.z * f + g.x * r;
        p = vec3f(b.x + z.x, ground(b) + .55 + .5 * s.z + .3 * sin(F.t * 2.1 + who * 4.) + g.y, b.y + z.y);
        var k = vec3f(.35, .48, .85);
        if s.z < .4 { k = vec3f(.95, .55, .10); } else if s.z < .7 { k = vec3f(.92, .88, .70); }
        o.color = vec4f(k * (W.amb + W.sun * .55) * (.65 + .35 * w), 1.);
    } else { return o; }
}
@if(SOFT || HARD) {
    let b = bits[u32(id) - 1u].a;
    let t = F.t - b[0].w;
    let k = t / b[1].w;
    if b[1].w <= 0. || k < 0. || k >= 1. { return o; }
    let dr = max(b[2].z, .01);
    let e = (1. - exp(-dr * t)) / dr;
    var c = b[0].xyz + b[1].xyz * e + F.wind * b[4].z * (t - e) - vec3f(0., b[2].w * .5 * t * t, 0.);
    let vel = b[1].xyz * exp(-dr * t) - vec3f(0., b[2].w * t, 0.);
    let d = distance(c, W.cam);
    var R = b[2].x + b[2].y * sqrt(k);
    let f = normalize(W.cam - c);
    let rt = right(f);
    let up = cross(f, rt);
@if(HARD) {
    c.y = max(c.y, ground(c.xz) + .01);
    R = max(R, F.pix * d * .6);
    var s = vel * b[4].x;
    s -= f * dot(s, f);
    let L = length(s);
    var ax = up;
    if L > .001 { ax = s / L; }
    p = c + normalize(cross(ax, f)) * q.x * R + ax * q.y * (R + L * .5);
    let l = mix(base() + lamps(c), vec3f(1.), min(1., b[4].w));
    o.color = vec4f(b[3].rgb * l * (1. + b[4].w * 1.6 * (1. - k)), b[3].a * (1. - sst(.7, 1., k)) * sst(.4, 1.4, d));
    o.s = vec4f(b[4].y, b[4].w, R, 0.);
}
@if(SOFT) {
    let a = b[4].y * 6.28 + t * (b[4].y - .5) * 1.4;
    let cs = cos(a);
    let sn = sin(a);
    p = c + (rt * q.x + up * q.y) * R;
    o.u = vec2f(q.x * cs - q.y * sn, q.x * sn + q.y * cs);
    let n = normalize(rt * q.x + up * (q.y + .35) + f * .6);
    let l = W.amb * .95 + W.sun * (1. - W.night) * (.38 + .34 * max(0., dot(n, W.sun_dir))) + lamps(c) * .9 + vec3f(.4, .45, .6) * W.flash;
    o.color = vec4f(b[3].rgb * l, b[3].a * sst(0., .10, k) * pow(1. - k, 1.35) * sst(1.4, 5.2, d));
    o.s = vec4f(b[4].y, b[4].w, R, 0.);
}
}
@if(TRACKS) {
    // четыре ленты по 420 точек; кусок ленты между точкой и следующей
    let n = u32(id) - 1u;
    let tape = n / 420u;
    let a = marks[n];
    let b = marks[tape * 420u + (n + 1u) % 420u];
    if (a.s.w <= 0. && b.s.w <= 0.) || b.p.w < a.p.w || distance(a.p.xyz, b.p.xyz) > 4. { return o; }
    var m = a;
    if v.y > .5 { m = b; }
    p = m.p.xyz + vec3f(m.s.x, 0., m.s.y) * v.x * .105;
    let kind = floor(m.s.z);
    let life = select(select(110., 55., kind < 1.5), 80., kind < .5);
    let age = F.t - m.p.w;
    o.u = vec2f(v.x, fract(m.s.z) * 64.);
    o.s = vec4f(kind, 0., 0., 0.);
    o.color = vec4f(base() + lamps(p), m.s.w * (1. - sst(life * .35, life, age)) * step(0., age) * (1. - sst(70., 110., distance(p, W.cam))));
}
@if(SMOKE) {
    let n = u32(id) - 1u;
    let a = pipes[n / 12u];
    if a.w <= 0. { return o; }
    let w0 = (f32(n % 12u) + .37 * f32(n / 12u)) / 12.;
    let t = fract(w0 + W.time * .055);
    let c = a.xyz + vec3f(W.wind.x, 0., W.wind.y) * t * t * (3. + 16. * W.wind.z) + vec3f(0., t * 8.5 * (1. - W.wind.z * .4), 0.) + vec3f(sin(t * 9. + w0 * 40.), 0., cos(t * 7. + w0 * 31.)) * t * .5;
    let f = normalize(W.cam - c);
    let rt = right(f);
    p = c + (rt * q.x + cross(f, rt) * q.y) * (.22 + t * 1.7);
    o.s = vec4f(t, 0., 0., 0.);
    o.color = vec4f((W.amb * 1.15 + W.sun * .30) * .85 + W.adv * W.night * (W.sun * 1.5 + vec3f(.16, .085, .03) * exp(-t * 7.)), sst(0., .08, t) * (1. - t) * .42 * (1. + .5 * W.night * W.adv));
}
@if(HALO) {
    // ореол лампы: квадрат к камере, на 0.6 м ближе самой лампы
    let a = pipes[u32(id) - 1u];
    let d = dot(a.xyz - W.cam, -W.eye_z.xyz);
    let k = W.adv * sst(.25, .8, W.night) * a.w * (1. - sst(420., 700., d)) * sst(1.5, 6., d);
    if k <= .004 { return o; }
    let size = select(1.5, 2.4, a.w >= .8) * (1. + d * .006) * (1. + 1.2 * clamp(W.fog_k * 60. + W.rain * .5, 0., 1.));
    p = a.xyz + (W.eye_x.xyz * q.x + W.eye_y.xyz * q.y) * size + W.eye_z.xyz * .6;
    o.color = vec4f(1., .62, .27, k);
}
@if(GLOW) {
    let n = u32(id) - 1u;
    if n > 3u || F.glow[n * 2u + 1u].w < .01 { return o; }
    let a = F.glow[n * 2u];
    p = a.xyz + (W.eye_x.xyz * q.x + W.eye_y.xyz * q.y) * a.w * .5;
    o.color = F.glow[n * 2u + 1u];
}
@if(LIGHTS) {
    // огни второй деревни
    let a = pipes[u32(id) - 1u];
    let lamp = step(5., a.w);
    let k0 = a.w - lamp * 10.;
    let l = k0 * sst(.35, .8, W.night) * (.9 + .1 * sin(W.time * (1. + k0 * 5.) + a.x));
    if l <= .01 { return o; }
    let z = max(dot(a.xyz - W.cam, -W.eye_z.xyz), 1.);
    p = a.xyz + (W.eye_x.xyz * q.x + W.eye_y.xyz * q.y) * clamp(5200. / z, 3.5, 26.) * (.7 + .5 * l) * .5 * F.pix * z;
    o.color = vec4f(mix(vec3f(1., .55, .20), vec3f(1., .80, .52), lamp), l);
}
@if(FIRE) {
    // пять язычков на костёр
    let n = u32(id) - 1u;
    let a = pipes[n / 5u];
    if a.w <= 0. { return o; }
    let k = f32(n % 5u);
    let h = f32(n / 5u) * 3.7 + k * 1.31;
    let r = select(.13, 0., k < .5);
    let tall = select(.5, .78, k < .5) * a.w;
    p = a.xyz + vec3f(cos(k * 2.4) * r, 0., sin(k * 2.4) * r) + vec3f(W.wind.x, 0., W.wind.y) * W.wind.z * v.y * .3;
    p += W.eye_x.xyz * q.x * .24 * a.w + W.eye_y.xyz * v.y * tall * (.85 + .2 * sin(W.time * 7. + h * 5.));
    o.u = vec2f(q.x, v.y);
    o.s = vec4f(h, 0., 0., 0.);
}
@if(CRANES) {
    // v: x и z птицы, в середине её номер
    if F.crane.w <= 0. { return o; }
    let n = floor(v.y + .5);
    let s = (n - floor(n / 2.) * 2.) * 2. - 1.;
    let k = floor((n + 1.) * .5);
    let f = F.crane_dir.xy;
    let r = vec2f(-f.y, f.x);
    let w = abs(v.x);
    let g = vec3f(v.x, 0., v.z) * 1.35;
    let up = w * w * sin(W.time * 4.6 - k * .55 + n * .3) * .62 + w * .10;
    let at = -f * k * 3.6 + r * s * k * 2.7 + r * sin(W.time * .5 + k) * .5;
    let z = g.z * f + g.x * r;
    p = F.crane.xyz + vec3f(at.x + z.x, sin(W.time * .8 + n) * .5 - k * .12 + up, at.y + z.y);
    o.color = vec4f(vec3f(.10, .10, .11) * (W.amb * 1.6 + W.sun * .35), 1.);
}
@if(BLOB) {
    p = F.car + F.dir * (F.blob.z + q.x * F.blob.x) + cross(F.dir, F.up.xyz) * q.y * F.blob.y + F.up.xyz * .035;
    o.color = vec4f(.010, .008, .014, .80);
}
    o.world = p;
    o.position = position_world_to_clip(p);
@if(BLOB)
    o.position.z += .00012 * o.position.w;
@if(TRACKS)
    // приподнять к глазу: глубина обратная
    o.position.z += .00035 * o.position.w;
    return o;
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let u = i.u;
    let r = length(u);
    var c = i.color.rgb;
    var a = i.color.a;
@if(RAIN)
    a *= (1. - u.x * u.x) * (1. - abs(u.y) * .75);
@if(SPLASH) {
    if i.s.x > .5 { a *= sst(.62, .86, r) * (1. - sst(.9, 1., r)); }
    else {
        let y = u.y * .5 + .5;
        a *= sst(.55, .1, abs(fract(u.x * 3.5) - .5) + y * .35) * (1. - y) * (1. - abs(u.x));
    }
}
@if(SNOW)
    a *= 1. - sst(.45, 1., r);
@if(MOTHS)
    a *= 1. - sst(.3, 1., r);
@if(DRIFT)
    a *= (1. - u.y * u.y) * (1. - u.x * u.x) * sst(.3, .85, noise(vec2f(u.x * 3. - F.t * 2.5 + i.s.x * 7., u.y * 2.2 + i.s.x)));
@if(WISPS) {
    let n = noise(vec2f(u.x * 2.6 + F.t * .05 + i.s.x * 9., u.y * 1.3 - F.t * .02 + i.s.x)) * .65 + noise(vec2f(u.x * 6.5 - F.t * .08, u.y * 3. + i.s.x * 3.)) * .35;
    a *= pow(max(0., 1. - u.x * u.x), 1.4) * max(0., 1. - u.y * u.y) * sst(.15, .72, n) * sst(0., 1.3, i.world.y - ground(i.world.xz));
}
@if(SOFT) {
    let n = noise(u * 1.9 + i.s.x * 40.) * .62 + noise(u * 4.3 - i.s.x * 20.) * .38;
    a *= sst(1., .25, r + (n - .5) * .75) * (.6 + .4 * n) * sst(-.02, .16 + .3 * i.s.z, i.world.y - ground(i.world.xz));
    c *= .88 + .24 * n;
}
@if(HARD) {
    if abs(u.x) + abs(u.y) * (.8 + .4 * i.s.x) > 1. { discard; }
    c *= select(.82, 1.12, u.y > u.x * (i.s.x - .5));
    if i.s.y >= .5 { return vec4f(c, a); }
}
@if(TRACKS) {
    let e = 1. - sst(.72, 1., abs(u.x));
    if i.s.x < .5 { a *= e * .55 * (.75 + .25 * noise(vec2f(u.x * 5., u.y * 1.3))); c *= vec3f(.012, .011, .013); }
    else if i.s.x < 1.5 { a *= e * .34 * (.55 + .45 * noise(vec2f(u.x * 3., u.y * 4.))); c *= vec3f(.10, .07, .05); }
    else { a *= e * .40 * (.6 + .4 * sst(.2, .55, abs(fract(u.y * 5. + abs(u.x) * .9) - .5) * 2.)); c *= vec3f(.10, .13, .21); }
}
@if(SMOKE)
    a *= sst(1., .1, r + (vn(u * 2.3 + i.s.x * 9. + i.world.xz * .1) - .5) * .7);
// сложение: прозрачность 0 при умноженном цвете
@if(HALO) {
    let k = max(0., 1. - r);
    return vec4f(c * (pow(k, 2.4) * .24 + sst(.10, 0., r) * .8) * a, 0.);
}
@if(GLOW) {
    var k = 0.;
    if r < .18 { k = mix(1., .55, r / .18); } else if r < .5 { k = mix(.55, .12, (r - .18) / .32); } else if r < 1. { k = mix(.12, 0., (r - .5) * 2.); }
    return vec4f(c * k * a, 0.);
}
@if(LIGHTS) {
    let k = sst(1., 0., r);
    return vec4f(c * (k * k * .55 + sst(.35, .1, r) * 1.6) * a, 0.);
}
@if(FIRE) {
    let n = vn(vec2f(u.x * 1.7 + i.s.x * 3., u.y * 2.2 - W.time * 2.6 + i.s.x));
    let w = (1. - u.y) * (.55 + .5 * n) + .06;
    let k = sst(w, w * .35, abs(u.x)) * sst(1., .55, u.y + n * .35);
    return vec4f(mix(vec3f(1.5, .34, .05), vec3f(1.7, 1.1, .38), sst(.75, .1, u.y + abs(u.x) * .6)) * mix(1., 1.5, W.night), k * .92);
}
@if(CRANES)
    return vec4f(air(c, i.world), 1.);
@if(BLOB) {
    let k = abs(u);
    return vec4f(c, a * (1. - sst(.55, 1., k.x)) * (1. - sst(.45, 1., k.y)));
}
@if(LEAVES) {
    let n = normalize(i.s.xyz);
    let d = dot(n, W.sun_dir);
    c *= mix(W.amb_g, W.amb, n.y * .5 + .5) + W.sun * max(0., 1. - W.night) * max(abs(d) * .55, d) + lamps(i.world) * 1.2 + vec3f(.4, .45, .6) * W.flash;
    return vec4f(air(c, i.world), 1.);
}
@if(WINGS)
    return vec4f(air(c, i.world), 1.);
@if(MOTHS)
    return vec4f(c, a);
    if a < .004 { discard; }
    return vec4f(air(c, i.world), a);
}
