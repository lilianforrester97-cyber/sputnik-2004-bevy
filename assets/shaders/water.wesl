// река, озеро, водопады и ручей. Без зеркала: так решил владелец.
// check: VIEW_PROJECTION_PERSPECTIVE, RIVER
// check: VIEW_PROJECTION_PERSPECTIVE, LAKE
// check: VIEW_PROJECTION_PERSPECTIVE, FALLS
// check: VIEW_PROJECTION_PERSPECTIVE, FALLS, BROOK
import super::world::{W, sst, h21, vn, air, cloud_shade};
import super::lit::lit;
import bevy_pbr::render::{mesh_functions, view_transformations::position_world_to_clip};

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3f,
@if(!FALLS)
    // доля пути от середины к берегу
    @location(1) e: f32,
@if(FALLS)
    // поперёк, вдоль, доля пути вниз, крутизна
    @location(1) f: vec4f,
}
struct Out {
    @builtin(position) position: vec4f,
    @location(0) world: vec4f,
    @location(1) f: vec4f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var p = (mesh_functions::get_world_from_local(v.instance_index) * vec4f(v.position, 1.)).xyz;
@if(RIVER)
    p.y += .035 * sin(p.x * .9 - W.time * 2.6) + .05 * sin(p.x * .37 + p.z * .8 - W.time * 1.7);
    var o: Out;
    o.position = position_world_to_clip(p);
    o.world = vec4f(p, cloud_shade(p));
@if(!FALLS)
    o.f = vec4f(v.e, 0., 0., 0.);
@if(FALLS)
    o.f = v.f;
    return o;
}

@if(RIVER)
@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let face = normalize(cross(dpdy(p), dpdx(p)));
    let e = i.f.x;
    let q = vec2f(p.x * .22 - W.time * .55, p.z * .5);
    let w1 = vn(q * 2.2 + vn(q * 1.1) * 1.6);
    let w2 = vn(vec2f(p.x * 1.1 - W.time * 3.1, p.z * 2.7));
    let rap = sst(.45, .8, vn(vec2f(p.x * .021, 3.)));
    let foam = sst(.72 - rap * .13, .86, w1 * .72 + w2 * .33 + sst(.72, 1.02, e) * .20);
    var c = mix(vec3f(.030, .170, .185), vec3f(.085, .36, .36), sst(.2, .75, vn(q * 1.3 + 4.) * .7 + e * .35));
    c = mix(c, vec3f(.62, .70, .70), foam * .85);
    let up = face * sign(face.y + 1e-5);
    var o = lit(c, up, up, 0., p, i.position.xy, i.world.w, true).color;
    let E = normalize(p - W.cam);
    let gz = 1. - clamp(-E.y, 0., 1.);
    o *= 1. + (w1 - .5) * .40 + (w2 - .5) * .16;
    o += vec3f(.030, .072, .078) * (W.amb + W.sun * .35) * gz * gz * gz * (1. - foam);
    return vec4f(air(o, p), 1.);
}

@if(LAKE)
@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let face = normalize(cross(dpdy(p), dpdx(p)));
    let e = i.f.x;
    let q = p.xz * .10 + W.wind.xy * W.time * .05;
    let w1 = vn(q * 3. + vn(q * 1.7) * 2.);
    let w2 = vn(p.xz * vec2f(1.3, .8) + W.time * vec2f(.5, .3));
    var c = mix(vec3f(.035, .150, .185), vec3f(.10, .33, .33), sst(.62, 1., e) * .85 + w1 * .16);
    c = mix(c, vec3f(.55, .60, .58), sst(.985, 1.02, e + (w2 - .5) * .03) * .55);
    let up = face * sign(face.y + 1e-5);
    var o = lit(c, up, up, 0., p, i.position.xy, i.world.w, true).color;
    let E = normalize(p - W.cam);
    let rip = (.03 + .11 * W.wind.z) * (.35 + w1);
    var drop = 0.;
    if W.rain > .05 && distance(p, W.cam) < 60. {
        let g = p.xz * 2.4;
        let t = fract(W.time * 1.3 + h21(floor(g)) * 7.);
        let r = length(fract(g) - .5);
        drop = sin((r - t * .5) * 40.) * sst(.10, 0., abs(r - t * .5)) * (1. - t) * W.rain;
    }
    let gz = 1. - clamp(-E.y, 0., 1.);
    o *= 1. + (w1 - .5) * rip * 3.4 + (w2 - .5) * rip * 1.8 + drop * .35;
    o += vec3f(.030, .072, .080) * (W.amb + W.sun * .35) * gz * gz * gz;
    return vec4f(air(o, p), 1.);
}

@if(BROOK)
@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let f = i.f;
    let st = clamp(f.w, 0., 1.);
    let v = f.y * 1.6 - W.time * mix(2.6, 6.5, st);
    let deep = (W.amb * .55 + W.sun * .16) * vec3f(.36, .58, .62);
    let foam = W.amb * .95 + W.sun * .52;
    if f.w < 0. {
        // заводь под уступом
        let r = abs(f.x);
        let ring = sst(.52, .74, vn(p.xz * 2.4 + vec2f(W.time * .5, -W.time * .4)) + (1. - r) * .32);
        return vec4f(air(mix(deep, foam, ring * .75), p), .9 * (1. - sst(.86, 1., r)));
    }
    let s = vn(vec2f(f.x * 3.4, v * .55)) * .6 + vn(vec2f(f.x * 8., v * 1.3)) * .4;
    let e = 1. - sst(.62, 1., abs(f.x) + (vn(vec2f(f.x * 2., v * .4)) - .5) * .5);
    let c = mix(deep * 1.25, foam, sst(.34, .66, s) * mix(.45, 1., st));
    return vec4f(air(c, p), e * mix(.78, .55 + .45 * sst(.25, .6, s), st) * sst(0., .05, f.z));
}

@if(FALLS && !BROOK)
@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    let f = i.f;
    let v = f.y - W.time * 7.5;
    let s = vn(vec2f(f.x * 3.2 + f.y * .02, v * .11)) * .6 + vn(vec2f(f.x * 7., v * .33)) * .4;
    let e = 1. - sst(.45, 1., abs(f.x) + (vn(vec2f(f.x * 2., f.y * .23)) - .5) * .7);
    let al = e * (.45 + .75 * sst(.30, .62, s)) * sst(0., .06, f.z) * (1. - sst(.90, 1., f.z));
    let c = mix(vec3f(.36, .48, .54), vec3f(.93, .96, 1.), sst(.30, .60, s) * (.55 + .45 * f.w)) * (W.amb * 1.25 + W.sun * .52);
    return vec4f(air(c, p), clamp(al, 0., .96));
}
