// небесный купол: небо, перистые облака, звёзды, Млечный Путь, метеоры, сияние, луна, пелена
// check: VIEW_PROJECTION_PERSPECTIVE
import super::world::{W, sst, h31, vn, sky_grad};
import bevy_pbr::render::mesh_view_bindings::view;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) dir: vec3f,
}

@vertex
fn vertex(@location(0) position: vec3f) -> Out {
    var o: Out;
    o.dir = position;
    let c = view.clip_from_view * vec4f((view.view_from_world * vec4f(position, 0.)).xyz, 1.);
    // глубина обратная: дальняя плоскость это почти ноль
    o.position = vec4f(c.xy, 0., c.w);
    return o;
}

fn v3(p: vec3f) -> f32 {
    let i = floor(p);
    var f = p - i;
    f = f * f * (3. - 2. * f);
    let a = mix(mix(h31(i), h31(i + vec3f(1., 0., 0.)), f.x), mix(h31(i + vec3f(0., 1., 0.)), h31(i + vec3f(1., 1., 0.)), f.x), f.y);
    let b = mix(mix(h31(i + vec3f(0., 0., 1.)), h31(i + vec3f(1., 0., 1.)), f.x), mix(h31(i + vec3f(0., 1., 1.)), h31(i + vec3f(1., 1., 1.)), f.x), f.y);
    return mix(a, b, f.z);
}
// звёзды двух размеров, у каждой свой оттенок и мерцание
fn stars(v: vec3f, k: f32, lim: f32, sz: f32) -> vec3f {
    let q = v * k;
    let i = floor(q);
    let h = h31(i);
    if h < lim { return vec3f(0.); }
    let o = fract(q) - .5;
    let j = vec3f(h31(i + 7.1), h31(i + 3.7), h31(i + 5.3)) - .5;
    let d = length(o - j * .6);
    let tw = .72 + .28 * sin(W.time * (1.5 + 3. * j.x) + h * 900.);
    let b = fract(h * 731.);
    return mix(vec3f(1., .78, .58), vec3f(.66, .80, 1.15), fract(h * 377.)) * sst(sz, 0., d) * tw * (.25 + 1.9 * b * b * b);
}
fn cl(p: vec2f) -> f32 {
    return vn(p) * .5 + vn(p * 2.1 + 3.) * .26 + vn(p * 4.3 + 9.) * .15 + vn(p * 8.9 + 1.) * .09;
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let v = normalize(i.dir);
    var c = sky_grad(v);
    let up = max(v.y, 0.);
    let open = 1. - W.cover;
    let day = 1. - W.night;
    // синее над головой, тёплый пояс у низкого солнца
    c *= mix(vec3f(1.), vec3f(.80, .90, 1.04), sst(.08, .75, up) * open * day);
    let side = max(dot(normalize(vec3f(v.x, 0., v.z) + 1e-5), normalize(vec3f(W.sun_dir.x, 0., W.sun_dir.z) + 1e-5)), 0.);
    c += W.ss * vec3f(.42, .20, .04) * exp(-up * 9.) * side * side * side * sst(.42, .02, W.sun_dir.y) * open * day;
    // перья льда очень высоко, вытянутые ветром
    if v.y > .03 && W.cover < .9 {
        let w = normalize(W.wind.xy + 1e-4);
        let p = v.xz / (v.y + .34) * 2.1 + W.cloud_off * .6;
        let r = vec2f(dot(p, w), dot(p, vec2f(-w.y, w.x)));
        let bend = vn(r * .8 + 11.) * 1.6;
        let m = sst(.50, .82, vn(r * vec2f(.62, .95) + 3.) * .75 + vn(r * 1.9 + 7.) * .25);
        let f = vn(vec2f(r.x * .9 + bend, r.y * 5. + bend * 2.)) * .5 + vn(vec2f(r.x * 2.3 + bend, r.y * 13. + bend * 4.)) * .32 + vn(vec2f(r.x * 5., r.y * 31. + bend * 6.)) * .18;
        let a = m * sst(.30, .80, f) * sst(.04, .28, v.y) * .42 * open;
        c = mix(c, W.hor * .60 + W.sun * .36 + vec3f(.05) * day, a * (1. - W.night * .85));
    }
    // след самолёта
    if W.jb.w > .01 {
        let a = W.ja;
        let ab = W.jb.xyz - a;
        let l2 = dot(ab, ab);
        let s = clamp(dot(v - a, ab) / l2, 0., 1.);
        let age = (1. - s) * sqrt(l2);
        let d = length(v - a - ab * s) / (.0009 + .011 * age);
        let gap = sst(.004, .010, age * step(0., dot(v - a, ab)));
        let k = exp(-d * d) * gap * (.55 + .45 * vn(vec2f(s * 60., 3.))) * exp(-age * 2.6) * W.jb.w;
        c = mix(c, W.hor * .5 + W.sun * .55, k * open * day * .85);
        let t = length(v - W.jb.xyz) / .0009;
        c += vec3f(1.) * exp(-t * t) * .8 * W.jb.w * day * open;
    }
    if W.night > .01 {
        let k = open * W.night * sst(0., .16, v.y);
        if k > .001 {
            c += (stars(v, 170., .982, .34) * 1.1 + stars(v, 70., .985, .17) * 3.4) * k;
            // Млечный Путь: рваная полоса с тёмными просветами и пылью мелких звёзд
            let b = dot(v, normalize(vec3f(.5, .35, .8)));
            let bd = exp(-b * b * 26.);
            let dust = v3(v * 4.5) * .5 + v3(v * 11.) * .3 + v3(v * 27.) * .2;
            let lane = sst(.36, .62, v3(v * 6. + 20.) * .7 + v3(v * 17.) * .3);
            c += (mix(vec3f(.050, .058, .100), vec3f(.105, .085, .095), dust) * bd * sst(.25, .72, dust) * (.35 + .65 * lane) * .9 + stars(v, 280., .955, .42) * bd * .8) * k;
        }
        // метеоры
        for (var n = 0; n < 3; n++) {
            if W.mb[n].w > 0. {
                let a = W.ma[n].xyz;
                let ab = W.mb[n].xyz - a;
                let L = length(ab);
                let t = W.ma[n].w;
                let s = dot(v - a, ab) / (L * L);
                let d = length(v - a - ab * clamp(s, 0., 1.));
                let tail = sst(t - .85, t, s) * step(s, t);
                let w = .0009 + .0016 * tail;
                let hd = length(v - a - ab * t);
                c += (vec3f(.75, .92, 1.1) * tail * tail * exp(-d * d / (w * w)) * 2.6 + vec3f(1., .95, .85) * exp(-hd * hd / 1.4e-5) * 3.) * sin(3.1416 * clamp(t, 0., 1.)) * W.mb[n].w * sst(0., .1, v.y);
            }
        }
        // северное сияние, редкий гость
        if W.aurora > .01 && v.y > .01 {
            let az = atan2(v.x, -v.z);
            var s = vec3f(0.);
            for (var n = 0; n < 3; n++) {
                let k = f32(n);
                let fold = vn(vec2f(az * (2.2 + k * .8) + W.time * .015 + k * 9., k * 5. + W.time * .01));
                let h = v.y - (.07 + k * .075 + (fold - .5) * .20 + .05 * sin(az * 3. + k * 2.));
                let ray = vn(vec2f(az * 34. + fold * 26. + W.time * .25, k * 7. + W.time * .06)) * .6 + vn(vec2f(az * 90. + fold * 50. - W.time * .3, k)) * .4;
                s += mix(vec3f(.05, .60, .30), vec3f(.36, .12, .50), sst(.06, .30, h)) * sst(-.012, .018, h) * exp(-max(h, 0.) * (3.2 + 5. * (1. - ray))) * (.25 + .95 * ray * ray) * (.55 + .45 * vn(vec2f(az * 3. - W.time * .05, k + 40.))) * (1. - k * .22);
            }
            c += s * sst(1.9, .5, abs(az + .15)) * sst(.01, .06, v.y) * W.aurora * open * .62;
        }
    }
    // диск солнца
    c += W.sun_on * vec3f(1.6, 1.25, .85) * sst(.99955, .9998, dot(v, W.sun_dir)) * sst(-.02, .02, v.y);
    if W.night > .01 {
        let m = dot(v, W.moon);
        let r = acos(clamp(m, -1., 1.));
        c += (vec3f(.085, .10, .145) * exp(-r * 9.) + vec3f(.014, .016, .022) * exp(-(r - .385) * (r - .385) * 5200.)) * W.night * open * sst(-.02, .1, W.moon.y);
        let mp = v - W.moon;
        let cr = vn(mp.xz * 90. + 4.) * .5 + vn(mp.xy * 160.) * .3;
        c += (sst(.99985, .99992, m) * vec3f(.95, .93, .85) * (.72 + .35 * cr) + pow(max(m, 0.), 900.) * vec3f(.10, .11, .15)) * sst(-.02, .05, v.y) * (1. - W.cover * .9) * min(1., W.night * 2.);
    }
    // высокая пелена и сплошная облачность; отдельные облака это модели
    if v.y > 0. {
        let p = v.xz / (v.y + .16) * .9 + W.cloud_off * 1.4;
        let n = cl(p);
        let n2 = cl(p + W.sun_dir.xz * .10);
        var a = sst(.80 - W.cover * .62, 1.02 - W.cover * .50, n + .16) * sst(0., .14, v.y);
        let light = clamp(.55 + (n - n2) * 3.2, 0., 1.);
        let base = mix(W.hor, vec3f(dot(W.hor, vec3f(.33))), .5) * mix(1.04, .72, W.cover);
        let hi = base + W.sun * .20 * (1. - W.cover * .6);
        a = mix(a * .30, max(a, .80), sst(.45, .95, W.cover)) * sst(0., .16, v.y) * exp(-W.haze_k * 640. / (v.y + .10));
        c = mix(c, mix(base * .80, hi, light), a) + W.flash * vec3f(.5, .55, .75) * a * sst(.3, .7, n);
    }
    return vec4f(c, 1.);
}
