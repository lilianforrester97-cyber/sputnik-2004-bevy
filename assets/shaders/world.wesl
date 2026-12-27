// lib: общее для всех материалов и неба. Один буфер на всё, раз в кадр его пишет game/src/light.rs.
// Формулы из glsl.js, разбор в docs/spec-render-world.md, раздел 6.

struct World {
    cam: vec3f, time: f32,
    sun_dir: vec3f, haze_k: f32,
    sun: vec3f, fog_k: f32,
    amb: vec3f, fog_y: f32,
    amb_g: vec3f, fog_h: f32,
    top: vec3f, wet: f32,
    hor: vec3f, snow: f32,
    ss: vec3f, rain: f32,
    glow: vec3f, night: f32,
    // x, z направления, сила 0..1, размах качания в метрах
    wind: vec4f,
    // накопленная фаза и сдвиг порывов
    sway: vec4f,
    cloud_off: vec2f, cloud_sh: f32, flash: f32,
    adv: f32, pud: f32, leaf: f32, grass: f32,
    // границы ступеней деревьев; два ковра травы; облачность
    mid: f32, card: f32, two: f32, cover: f32,
    // фары: место и яркость; направление и дальний свет
    hp: array<vec4f, 2>,
    hd: array<vec4f, 2>,
    lamps: array<vec4f, 6>,
    brake: vec4f,
    // примятая трава: x, z, сила
    press: array<vec4f, 16>,
    // небо: луна и сияние, метеоры, след самолёта
    moon: vec3f, aurora: f32,
    ma: array<vec4f, 3>,
    mb: array<vec4f, 3>,
    ja: vec3f, sun_on: f32,
    jb: vec4f,
    // постобработка: тени, свет, контраст, экспозиция и прочее
    shade: vec3f, contrast: f32,
    light: vec3f, exposure: f32,
    saturation: f32, bloom: f32, ao: f32, fade: f32,
    bow: f32, rays: f32, drops: f32, speed: f32,
    // размытие дали: слабое, сильное, откуда
    blur: vec4f,
    // оси камеры: вправо, вверх, назад; w: тангенсы половины угла и ближняя плоскость
    eye_x: vec4f,
    eye_y: vec4f,
    eye_z: vec4f,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> W: World;

const PI: f32 = 3.14159265;

// smoothstep, который можно звать с a > b: игра делает это постоянно, а в WGSL такое не определено
fn sst(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0., 1.);
    return t * t * (3. - 2. * t);
}
fn sat(x: f32) -> f32 { return clamp(x, 0., 1.); }

fn h31(q: vec3f) -> f32 {
    var p = fract(q * .1031);
    p += vec3f(dot(p, p.yzx + 33.33));
    return fract((p.x + p.y) * p.z);
}
fn h21(p: vec2f) -> f32 {
    var q = fract(p.xyx * .1031);
    q += vec3f(dot(q, q.yzx + 33.33));
    return fract((q.x + q.y) * q.z);
}
fn pn(x: vec3f) -> f32 {
    let i = floor(x);
    var f = fract(x);
    f = f * f * (3. - 2. * f);
    let a = mix(mix(h31(i), h31(i + vec3f(1., 0., 0.)), f.x), mix(h31(i + vec3f(0., 1., 0.)), h31(i + vec3f(1., 1., 0.)), f.x), f.y);
    let b = mix(mix(h31(i + vec3f(0., 0., 1.)), h31(i + vec3f(1., 0., 1.)), f.x), mix(h31(i + vec3f(0., 1., 1.)), h31(i + vec3f(1., 1., 1.)), f.x), f.y);
    return mix(a, b, f.z);
}
fn vn(x: vec2f) -> f32 {
    let i = floor(x);
    var f = fract(x);
    f = f * f * (3. - 2. * f);
    return mix(mix(h21(i), h21(i + vec2f(1., 0.)), f.x), mix(h21(i + vec2f(0., 1.)), h21(i + vec2f(1., 1.)), f.x), f.y);
}
// мелкое зерно по пикселю, одно для растворения и теней
fn ign(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(.06711056, .00583715))));
}

// ---- воздух: даль растворяется ровно в том небе, которое за ней ----
fn sky_grad(v: vec3f) -> vec3f {
    let h = max(v.y, 0.);
    let s = clamp(dot(normalize(v.xz + 1e-5), normalize(W.sun_dir.xz + 1e-5)) * .5 + .5, 0., 1.);
    let c = mix(mix(W.hor, W.ss, s * s * sqrt(s)), W.top, 1. - exp(-h * 3.4));
    var g = max(dot(v, W.sun_dir), 0.);
    g *= g;
    g *= g;
    return c + W.glow * (g * .20 + pow(g, 10.) * .38) + W.flash * vec3f(.55, .6, .8);
}
fn air(c: vec3f, p: vec3f) -> vec3f {
    let d = p - W.cam;
    let L = length(d);
    let v = d / max(L, .001);
    let hc = max(W.cam.y - W.fog_y, 0.);
    let hp = max(p.y - W.fog_y, 0.);
    let a = exp(-hc / W.fog_h);
    let b = exp(-hp / W.fog_h);
    let dy = (hp - hc) / W.fog_h;
    var I = (a + b) * .5;
    if abs(dy) >= .02 { I = clamp((a - b) / dy, 0., 1.); }
    let hz = L * (W.haze_k + W.fog_k * I);
    return mix(c, sky_grad(normalize(vec3f(v.x, max(v.y, 0.) * .6 + .02, v.z))), 1. - exp(-hz));
}
// тень облаков на земле: считается в вершине
fn cloud_shade(p: vec3f) -> f32 {
    if W.cloud_sh < .01 { return 1.; }
    let q = (p.xz + W.sun_dir.xz / max(W.sun_dir.y, .2) * (500. - p.y)) * .0021 + W.cloud_off;
    let n = vn(q) * .62 + vn(q * 2.7 + 7.) * .38;
    return 1. - W.cloud_sh * sst(.44, .60, n);
}

