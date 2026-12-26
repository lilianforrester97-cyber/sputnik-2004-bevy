// облака-модели и дальние горные гряды: свой свет, теней нет
// check: VIEW_PROJECTION_PERSPECTIVE, CLOUDS
// check: VIEW_PROJECTION_PERSPECTIVE, RANGES
import super::world::{W, sst, vn, pn, air, sky_grad, bent};
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
@if(RANGES)
    @location(1) color: vec4f,
@if(RANGES)
    @location(2) normal: vec3f,
}
struct Out {
    @invariant @builtin(position) position: vec4f,
    @location(0) world: vec3f,
@if(RANGES)
    @location(1) color: vec3f,
@if(RANGES)
    @location(2) normal: vec3f,
@if(RANGES)
    @location(3) local: vec3f,
}
@if(RANGES)
// оттенок камня и вид: 0 снежный, 1 лесистый, 2 ледник, 3 красная глина
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> kind: vec4f;

@vertex
fn vertex(v: Vertex) -> Out {
    let M = mesh_functions::get_world_from_local(v.instance_index);
    var o: Out;
    o.world = (M * vec4f(v.position, 1.)).xyz;
    o.position = position_world_to_clip(o.world);
@if(RANGES) {
    o.color = v.color.rgb;
    o.normal = normalize((M * vec4f(v.normal, 0.)).xyz);
    o.local = v.position;
}
    return o;
}

@if(CLOUDS)
@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world;
    let N = normalize(cross(dpdy(p), dpdx(p)));
    let l = max(dot(N, W.sun_dir), 0.);
    let v = normalize(p - W.cam);
    let hi = sst(-.35, .75, N.y);
    var c = mix(W.top * .30 + W.hor * .56 + W.amb * .22, W.hor * .46 + W.amb * .5, hi) + W.sun * (.08 + .62 * l * l + .10 * hi) * mix(1., .35, W.cover);
    c += W.sun * pow(max(dot(v, W.sun_dir), 0.), 14.) * (1. - abs(dot(N, v))) * .9 * (1. - W.cover);
    c = mix(c, vec3f(dot(c, vec3f(.33))) * .85, W.cover * .5) * mix(.75, 1., 1. - W.night);
    c = mix(c, sky_grad(v), 1. - exp(-distance(p, W.cam) * (W.haze_k * .8 + .00003)));
    return vec4f(c + W.flash * .4, 1.);
}

@if(RANGES)
@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world;
    let lp = i.local;
    var N = normalize(i.normal);
    let r1 = pn(vec3f(lp.x * .0085, lp.y * .003, lp.z * .0085));
    let r2 = pn(vec3f(lp.x * .024, lp.y * .008, lp.z * .024) + 7.);
    let r3 = pn(lp * .06);
    let h = r1 * 60. + r2 * 15.;
    let up = N.y;
    let dx = dpdx(p);
    let dy = dpdy(p);
    N = normalize(mix(N, bent(N, dx, dy, dpdx(h), dpdy(h)), 1. - sst(9., 34., max(length(dx), length(dy)))));
    let snow = sst(.30, .58, dot(i.color, vec3f(.33))) * sst(-.07, .07, up - .66 + (r2 - .5) * .80 + (r1 - .5) * .70 + (r3 - .5) * .25);
    let rock = min(i.color, vec3f(.30)) * kind.rgb * (.72 + .55 * r2);
    let white = max(i.color, vec3f(.62, .64, .72));
    let kd = floor(kind.w + .5);
    var a = mix(rock, white, select(snow, 0., kd == 1. || kd == 3.));
    if kd == 2. {
        // язык ледника: из котла под главной вершиной вниз в долину
        let g = lp.y / 1100.;
        let x0 = 120. + 260. * sin(g * 5.2 + .6);
        let wd = mix(230., 560., sst(.06, .60, g));
        let e = 1. - sst(.75, 1., abs(lp.x - x0) / wd + (r2 - .5) * .35);
        let on = e * sst(.035, .075, g + (r2 - .5) * .03) * (1. - sst(.55, .72, g + (r1 - .5) * .2));
        let cr = sst(.40, .62, vn(vec2f((lp.x - x0) * .010, lp.y * .062 + abs(lp.x - x0) * .010)));
        var ice = mix(vec3f(.05, .27, .42), vec3f(.52, .76, .86), cr * .70 + .30 * r3);
        ice = mix(ice, vec3f(.80, .89, .95), sst(.42, .70, g));
        a = mix(a, ice, on);
        a = mix(a, vec3f(.17, .15, .145), sst(0., .5, e) * (1. - sst(.5, .95, e)) * (1. - sst(.30, .5, g)) * .7);
    }
    if kd == 3. {
        let y = lp.y + r1 * 90.;
        let b1 = vn(vec2f(y * .021, 2.));
        let b2 = vn(vec2f(y * .07, 8.));
        a = mix(vec3f(.20, .035, .018), vec3f(.47, .10, .045), sst(.25, .6, b1));
        a = mix(a, vec3f(.68, .35, .15), sst(.62, .74, b1));
        a = mix(a, vec3f(.74, .60, .46), sst(.68, .80, b2) * .7) * (.75 + .5 * r2);
    }
    if kd == 1. {
        a = mix(rock, mix(vec3f(.055, .085, .055), vec3f(.26, .15, .045), sst(.45, .62, r1)), sst(.42, .56, r2 * .5 + r3 * .5) * .85);
    }
    a = mix(a, vec3f(.80, .82, .88), sst(.2, 1., W.snow) * sst(.1, .5, N.y));
    return vec4f(air(a * (W.sun * max(dot(N, W.sun_dir), 0.) + mix(W.amb_g, W.amb, N.y * .5 + .5)), p), 1.);
}
