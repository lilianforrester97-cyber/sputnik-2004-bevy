// постобработка: затенение касаний, сияние, лучи и итоговый проход. Порядок действий из post.js, docs/spec-sky-terrain-fx.md, 3.9
// check: MATERIAL_BIND_GROUP=0
// check: MATERIAL_BIND_GROUP=0, MULTISAMPLED
import super::world::{W, sst, h21, ign};
import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var src: texture_2d<f32>;
@group(0) @binding(3) var add: texture_2d<f32>;
@if(MULTISAMPLED)
@group(0) @binding(4) var depth: texture_depth_multisampled_2d;
@if(!MULTISAMPLED)
@group(0) @binding(4) var depth: texture_depth_2d;
@group(0) @binding(5) var occlusion: texture_2d<f32>;
@group(0) @binding(6) var beams: texture_2d<f32>;
// размытая даль: немного и сильно, в альфе её вес
@group(0) @binding(7) var soft_a: texture_2d<f32>;
@group(0) @binding(8) var soft_b: texture_2d<f32>;

const FAR: f32 = 14000.;

fn size() -> vec2f { return vec2f(textureDimensions(depth)); }
// метры до точки; небо это FAR
fn far_at(q: vec2i) -> f32 {
    let d = textureLoad(depth, clamp(q, vec2i(0), vec2i(size()) - 1), 0);
    return min(W.eye_z.w / max(d, 1e-7), FAR);
}
// место перед глазом: x вправо, y вверх, z к глазу
fn at(q: vec2i, s: vec2f) -> vec3f {
    let z = far_at(q);
    let n = (vec2f(q) + .5) / s * 2. - 1.;
    return vec3f(n.x * W.eye_x.w * z, -n.y * W.eye_y.w * z, -z);
}

// ---- затенение касаний, половинный размер: x затенение, y метры ----
@fragment
fn ao(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let s = size();
    let c = vec2i(floor(i.uv * s));
    let P = at(c, s);
    let z = -P.z;
    if z > 170. { return vec4f(1., z, 0., 1.); }
    let a = at(c + vec2i(1, 0), s) - P;
    let b = P - at(c - vec2i(1, 0), s);
    let u = at(c - vec2i(0, 1), s) - P;
    let d = P - at(c + vec2i(0, 1), s);
    let N = normalize(cross(select(b, a, abs(a.z) < abs(b.z)), select(d, u, abs(u.z) < abs(d.z))));
    let R = mix(.75, 2.6, sst(12., 90., z));
    let R2 = R * R;
    let px = clamp(s.y / (2. * W.eye_y.w) * R / z, 4., 90.);
    let an = 6.2832 * ign(i.position.xy);
    var o = 0.;
    for (var k = 0; k < 8; k++) {
        let g = an + f32(k) * 2.39996;
        let r = sqrt((f32(k) + .5) / 8.) * px;
        let w = at(c + vec2i(round(vec2f(cos(g), sin(g)) * r)), s) - P;
        let q = dot(w, w);
        let f = max(R2 - q, 0.) / R2;
        o += f * f * f * max(dot(w, N) - .015 - z * .0012, 0.) / (q + .02 * R2);
    }
    return vec4f(mix(max(0., 1. - o * R * .62), 1., sst(110., 170., z)), z, 0., 1.);
}

@fragment
fn ao_blur(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let px = 1. / vec2f(textureDimensions(src));
    let c = textureSampleLevel(src, smp, i.uv, 0.).xy;
    var s = c.x;
    var w = 1.;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let q = textureSampleLevel(src, smp, i.uv + (vec2f(f32(x), f32(y)) - .5) * px, 0.).xy;
            let k = max(0., 1. - abs(q.y - c.y) / (.25 + c.y * .035));
            s += q.x * k;
            w += k;
        }
    }
    return vec4f(s / w, c.y, 0., 1.);
}

// ---- сияние: вниз с порогом, потом вверх ----
fn four(uv: vec2f) -> vec3f {
    let px = 1. / vec2f(textureDimensions(src));
    let a = min(textureSampleLevel(src, smp, uv + px * vec2f(-.5, -.5), 0.).rgb, vec3f(12.));
    let b = min(textureSampleLevel(src, smp, uv + px * vec2f(.5, -.5), 0.).rgb, vec3f(12.));
    let c = min(textureSampleLevel(src, smp, uv + px * vec2f(-.5, .5), 0.).rgb, vec3f(12.));
    let d = min(textureSampleLevel(src, smp, uv + px * vec2f(.5, .5), 0.).rgb, vec3f(12.));
    return (a + b + c + d) * .25;
}
@fragment
fn bright(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let s = four(i.uv);
    return vec4f(s * sst(1., 1.9, max(s.r, max(s.g, s.b))), 1.);
}
@fragment
fn down(i: FullscreenVertexOutput) -> @location(0) vec4f {
    return vec4f(four(i.uv), 1.);
}
fn S(uv: vec2f) -> vec3f { return textureSampleLevel(src, smp, uv, 0.).rgb; }
@fragment
fn up(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let p = 1. / vec2f(textureDimensions(src));
    let u = i.uv;
    var s = S(u) * 4.;
    s += (S(u + vec2f(p.x, 0.)) + S(u - vec2f(p.x, 0.)) + S(u + vec2f(0., p.y)) + S(u - vec2f(0., p.y))) * 2.;
    s += S(u + p) + S(u - p) + S(u + p * vec2f(1., -1.)) + S(u + p * vec2f(-1., 1.));
    return vec4f(s / 16. + textureSampleLevel(add, smp, u, 0.).rgb, 1.);
}