// ---- фары, лампы, стоп-сигнал ----
fn head_light(p: vec3f, n: vec3f, P: vec4f, D: vec4f) -> vec3f {
    if P.w < .01 { return vec3f(0.); }
    var d = p - P.xyz;
    let L = length(d);
    if L > 190. { return vec3f(0.); }
    d /= max(L, .01);
    let c = dot(d, D.xyz);
    if c < .15 { return vec3f(0.); }
    let r = normalize(cross(D.xyz, vec3f(0., 1., 0.)));
    let u = cross(r, D.xyz);
    let x = dot(d, r) / c;
    let y = dot(d, u) / c;
    let k = (y + .030) * 13.;
    let low = exp(-x * x * 3.4) * sst(.035, -.03, y + .012 - max(x, 0.) * .05) * (.30 + .70 * exp(-k * k));
    let high = D.w * exp(-x * x * 14. - y * y * 60.) * 1.5;
    let lamb = clamp(dot(n, -d) * .72 + .28 + .22 * max(n.y, 0.), 0., 1.);
    return vec3f(1., .84, .60) * (low + high) * lamb * P.w * 62. / (16. + L * L * .034 + L * .5) * sst(1.5, 11., L);
}
fn point_lights(p: vec3f, n: vec3f) -> vec3f {
    var s = head_light(p, n, W.hp[0], W.hd[0]) + head_light(p, n, W.hp[1], W.hd[1]);
    if W.night > .02 {
        for (var i = 0; i < 6; i++) {
            let l = W.lamps[i];
            let d = l.xyz - p;
            let l2 = dot(d, d);
            if l.w > .01 && l2 < 900. {
                s += vec3f(1., .60, .26) * l.w * clamp(dot(n, normalize(d)) * .7 + .3, 0., 1.) * 5.5 / (3. + l2) * sst(900., 300., l2);
            }
        }
    }
    if W.brake.w > .01 {
        let d = W.brake.xyz - p;
        let l2 = dot(d, d);
        s += vec3f(1., .05, .02) * W.brake.w * clamp(dot(n, normalize(d)) * .6 + .4, 0., 1.) * 1.2 / (1.2 + l2 * 1.4);
    }
    return s;
}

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

// ---- живописные мазки и снег; g: место внутри модели, чтобы мазки не плыли по ветке ----
fn paint(c0: vec3f, g: vec3f, a: f32, L: f32) -> vec3f {
    if L > 420. { return c0; }
    if a < .095 {
        if L > 110. { return c0; }
        return c0 * (1. + (pn(g * 2.3) - .5) * 1.5 * a * (1. - sst(70., 110., L)));
    }
    let f1 = 1. - sst(300., 420., L);
    let f2 = 1. - sst(110., 170., L);
    let f3 = 1. - sst(38., 64., L);
    var n = (pn(g * 2.3) - .5) * .55 * f1;
    if f2 > 0. { n += (pn(g * 7.) - .5) * .30 * f2; }
    if f3 > 0. { n += (pn(g * 21.) - .5) * .15 * f3; }
    let b = pn(g * 3.1 + 40.);
    let c = c0 * (1. + n * 2. * a);
    return c * mix(vec3f(1.), vec3f(1.10, .98, .86), sst(.55, .85, b) * a * 1.6 * f1);
}
fn snowy(c: vec3f, n: vec3f, p: vec3f, k: f32) -> vec3f {
    if W.snow < .01 { return c; }
    let m = sst(1. - W.snow * 1.08, 1.18 - W.snow * .95, clamp(n.y, 0., 1.) * k + (pn(p * 1.5) - .5) * .30);
    return mix(c, vec3f(.80, .82, .88) * (.94 + .1 * vn(p.xz * 9. + p.y * 7.)), m);
}
// дальние кроны спокойнее и темнее
fn distant(c: vec3f, D: f32) -> vec3f {
    let k = sst(140., 850., D);
    if k <= 0. { return c; }
    let l = dot(c, vec3f(.3, .55, .15));
    let y = clamp((min(c.r, c.g * 1.6) - c.b) * 3.2, 0., 1.);
    let m = mix(vec3f(l), c, .62) * vec3f(.82, .80, .95);
    return mix(c, m * mix(.86, .60, y), k * mix(.55, .95, y));
}
// нормаль, наклонённая рельефом; a, b: производные места, hx, hy: производные высоты в метрах
fn bent(N: vec3f, a: vec3f, b: vec3f, hx: f32, hy: f32) -> vec3f {
    let r1 = cross(b, N);
    let r2 = cross(N, a);
    let d = dot(a, r1);
    return normalize(abs(d) * N - sign(d) * (hx * r1 + hy * r2));
}
// порывы ветра бегут по траве
fn gust(g: vec2f) -> f32 {
    if W.adv < .5 { return .5; }
    return vn(g * .042 - W.sway.yz) * .75 + vn(g * .15 - W.sway.yz * 2.4) * .25;
}
