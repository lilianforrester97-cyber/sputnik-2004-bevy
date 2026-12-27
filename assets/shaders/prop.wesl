// предметы и деревья: плоские грани, цвет в вершинах, один материал на весь мир
// check: VIEW_PROJECTION_PERSPECTIVE
// check: VIEW_PROJECTION_PERSPECTIVE, MELT_NEAR
// check: VIEW_PROJECTION_PERSPECTIVE, GRASS
// check: VIEW_PROJECTION_PERSPECTIVE, MELT_FAR, FAR_FORM
import super::prop_shape::{Vertex, place, melted};
import super::world::{W, sst, ign, pn, air, sky_grad, cloud_shade, paint, snowy, distant};
import super::lit::lit;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var tiles: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var tiles_sampler: sampler;

struct Out {
    @invariant @builtin(position) position: vec4f,
    // место в мире и тень облака
    @location(0) world: vec4f,
    // место внутри модели и вид поверхности
    @location(1) local: vec4f,
    @location(2) color: vec4f,
    @location(3) au: vec2f,
    @location(4) @interpolate(flat) org: vec3f,
}

@vertex
fn vertex(v: Vertex) -> Out {
    let p = place(v);
    var o: Out;
    o.position = position_world_to_clip(p.world);
    o.world = vec4f(p.world, cloud_shade(p.world));
    o.local = vec4f(p.local, floor(v.ax.x * 255. + .5));
    o.color = vec4f(v.color.rgb * v.ax.z * p.tint, v.ax.w);
    o.au = vec2f(v.au) / 1024.;
    o.org = p.org;
    return o;
}

@fragment
fn fragment(i: Out) -> @location(0) vec4f {
    let p = i.world.xyz;
    // производные до любых ветвлений
    let face = normalize(cross(dpdy(p), dpdx(p)));
    let ux = dpdx(i.au);
    let uy = dpdy(i.au);
    if melted(i.org, ign(i.position.xy)) { discard; }

    let K = floor(i.local.w + .5);
    let D = distance(p, W.cam);
    let leaf = select(0., 1., K == 3.);
    var c = i.color.rgb;
    var brush = .10;
    var wet = 1.;
    var snow = 1.;
    if K == 1. { brush = .30; }
    else if K == 2. { brush = .24; }
    else if K == 3. { brush = .09; wet = .45; snow = .92; c = distant(c, D); }
    else if K == 5. { brush = .03; }
    else if K == 6. || K == 7. { wet = 0.; snow = 0.; }
    else if K == 10. { brush = .20; }
    if K == 1. && D < 140. {
        // лишайник на камне
        let q = pn(i.local.xyz * 9. + 11.) * .6 + pn(i.local.xyz * 26.) * .4;
        c = mix(c, vec3f(.62, .30, .10), sst(.48, .80, q) * .40);
        c = mix(c, vec3f(.42, .40, .26), sst(.56, .86, pn(i.local.xyz * 7. + 77.) * .65 + pn(i.local.xyz * 31.) * .35) * .30);
    }
    var n = face;
@if(!FAR_FORM) {
    // кора и листва с плиток
    let tc = floor(i.color.w * 255. + .5);
    if tc > .5 && tc < 64. {
        let fk = 1. - sst(55., 100., D);
        if fk > 0. {
            let layer = select(tc - floor(tc / 8.) * 8. - 1., floor(tc / 8.) + 4., K == 3.);
            let t = textureSampleGrad(tiles, tiles_sampler, i.au, i32(layer), ux, uy);
            let w = (t.g - .5) * fk;
            c *= max(.12, 1. + (t.r * 2. - 1.) * fk * select(1.2, 1.05, K == 3.)) * vec3f(1. + .5 * w, 1. + .08 * w, 1. - .7 * w);
            let tn = (t.ba * 2. - 1.) * fk;
            let along = normalize(vec3f(face.z + 1e-5, 0., -face.x));
            n = normalize(face + (along * tn.x + cross(face, along) * tn.y) * select(.95, .55, K == 3.));
        }
    }
}
@if(GRASS)
    snow = .75;
    c = paint(c, i.local.xyz, brush, D);
    c = snowy(c, face, p, snow);
    c *= 1. - W.wet * wet * .36;

    if K == 7. { return vec4f(air(c * (.35 + 1.9 * W.night), p), 1.); }
    let E = (p - W.cam) / max(D, .001);
@if(FAR_FORM)
    let l = lit(c, n, face, leaf, p, i.position.xy, i.world.w, false);
@if(!FAR_FORM)
    let l = lit(c, n, face, leaf, p, i.position.xy, i.world.w, true);
    var o = l.color;
    if K == 3. {
        // свет сквозь листву против солнца
        let g = max(dot(E, W.sun_dir), 0.);
        o += c * vec3f(1.1, 1., .7) * l.sun * (.01 + .11 * g * g * g * g);
        return vec4f(air(o, p), 1.);
    }
    let R = reflect(E, face);
    let e = 1. - max(dot(-E, face), 0.);
    if K == 6. {
        // стекло; окна домов ночью горят
        let w = i.color.w;
        let lamp = mix(vec3f(1.25, .70, .25), vec3f(1., .47, .14) * (1.05 + .55 * fract(w * 37.)) * (.93 + .07 * sin(W.time * (2. + 3. * fract(w * 91.)) + w * 80.)), W.adv);
        o = o * .5 + sky_grad(vec3f(R.x, abs(R.y), R.z)) * (.06 + .6 * e * e * e * e) + lamp * W.night * step(.42, w);
    } else if K == 4. || K == 5. {
        let H = normalize(W.sun_dir - E);
        o += l.sun * pow(max(dot(face, H), 0.), select(50., 30., K == 4.)) * select(.10, .22, K == 4.) * .3;
    } else if W.wet > .05 {
        o += sky_grad(vec3f(R.x, abs(R.y), R.z)) * W.wet * (.03 + .22 * e * e * e * e * e) * step(.2, face.y);
    }
    return vec4f(air(o, p), 1.);
}