// ---- размытие дали: отдельный режим, по умолчанию выключен. W.blur: слабое, сильное, откуда в метрах, сила ----
// угол над горизонтом в этой строке кадра
fn above(v: f32) -> f32 { return ((1. - v) * 2. - 1.) * W.eye_y.w - W.eye_z.y / max(W.eye_y.y, .1); }
@fragment
fn far(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let s = size();
    var o = vec4f(0.);
    for (var k = 0; k < 4; k++) {
        let q = i.uv + (vec2f(f32(k & 1), f32(k >> 1u)) - .5) * 2. / s;
        let z = far_at(vec2i(floor(q * s)));
        var w = sst(W.blur.z, W.blur.z * 1.35, z);
        if z >= FAR { w = 1. - sst(.05, .16, above(q.y)); }
        o += vec4f(min(textureSampleLevel(src, smp, q, 0.).rgb, vec3f(6.)), 1.) * w;
    }
    return o * .25;
}
fn blurred(uv: vec2f, r: f32) -> vec4f {
    let n = vec2f(textureDimensions(src));
    let px = r * (n.y * 4. / 1080.) / n;
    var o = textureSampleLevel(src, smp, uv, 0.) * 1.5;
    for (var k = 0; k < 8; k++) {
        let a = f32(k) * .7854;
        o += textureSampleLevel(src, smp, uv + vec2f(cos(a), sin(a)) * px * select(2.6, 1.4, (k & 1) == 0), 0.);
    }
    return o / 9.5;
}
@fragment
fn soft1(i: FullscreenVertexOutput) -> @location(0) vec4f { return blurred(i.uv, .5 + .8 * W.blur.w); }
@fragment
fn soft2(i: FullscreenVertexOutput) -> @location(0) vec4f { return blurred(i.uv, .7 + 1.3 * W.blur.w); }
@fragment
fn soft3(i: FullscreenVertexOutput) -> @location(0) vec4f { return blurred(i.uv, .9 + 2.4 * W.blur.w); }

// ---- лучи от солнца: складывается только небо ----
@fragment
fn rays(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let e = vec3f(dot(W.eye_x.xyz, W.sun_dir), dot(W.eye_y.xyz, W.sun_dir), -dot(W.eye_z.xyz, W.sun_dir));
    if e.z <= .01 { return vec4f(0.); }
    let sun = vec2f(e.x / e.z / W.eye_x.w, -e.y / e.z / W.eye_y.w) * .5 + .5;
    let s = size();
    let d = (sun - i.uv) * .045;
    let len = length(sun - i.uv);
    var q = i.uv + d * h21(i.position.xy + fract(W.time) * 61.);
    var w = 1.;
    var o = vec3f(0.);
    for (var k = 0; k < 20; k++) {
        let c = clamp(q, vec2f(0.), vec2f(.999));
        if far_at(vec2i(c * s)) >= FAR { o += min(textureSampleLevel(src, smp, c, 0.).rgb, vec3f(1.6)) * w; }
        w *= .93;
        q += d;
    }
    return vec4f(o * W.rays / 20. * exp(-len * 1.7), 1.);
}

// ---- итог ----
// цвета радуги от фиолетового внутри к красному снаружи
fn bow(t: f32) -> vec3f {
    return vec3f(sst(.50, .80, t) + .38 * (1. - sst(.02, .20, t)), sst(.22, .48, t) * (1. - sst(.60, .88, t)) * .9, (1. - sst(.30, .52, t)) * 1.05) * sst(0., .14, t) * (1. - sst(.84, 1., t));
}
fn tap(uv: vec2f) -> vec3f { return textureSampleLevel(src, smp, uv, 0.).rgb; }

