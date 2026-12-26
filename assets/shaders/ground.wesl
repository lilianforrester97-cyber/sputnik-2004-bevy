// земля: дёрн, галька, скалы, цветные глины, утоптанная обочина. Вид решает гладкий склон, а не грань.
// check: VIEW_PROJECTION_PERSPECTIVE
import super::world::{W, sst, vn, pn, air, sky_grad, cloud_shade, paint, snowy, bent};
import super::lit::lit;
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var gravel: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var gravel_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var dirt: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var dirt_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
    @location(1) color: vec4f,
    // вид 10 дёрн, 2 галька; род утоптанного; тень; утоптанность
    @location(2) ax: vec4f,
    // гладкая нормаль и её доля в свете
    @location(3) an: vec4f,
}
struct Out {
    @invariant @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) color: vec4f,
    @location(2) an: vec4f,
    @location(3) ax: vec4f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let p = (mesh_functions::get_world_from_local(v.instance_index) * vec4f(v.position, 1.)).xyz;
    var o: Out;
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
    o.color = vec4f(v.color.rgb * v.ax.z, 1.);
    o.an = v.an;
    o.ax = v.ax;
    return o;
}

struct Cliff {
    color: vec3f,
    // доля скалы и рельеф в метрах
    rock: f32,
    relief: f32,
}

fn cliff(base: vec3f, p: vec3f, ny: f32, L: f32, px: f32) -> Cliff {
    var o = Cliff(base, 0., 0.);
    let q = p.xz;
    var st = ny + (vn(q * .045 + 3.) - .5) * .13 + (vn(q * .21 + 8.) - .5) * .08;
    st += (vn(q * .8 + 5.) - .5) * .06 * (1. - sst(60., 200., L));
    var rk = 1. - sst(.64, .81, st);
    if rk <= 0. { return o; }
    let nr = 1. - sst(260., 800., L);
    let md = 1. - sst(1200., 3200., L);
    let bf = 1. - sst(350., 1300., L);
    let y = p.y + vn(q * .013) * 34. + vn(q * .05 + 5.) * 9. + vn(q * .15 + 1.) * 2.4 * bf;
    let low = mix(.5, vn(vec2f(y * .11, 3.5)), md * (.30 + .60 * sst(.30, .66, vn(q * .019 + p.y * .014 + 13.))));
    let bed = low * .72 + mix(.5, vn(vec2f(y * .34, 7.5)), bf) * .28;
    var fine = .5;
    var scree = .5;
    if nr > 0. {
        fine = mix(.5, vn(vec2f(y * .85, 9.) + q * .03) * .6 + pn(p * .7) * .4, nr);
        scree = mix(.5, vn(q * 1.1), nr);
    }
    let crk = mix(.5, pn(vec3f(q.x * .085, p.y * .013, q.y * .085) + 4.) * .65 + pn(vec3f(q.x * .23, p.y * .035, q.y * .23)) * .35, md);
    var c = mix(vec3f(.1441, .0953, .0953), vec3f(.2961, .1912, .1946), sst(.22, .55, bed));
    c = mix(c, vec3f(.5089, .3050, .2307), sst(.55, .82, bed) * .85);
    c = mix(c, vec3f(.2051, .2122, .2874), sst(.50, .78, vn(q * .009 + 21.)) * .45);
    c *= (.88 + .24 * fine) * mix(.66, 1.06, sst(.26, .56, crk));
    c = mix(c, vec3f(.3968, .2384, .0723), sst(.58, .80, vn(q * .035 + 40.) * .6 + bed * .4) * .30);
    c = mix(c, mix(vec3f(.2664, .1981, .1779), vec3f(.4452, .3325, .2789), scree), sst(.54, .72, st) * .55);
    let ledge = sst(.56, .78, low) * sst(.46, .60, st) * sst(.40, .60, crk) * (1. - sst(1.2, 4., px));
    rk *= 1. - ledge * .92;
    o.relief = bed * 2.8 + crk * 3.4 + fine * .5 * nr;
    o.rock = rk;
    o.color = mix(base, c, rk);
    return o;
}

