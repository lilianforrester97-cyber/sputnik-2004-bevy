// асфальт (ASPHALT) и гравийки с колеями: слои, разметка, лужи, снег между колеями, листья
// check: VIEW_PROJECTION_PERSPECTIVE, ASPHALT
// check: VIEW_PROJECTION_PERSPECTIVE
import super::world::{W, sst, h21, vn, air, cloud_shade};
import super::lit::lit;
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var gravel: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var gravel_n: texture_2d<f32>;
// у асфальта новый и старый асфальт, у грунтовки земля
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var top_a: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var top_n: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var old_a: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var old_n: texture_2d<f32>;

const SHARP: f32 = -.7;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
    // асфальт: поперёк, вдоль, износ, сплошная; гравийка: поперёк, вдоль, полуширина, род
    @location(1) r: vec4f,
@if(ASPHALT)
    // полуширина асфальта, сила разметки, примыкания слева и справа
    @location(2) s: vec4f,
}
struct Out {
    @invariant @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) r: vec4f,
@if(ASPHALT)
    @location(2) s: vec4f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let p = (mesh_functions::get_world_from_local(v.instance_index) * vec4f(v.position, 1.)).xyz;
    var o: Out;
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.r = v.r;
@if(ASPHALT)
    o.s = v.s;
    return o;
}