@fragment
fn end(i: FullscreenVertexOutput) -> @location(0) vec4f {
    let s = size();
    let e = 1. / s;
    let u = i.uv;
    // в игре y вверх
    let g0 = vec2f(u.x, 1. - u.y);
    var q = u;
    var wet = 0.;
    if W.drops > .01 {
        // капли на стекле
        for (var k = 0; k < 2; k++) {
            let n = select(17., 9., k == 0);
            var g = vec2f(g0.x * s.x / s.y, g0.y) * n;
            g.y += W.time * select(.05, .10, k == 0) * (1. + W.speed * .3) * (h21(vec2f(floor(g.x), 3.)) * .8 + .2);
            let id = floor(g);
            let f = fract(g) - .5;
            let h = h21(id + f32(k) * 31.);
            let life = fract(W.time * .11 + h * 9.);
            let o = (vec2f(h21(id + 1.7), h21(id + 5.1)) - .5) * .6;
            let r = (.05 + .13 * fract(h * 71.)) * sst(0., .12, life) * sst(1., .55, life);
            let m = sst(r, r * .45, length((f - o) * vec2f(1., .82))) * step(1. - W.drops * .55, h);
            q += (f - o) * vec2f(1., -1.) * m * (-.54 / n);
            wet = max(wet, m);
        }
    }
    var c = tap(q);
    let z = far_at(vec2i(floor(u * s)));
    // резкость: разница с четырьмя соседями, на сильных краях придержана
    let n4 = (tap(q + vec2f(e.x, 0.)) + tap(q - vec2f(e.x, 0.)) + tap(q + vec2f(0., e.y)) + tap(q - vec2f(0., e.y))) * .25;
    let lm = dot(n4, vec3f(.33)) + .06;
    c = max(c + clamp(c - n4, vec3f(-lm * .22), vec3f(lm * .22)) * .62 * (1. - sst(500., 1100., z)), vec3f(0.));
    let shade = textureSampleLevel(occlusion, smp, u, 0.).x;
    c *= mix(1., shade, W.ao) * mix(vec3f(1.02, 1., .97), vec3f(1.), shade);
    if W.blur.w > .01 {
        let sky = z >= FAR;
        let a = textureSampleLevel(soft_a, smp, u, 0.);
        let b = textureSampleLevel(soft_b, smp, u, 0.);
        let k = select(3., 1., sky);
        if a.a > .01 { c = mix(c, a.rgb / a.a, W.blur.x * select(sst(W.blur.z, W.blur.z * 1.6, z), 1., sky) * min(1., a.a * k)); }
        if b.a > .01 { c = mix(c, b.rgb / b.a, W.blur.y * select(sst(W.blur.z * 1.2, W.blur.z * 2.8, z), 1., sky) * min(1., b.a * k)); }
    }
    if W.bow > .01 {
        // радуга: 42 градуса вокруг точки против солнца, вторая бледнее и перевёрнута
        let d = normalize(W.eye_x.xyz * (g0.x * 2. - 1.) * W.eye_x.w + W.eye_y.xyz * (g0.y * 2. - 1.) * W.eye_y.w - W.eye_z.xyz);
        let an = degrees(acos(clamp(dot(d, -W.sun_dir), -1., 1.)));
        c += (bow((an - 40.2) / 2.7) * .40 + bow((54. - an) / 3.6) * .09 + vec3f(.022) * (1. - sst(38.5, 40.4, an))) * (W.sun + .15) * W.bow * sst(180., 900., z) * sst(-.10, .06, d.y);
    }
    c += textureSampleLevel(add, smp, q, 0.).rgb * W.bloom + textureSampleLevel(beams, smp, u, 0.).rgb * step(.004, W.rays);
    c = c * W.exposure + wet * .015;
    // контраст вокруг середины, живее бледные цвета, холодные тени и тёплый свет
    let w3 = vec3f(.3, .55, .15);
    var l = max(dot(c, w3), 1e-4);
    c = mix(pow(max(c, vec3f(1e-4)) / .20, vec3f(1.18)) * .20, c * pow(l / .20, .18), .65);
    l = dot(c, w3);
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    c = max(mix(vec3f(l), c, W.saturation * (1.10 - .16 * (mx - mn) / (mx + .02))), vec3f(0.));
    c *= mix(vec3f(.95, .985, 1.07), vec3f(1.025, 1.005, .965), sst(.02, .55, l));
    if W.adv > .5 {
        let k = dot(c, w3);
        c *= mix(W.shade, W.light, sst(.015, .45, k));
        c = mix(c, c * pow(max(k, 1e-4) / .20, W.contrast), .8);
    }
    let a = max(c - .74, vec3f(0.));
    c = min(c, vec3f(.74)) + a / (1. + a / .27);
    let v = (u - .5) * vec2f(1., .9);
    c *= 1. - dot(v, v) * .24;
    c = pow(max(c, vec3f(0.)), vec3f(1. / 2.2));
    c = mix(c, vec3f(.03, .03, .035), W.fade) + (h21(i.position.xy + fract(W.time) * 61.) - .5) / 255.;
    // это уже значения экрана; дальше Bevy переведёт свет в sRGB сам, поэтому здесь обратный перевод
    c = clamp(c, vec3f(0.), vec3f(1.));
    return vec4f(select(pow((c + .055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(.04045)), 1.);
}