// слои красной, охристой, белой и лиловой глины на западе
fn clay(p: vec3f) -> vec3f {
    let y = p.y + vn(p.xz * .008) * 46. + vn(p.xz * .035) * 7.;
    let a = vn(vec2f(y * .055, 2.));
    let b = vn(vec2f(y * .19, 8.));
    var c = mix(vec3f(.2051, .0331, .0176), vec3f(.4793, .0953, .0423), sst(.25, .6, a));
    c = mix(c, vec3f(.6939, .3515, .1441), sst(.62, .74, a));
    c = mix(c, vec3f(.7605, .6105, .4678), sst(.70, .80, b) * .75);
    c = mix(c, vec3f(.1470, .0685, .1070), sst(.30, .20, b) * .6);
    return c * (.80 + .30 * vn(p.xz * .06 + p.y * .02));
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let dx = dpdx(p);
    let dy = dpdy(p);
    let face = normalize(cross(dy, dx));
    let px = max(length(dx), length(dy));
    let q = p.xz;
    let D = distance(p, W.cam);
    let kw = clamp((i.ax.x * 255. - 2.) * .125, 0., 1.);
    let slope = normalize(i.an.xyz + vec3f(0., 1e-4, 0.));
    var n = normalize(mix(face, slope, i.an.w));
    var c = i.color.rgb;
    var rk = 0.;
    var relief = 0.;
    if kw > 0. {
        if D > 60. {
            // осенние и зелёные поля вдали
            let au = vn(q * .0105 + 2.) * .7 + vn(q * .037) * .3;
            c = mix(c, select(vec3f(.1144, .1441, .0356), vec3f(.3712, .1620, .0284), au > .5), sst(.02, .30, abs(au - .5)) * .42 * sst(60., 260., D) * kw);
        }
        if D > 420. && p.x > -2700. {
            // издалека лес это ковёр крон
            let cn = vn(q * .105) * .6 + vn(q * .26 + 5.) * .4;
            let fm = sst(.27, .43, vn(q * .0062 + 9.) * .7 + vn(q * .021) * .3) * sst(420., 900., D) * (1. - sst(430., 520., p.y)) * sst(.70, .82, slope.y) * kw;
            let cr = mix(vec3f(.050, .072, .045), vec3f(.21, .135, .040), sst(.42, .60, vn(q * .031 + 3.) * .55 + cn * .45));
            c = mix(c, cr * (.35 + 1.15 * cn), fm * .90);
        }
        let k = cliff(c, p, slope.y, D, px);
        c = mix(c, k.color, kw);
        rk = k.rock * kw;
        relief = k.relief;
    }
    let bn = bent(n, dx, dy, dpdx(relief), dpdy(relief));
    n = normalize(mix(n, bn, rk * (1. - sst(.5, 2.6, px))));
    if p.x < -2150. && kw > 0. {
        let mr = sst(-2250., -2900., p.x + (vn(q * .006) - .5) * 420.) * sst(12., 60., p.y) * kw;
        if mr > 0. { c = mix(c, clay(p), mr); }
    }
    var brush = .16;
    var smooth_edge = 0.;
    let gr = 1. - rk;
    // производные выборок до ветвления
    let g1x = dx.xz * .255;
    let g1y = dy.xz * .255;
    if gr > .004 {
        // мазки дёрна
        let nr = exp(-D * .02);
        let a = vn(q * .9);
        var b = .5;
        var f = .5;
        if nr > .03 { b = vn(q * 3.7 + 9.); }
        if nr > .06 { f = mix(.5, vn(q * vec2f(15., 6.) + 3.), min(1., nr * 6. - .36)); }
        c *= mix(1., .80 + .30 * a + (.16 * b + .26 * f - .20) * nr, gr);
        c = mix(c, c * vec3f(1.18, .98, .62), sst(.36, .92, vn(q * .23 + 5.)) * .62 * gr);
        if kw < 1. {
            var g = .5;
            var g2 = .5;
            if nr > .05 { g = vn(q * 9.); g2 = vn(q * 23.); }
            c *= mix(1., .78 + .30 * g + .22 * sst(.50, .74, g2) * nr, (1. - kw) * gr);
        }
        // к дороге сквозь траву всё больше гравия или земли
        let tw = i.ax.w * 3. - 1.;
        if tw > -.7 {
            smooth_edge = sst(-.7, .3, tw);
            let m = tw + (a - .5) * .46 + (vn(q * 2.6 + 31.) - .5) * .30 + (b - .5) * .20 * nr;
            if m > -.25 {
                let on = sst(.12, .86, m) * sst(0., .5, gr);
                let dust = sst(-.25, .5, m) * (1. - on) * gr;
                let gc = textureSampleGrad(gravel, gravel_sampler, q * .255, g1x, g1y).rgb * .92 * (.92 + .16 * a);
                let dc = mix(textureSampleGrad(dirt, dirt_sampler, q * .25, g1x, g1y).rgb, gc, sst(.30, .95, a * .6 + b * .4) * .4) * .86;
                let tc = mix(gc, dc, sst(.15, .85, i.ax.y));
                c = mix(c, mix(c * .86, tc, .40), dust * .6);
                c = mix(c, tc, on);
                brush = mix(brush, .05, on);
            }
        }
    }
    c = paint(c, p * vec3f(1., .6, 1.), brush, D);
    c = snowy(c, n, p, 1.);
    c *= 1. - W.wet * .36;
    var ns = n;
    if smooth_edge > 0. { ns = normalize(mix(n, i.an.xyz, smooth_edge)); }
    var o = lit(c, ns, n, 0., p, i.position.xy, i.world.w, true).color;
    if W.wet > .05 {
        let E = (p - W.cam) / max(D, .001);
        let R = reflect(E, n);
        let e = 1. - max(dot(-E, n), 0.);
        o += sky_grad(vec3f(R.x, abs(R.y), R.z)) * W.wet * (.03 + .22 * e * e * e * e * e) * step(.2, n.y);
    }
    return vec4f(air(o, p), 1.);
}