// листья на обочине
fn fallen(c0: vec3f, p: vec3f, e: f32, L: f32) -> vec3f {
    var c = c0;
    if W.adv < .5 || W.leaf < .02 || L > 60. { return c; }
    let k = W.leaf * (.03 + .40 * e) * (1. - sst(35., 60., L)) * (1. - W.snow);
    for (var i = 0; i < 2; i++) {
        let g = p.xz * select(6.1, 8.5, i == 0) + f32(i) * 17.3;
        let id = floor(g);
        let h = h21(id + f32(i) * 5.);
        if h > k { continue; }
        let a = fract(h * 971.) * 6.283;
        let cs = cos(a);
        let sn = sin(a);
        var f = fract(g) - .5;
        f = vec2f(f.x * cs - f.y * sn, f.x * sn + f.y * cs) - (vec2f(h21(id + 2.), h21(id + 6.)) - .5) * .25;
        let d = length(vec2f(f.x, f.y * (1.7 + f.x)));
        let t = fract(h * 317.);
        var q = vec3f(.34, .28, .07);
        if t < .55 { q = vec3f(.66, .33, .05); } else if t < .85 { q = vec3f(.46, .15, .03); }
        c = mix(c, q * (.75 + .5 * fract(h * 77.)) * (1. - .35 * W.wet), sst(.36, .31, d) * step(abs(f.y), .5));
    }
    return c;
}
// круги от капель в луже
fn rings(n: vec3f, p: vec3f) -> vec3f {
    let g = p.xz * 3.2;
    let id = floor(g);
    let f = fract(g) - .5;
    let h = h21(id);
    let t = fract(W.time * 1.4 + h * 7.);
    let r = length(f + (vec2f(h21(id + 3.), h21(id + 9.)) - .5) * .5);
    let k = sin((r - t * .5) * 42.) * sst(.10, 0., abs(r - t * .5)) * (1. - t);
    return normalize(n + vec3f(f.x, 0., f.y) * k * 1.6 * W.rain);
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let face = normalize(cross(dpdy(p), dpdx(p)));
    let q = i.r.xy * .25;
    let ax = abs(i.r.x);
    let L = distance(p, W.cam);
    let ga = textureSampleBias(gravel, smp, q * 1.02 + .3, SHARP);
    let gn = textureSampleBias(gravel_n, smp, q * 1.02 + .3, SHARP);
    let a1 = textureSampleBias(top_a, smp, q, SHARP);
    let n1 = textureSampleBias(top_n, smp, q, SHARP);
    let g = p.xz;
    var c: vec3f;
    var wn: vec3f;
    var tn: vec3f;
    var pud: f32;
    var gloss: f32;
    var on = 0.;
    var alpha = 1.;
    var bump = .55;
    let film = sst(.55, 1., W.wet);
@if(ASPHALT) {
    let a2 = textureSampleBias(old_a, smp, q + .1, SHARP);
    let n2 = textureSampleBias(old_n, smp, q + .1, SHARP);
    let mo = select(i.s.z, i.s.w, i.r.x > 0.);
    let hf = i.s.x + max(mo, 0.) * 1.95;
    let lc = i.s.x * .468;
    let old = .72 * sst(.26, .94, i.r.z + (n2.a - .5) * .5 + (vn(g * .35) - .5) * .5);
    let an = mix(n1, n2, old);
    let c1 = min(abs(ax - lc + .83), abs(ax - lc - .83));
    let rut = exp(-c1 * c1 * 9.);
    var as_ = mix(a1.rgb, a2.rgb, old) * vec3f(.96, 1., .91);
    as_ *= 1. - rut * .10 + (vn(g * .11) - .5) * .16 + (vn(g * .5 + 3.) - .5) * .10;
    // край крошится
    let cell = vn(vec2f(i.r.x * 2.1, i.r.y * 1.5) + .5);
    let ed = hf - ax + (vn(vec2f(i.r.y * .45, sign(i.r.x) * 5.)) - .5) * (.25 + i.r.z * .8) + (cell - .5) * (.12 + .35 * i.r.z) + .12;
    on = sst(-.14, .18, ed + (an.a - .5) * .14);
    // камни, вынесенные с боковой дороги
    on *= 1. - sst(.38, .80, vn(g * 3.1) * .6 + vn(g * .9) * .4 + max(-mo, 0.) * .52 * sst(.6, 3.9, ax) - .27) * sst(.05, .7, -mo);
    // разметка: осевая и краевая 0.12 м, стёрта сколами
    let dash = step(i.r.y - floor(i.r.y / 12.) * 12., 3.);
    let ctr = mix(step(abs(i.r.x), .06) * dash, step(abs(ax - .11), .055), i.r.w);
    let edge = step(abs(ax - i.s.x + .28), .06) * step(.75, i.s.y) * (1. - sst(.15, .5, abs(mo)));
    let chip = vn(floor(vec2f(i.r.x * 38., i.r.y * 13.)) + 3.1) * .55 + vn(g * 1.1) * .45;
    let pa = max(ctr, edge) * step(.02, i.s.y) * sst(.30 + i.r.z * .22, .36 + i.r.z * .22, chip + .12 - (1. - i.s.y) * .16) * on;
    // чёрные следы шин перед поворотами
    as_ *= 1. - sst(.62, .8, vn(vec2f(i.r.x * 5., i.r.y * .035))) * exp(-abs(ax - lc) * 1.3) * .25;
    c = mix(ga.rgb * .92, mix(as_, vec3f(.60, .53, .50) * (.9 + .2 * n1.a), pa), on);
    tn = mix(gn.xyz, mix(an.xyz, vec3f(.5, .5, 1.), pa * .6), on) * 2. - 1.;
    tn = vec3f(tn.xy * exp(-L * .02), tn.z);
    pud = sst(.52, .66, vn(g * .34 + 20.) * .55 + rut * .24 + sst(i.s.x - .8, i.s.x + .8, ax) * .22 + (1. - an.a) * .10) * on;
    if W.adv > .5 { pud = max(pud, sst(.60, .66, vn(g * .17 + 71.) * .52 + vn(g * .62 + 33.) * .30 + i.r.z * .22 + rut * .10) * on); }
    pud *= sst(.45, .95, max(W.wet, W.adv * W.pud));
    let wetness = sst(.02, .8, W.wet + (vn(g * .7) - .5) * .35 * (1. - W.wet));
    wn = normalize(mix(face, vec3f(0., 1., 0.), .85 * sst(1.2, 1.38, ax - i.s.x)));
    // снег лежит между колеями
    let cov = sst(.15, .75, W.snow * 1.35 - rut * .55 * on + (vn(g * 1.3) - .5) * .5);
    pud *= 1. - cov;
    c *= mix(1., mix(.72, .50, on), wetness * (1. - cov));
    c = mix(c, vec3f(.72, .74, .80) * (.88 + .16 * vn(g * 6.)), cov);
    tn = vec3f(tn.xy * (1. - pud) * (1. - cov * .7) * mix(1., .6, film), 0.);
    gloss = mix(film * .55 * on + film * .22, .15, pud) * (1. - cov);
    c *= 1. - pud * mix(.50, .28, wetness);
    c = fallen(c, p, sst(i.s.x - 1.5, i.s.x + .5, ax), L);
}
@if(!ASPHALT) {
    let S = i.r.z;
    let dk = step(.5, i.r.w);
    let tr = step(1.5, i.r.w);
    let rag = (vn(vec2f(i.r.y * .8, sign(i.r.x) * 7.)) - .5) * .9 + (vn(g * 2.7) - .5) * .55;
    alpha = sst(0., .95, S + .10 - ax + rag * .42);
    if alpha < .01 { discard; }
    let m1 = vn(g * .35);
    let m2 = vn(g * 1.3 + 9.);
    let m3 = vn(g * 5.);
    let c1 = select(min(abs(ax - .72), abs(ax - 2.15)), abs(ax - .74), dk > .5);
    let rut = exp(-c1 * c1 * select(8., 17., dk > .5));
    let cg = mix(ga.rgb * (.90 + .16 * m1), a1.rgb * .92, clamp(rut * .42 + (m1 - .6) * .7, 0., .6));
    let cd = mix(a1.rgb, ga.rgb, sst(.32, .95, m1 * .6 + m2 * .4) * .5) * (1. - rut * .24);
    c = mix(cg * (1. - rut * .08), cd, dk);
    // трава между колеями и с краёв
    let man = sst(.52, .14, ax) * sst(.20 - tr * .16, .68 - tr * .16, m2 * .5 + m3 * .5);
    let sid = sst(mix(2.3, 1., dk), S + .2, ax) * sst(.12, .82, m2 * .55 + m3 * .45 + dk * .12);
    let gk = max(man * dk, sid * mix(.55, .85, dk));
    c = mix(c, vec3f(.4729, .3706, .0812) * (.72 + .5 * m3), gk) * (.92 + .16 * vn(g * .11));
    tn = mix(gn.xyz, n1.xyz, dk) * 2. - 1.;
    tn = vec3f(tn.xy * exp(-L * .02) * (1. - gk * .6), 0.);
    pud = sst(.50, .66, vn(g * .30 + 20.) * .62 + rut * mix(.14, .30, dk)) * (1. - gk);
    if W.adv > .5 { pud = max(pud, sst(.58, .64, vn(g * .21 + 51.) * .50 + vn(g * .7 + 13.) * .28 + rut * .24) * (1. - gk)); }
    pud *= sst(.40, .92, max(W.wet, W.adv * W.pud));
    let wetness = sst(.02, .8, W.wet);
    wn = normalize(mix(face, vec3f(0., 1., 0.), .85 * sst(S - .12, S, ax)));
    let cov = sst(.15, .75, W.snow * 1.35 - rut * .42 + (vn(g * 1.3) - .5) * .5);
    pud *= 1. - cov;
    c *= mix(1., mix(.66, .52, dk), wetness * (1. - cov));
    c = mix(c, vec3f(.40, .27, .17) * .55, pud * .45);
    c = mix(c, vec3f(.72, .74, .80) * (.88 + .16 * vn(g * 6.)), cov);
    tn = vec3f(tn.xy * (1. - pud) * (1. - cov * .7), 0.);
    bump = .62;
    gloss = mix(film * .16, .12, pud) * (1. - cov);
    c = fallen(c, p, .25 + .75 * sst(S - 1.2, S, ax), L);
}
    var n = normalize(wn + vec3f(tn.x, 0., tn.y) * bump);
    if W.rain > .05 && pud > .3 && L < 40. { n = rings(n, p); }
    let l = lit(c, n, face, 0., p, i.position.xy, i.world.w, true);
    var o = l.color;
    // слабый блик; в лужах его нет: решение владельца, отражений не делать
    let E = (p - W.cam) / max(L, .001);
    let nv = 1. - clamp(dot(-E, n), 0., 1.);
    let H = normalize(W.sun_dir - E);
    o += l.sun * pow(max(dot(n, H), 0.), mix(mix(9., 22., on), 160., pud)) * mix(.035 * on, .16, gloss) * (1. - pud) * (.4 + .6 * nv * nv);
    // мокрая дорога тянет от фар длинную полосу
    if gloss > .05 {
        for (var k = 0; k < 2; k++) {
            if W.hp[k].w > .01 {
                let d = normalize(W.hp[k].xyz - p);
                let h2 = normalize(d - E);
                let s = max(dot(normalize(vec3f(h2.x, h2.y * .4, h2.z)), normalize(vec3f(n.x, n.y * .4, n.z))), 0.);
                o += vec3f(1., .86, .62) * pow(s, 60.) * gloss * max(dot(-d, W.hd[k].xyz), 0.) * W.hp[k].w * .5;
            }
        }
    }
    return vec4f(air(o, p), alpha);
}
