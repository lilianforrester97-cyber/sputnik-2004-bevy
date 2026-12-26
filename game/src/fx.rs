//! Эффекты: дождь, снег, позёмка, листья, туман, птицы, мошки, пыль и брызги из-под колёс, следы шин, дым из труб.
//! Места частиц считает видеокарта, здесь только общие значения, рождение и карта высот. Перенос fx.js.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    car::Panel,
    cards::blanks,
    drive::{Land, Player},
    light::{Lamps, Skies},
    look::{FxLook, Layer, Looks},
};
use bevy::{
    camera::visibility::{NoAutoAabb, NoFrustumCulling},
    light::NotShadowCaster,
    prelude::*,
    render::storage::ShaderBuffer,
};
use serde_json::Value;
use sputnik_core::{
    kit::{Rand, clamp01, lerp, smooth},
    map::{Map, Surface},
    vec::V3,
};
use std::collections::HashMap;

pub struct FxPlugin;
impl Plugin for FxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Refill>().add_systems(Startup, build).add_systems(Update, refill.before(tick)).add_systems(Update, tick.after(Shoot).after(crate::far::fly).after(crate::fleet::show));
    }
}

/// Сторона карты высот и её шаг.
const HN: i64 = 64;
const HS: f64 = 2.0;
const TRAIL: usize = 14;
/// Точек в ленте следа.
const TAPE: usize = 420;
const SOFT: usize = 900;
const HARD: usize = 700;

/// Сколько частиц в слое на качестве «высокое».
const RAIN: f64 = 5200.0;
const SPLASH: f64 = 1500.0;
const SNOW: f64 = 4200.0;
const DRIFT: f64 = 150.0;
const LEAVES: f64 = 2600.0;
const WISPS: f64 = 46.0;
const MOTHS: f64 = 110.0;

type Bit = [[f32; 4]; 5];

/// Кольцо частиц: пыль и дым или брызги, камешки, искры.
struct Ring {
    bits: Vec<Bit>,
    at: usize,
    until: f64,
    fresh: bool,
}
impl Ring {
    fn new(n: usize) -> Ring {
        Ring { bits: vec![[[0.0; 4]; 5]; n], at: 0, until: 0.0, fresh: false }
    }
}

/// Лента следа одного колеса.
#[derive(Clone, Default)]
struct Tape {
    i: usize,
    x: f64,
    z: f64,
    d: f64,
    kind: u8,
    on: bool,
}

#[derive(Resource)]
struct Fx {
    values: Handle<ShaderBuffer>,
    soft_buffer: Handle<ShaderBuffer>,
    hard_buffer: Handle<ShaderBuffer>,
    mark_buffer: Handle<ShaderBuffer>,
    glow_buffer: Handle<ShaderBuffer>,
    blob_buffer: Handle<ShaderBuffer>,
    soft: Ring,
    hard: Ring,
    marks: Vec<[[f32; 4]; 2]>,
    tapes: [Tape; 4],
    seen: f64,
    due: [f64; 48],
    rnd: Rand,
    heights: Vec<f32>,
    keys: Vec<(i64, i64)>,
    centre: (i64, i64),
    left: bool,
    first: bool,
    cam: V3,
    speed: V3,
    off: [V3; 5],
    trail: [[f32; 4]; TRAIL],
    next: usize,
    fog: f64,
    birds: Option<(V3, f64, f64)>,
    /// деревьев в клетке 48 м: от них листопад
    trees: HashMap<(i64, i64), f64>,
    pub forest: f64,
}

fn build(mut commands: Commands, world: Res<Baked>, looks: Res<Looks>, lamps: Res<Lamps>, mut meshes: ResMut<Assets<Mesh>>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut mats: ResMut<Assets<FxLook>>) {
    let values = buffers.add(ShaderBuffer::from(vec![[0.0f32; 4]; ROWS]));
    let bits = |b: &mut Assets<ShaderBuffer>, n: usize| b.add(ShaderBuffer::from(vec![[0.0f32; 4]; n]));
    let (soft_buffer, hard_buffer, mark_buffer) = (bits(&mut buffers, SOFT * 5), bits(&mut buffers, HARD * 5), bits(&mut buffers, TAPE * 4 * 2));
    let about = &world.about;
    let n = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    let mut pipes: Vec<[f32; 4]> = about["smokes"].as_array().into_iter().flatten().map(|s| [n(s, "x"), n(s, "y"), n(s, "z"), if s["on"].as_bool().unwrap_or(true) { 1.0 } else { 0.0 }]).collect();
    if pipes.is_empty() {
        pipes.push([0.0; 4]);
    }
    let smoke = pipes.len() as u32 * 12;
    let pipe_buffer = buffers.add(ShaderBuffer::from(pipes));
    let all = if lamps.all.is_empty() { vec![[0.0; 4]] } else { lamps.all.clone() };
    let lamp_count = all.len() as u32;
    let lamp_buffer = buffers.add(ShaderBuffer::from(all));
    let life = crate::far::about(&world.assets);
    let full = |l: Vec<[f32; 4]>| if l.is_empty() { vec![[0.0; 4]] } else { l };
    // у фонарей сила на 10 больше: по этому шейдер отличает их от окон
    let lights = full(life.lights.iter().map(|l| [l[0], l[1], l[2], l[3] + l[4] * 10.0]).collect());
    let fires = full(about["fauna"]["extra"]["fires"].as_array().into_iter().flatten().map(|f| [n(f, "x"), n(f, "y"), n(f, "z"), f["k"].as_f64().unwrap_or(1.0) as f32]).collect());
    let (light_count, fire_count) = (lights.len() as u32, fires.len() as u32);
    let (light_buffer, fire_buffer) = (buffers.add(ShaderBuffer::from(lights)), buffers.add(ShaderBuffer::from(fires)));
    let (glow_buffer, blob_buffer) = (bits(&mut buffers, GLOWS * 2), bits(&mut buffers, BLOBS * 3));
    let list = [
        (Layer::Rain, RAIN as u32, &values),
        (Layer::Splash, SPLASH as u32, &values),
        (Layer::Snow, SNOW as u32, &values),
        (Layer::Drift, DRIFT as u32, &values),
        (Layer::Leaves, LEAVES as u32, &values),
        (Layer::Wisps, WISPS as u32, &values),
        (Layer::Wings, 68, &values),
        (Layer::Moths, MOTHS as u32, &values),
        (Layer::Soft, SOFT as u32, &soft_buffer),
        (Layer::Hard, HARD as u32, &hard_buffer),
        (Layer::Tracks, TAPE as u32 * 4, &mark_buffer),
        (Layer::Smoke, smoke, &pipe_buffer),
        (Layer::Halo, lamp_count, &lamp_buffer),
        (Layer::Glow, GLOWS as u32, &glow_buffer),
        (Layer::Blob, BLOBS as u32, &blob_buffer),
        (Layer::Lights, light_count, &light_buffer),
        (Layer::Fire, fire_count * 5, &fire_buffer),
        (Layer::Cranes, 0, &values),
    ];
    for (layer, count, extra) in list {
        let look = mats.add(FxLook { world: looks.world.clone(), fx: values.clone(), extra: extra.clone(), layer });
        let mesh = if layer == Layer::Cranes { crate::far::wedge() } else { blanks(count, [-1.0, 1.0]) };
        commands.spawn((layer, Mesh3d(meshes.add(mesh)), MeshMaterial3d(look), Transform::default(), if matches!(layer, Layer::Smoke | Layer::Blob | Layer::Fire) { Visibility::Inherited } else { Visibility::Hidden }, NoFrustumCulling, NoAutoAabb, NotShadowCaster));
    }
    let mut trees = HashMap::new();
    for k in world.layout.kinds.iter().filter(|k| k.cls == "tree") {
        for p in world.layout.places(k) {
            *trees.entry(((p.pos[0] as f64 / 48.0).floor() as i64, (p.pos[2] as f64 / 48.0).floor() as i64)).or_insert(0.0) += 1.0;
        }
    }
    commands.insert_resource(Fx {
        values,
        soft_buffer,
        hard_buffer,
        mark_buffer,
        glow_buffer,
        blob_buffer,
        soft: Ring::new(SOFT),
        hard: Ring::new(HARD),
        marks: vec![[[0.0; 4]; 2]; TAPE * 4],
        tapes: Default::default(),
        seen: -999.0,
        due: [0.0; 48],
        rnd: Rand::new("fx"),
        heights: vec![0.0; (HN * HN) as usize],
        keys: vec![(i64::MAX, 0); (HN * HN) as usize],
        centre: (i64::MAX, 0),
        left: true,
        first: true,
        cam: V3::ZERO,
        speed: V3::ZERO,
        off: [V3::ZERO; 5],
        trail: [[0.0, 0.0, 0.0, -1e3]; TRAIL],
        next: 0,
        fog: 0.0,
        birds: None,
        trees,
        forest: 0.0,
    });
}

/// Новые списки труб, ламп и костров после правки карты: место и сила.
#[derive(Resource, Default)]
pub struct Refill(pub Vec<(Layer, Vec<[f32; 4]>)>);

/// Буфер и заготовка нужной длины встают на место прежних.
fn refill(mut commands: Commands, mut new: ResMut<Refill>, looks: Res<Looks>, fx: Res<Fx>, layers: Query<(Entity, &Layer)>, mut meshes: ResMut<Assets<Mesh>>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut mats: ResMut<Assets<FxLook>>) {
    if new.0.is_empty() {
        return;
    }
    for (layer, mut list) in new.0.drain(..) {
        let Some((e, _)) = layers.iter().find(|l| *l.1 == layer) else { continue };
        if list.is_empty() {
            list.push([0.0; 4]);
        }
        let each = match layer {
            Layer::Smoke => 12,
            Layer::Fire => 5,
            _ => 1,
        };
        let mesh = meshes.add(blanks(list.len() as u32 * each, [-1.0, 1.0]));
        let look = mats.add(FxLook { world: looks.world.clone(), fx: fx.values.clone(), extra: buffers.add(ShaderBuffer::from(list)), layer });
        commands.entity(e).insert((Mesh3d(mesh), MeshMaterial3d(look)));
    }
}

/// Общие значения в vec4: 15 строк, след, блики, машина, высоты.
/// Сколько бликов и пятен бывает сразу.
const GLOWS: usize = 96;
const BLOBS: usize = 96;
const ROWS: usize = 15 + TRAIL + 2 + (HN * HN / 4) as usize;

struct Born {
    p: [f64; 3],
    v: [f64; 3],
    life: f64,
    size: f64,
    grow: f64,
    drag: f64,
    weight: f64,
    color: [f64; 4],
    stretch: f64,
    drift: f64,
    glow: f64,
}

impl Fx {
    fn rf(&mut self, a: f64, b: f64) -> f64 {
        self.rnd.f(a, b)
    }
    /// Сколько родить в этом кадре при такой частоте в секунду.
    fn count(&mut self, slot: usize, rate: f64, dt: f64) -> usize {
        self.due[slot] += rate.min(400.0) * dt;
        let n = self.due[slot].floor();
        self.due[slot] -= n;
        (n.max(0.0) as usize).min(24)
    }
    fn spawn(&mut self, hard: bool, t: f64, b: Born) {
        let seed = self.rnd.next();
        let r = if hard { &mut self.hard } else { &mut self.soft };
        let f = |a: [f64; 4]| a.map(|x| x as f32);
        r.bits[r.at] = [f([b.p[0], b.p[1], b.p[2], t]), f([b.v[0], b.v[1], b.v[2], b.life]), f([b.size, b.grow, b.drag, b.weight]), f(b.color), f([b.stretch, seed, b.drift, b.glow])];
        r.at = (r.at + 1) % r.bits.len();
        r.until = r.until.max(t + b.life);
        r.fresh = true;
    }

    /// Высоты земли вокруг: за кадр не больше 260 новых клеток.
    fn heights(&mut self, map: &Map, x: f64, z: f64) {
        let c = ((x / HS).round() as i64, (z / HS).round() as i64);
        if c == self.centre && !self.left {
            return;
        }
        self.centre = c;
        self.left = false;
        let mut rest = if self.first { usize::MAX } else { 260 };
        for j in 0..HN {
            for i in 0..HN {
                let (a, b) = (c.0 - HN / 2 + i, c.1 - HN / 2 + j);
                let o = (b.rem_euclid(HN) * HN + a.rem_euclid(HN)) as usize;
                if self.keys[o] == (a, b) {
                    continue;
                }
                if rest == 0 {
                    self.left = true;
                    return;
                }
                rest -= 1;
                self.keys[o] = (a, b);
                self.heights[o] = map.drive(a as f64 * HS, b as f64 * HS).h as f32;
            }
        }
    }

    /// Пыль, камешки, брызги, дым резины, выхлоп, искры.
    fn car(&mut self, map: &Map, pl: &Player, pass: &crate::audio::Passing, s: &sputnik_core::sky::Env, t: f64, dt: f64) {
        let car = &pl.car;
        let (v, sp) = (car.v, car.v.x.hypot(car.v.z));
        let (k, dir) = (smooth(3.0, 24.0, sp), car.f);
        let wet = smooth(0.25, 0.7, s.wet) * (1.0 - smooth(0.2, 0.5, s.snow_cover));
        let snow = smooth(0.12, 0.5, s.snow_cover);
        let dry = 1.0 - smooth(0.15, 0.5, s.wet);
        let gas = car.throttle;
        for (j, w) in car.wheels.iter().take(4).enumerate() {
            if !w.ground {
                continue;
            }
            let (rear, side) = (!w.front, if w.z > 0.0 { 1.0 } else { -1.0 });
            let (x, z) = (w.pos.x, w.pos.z);
            let g = map.drive(x, z).h;
            let y = if (w.pos.y - g).abs() > 1.2 { w.pos.y } else { g };
            let sl = clamp01(w.slip);
            let (sx, sz) = (-dir.z * side, dir.x * side);
            let loose = match w.surface {
                Surface::Gravel => 1.0,
                Surface::Dirt => 0.85,
                Surface::Grass => 0.25,
                _ => 0.0,
            };
            let grass = w.surface == Surface::Grass;
            let of = |a: f64, b: f64| if rear { a } else { b };
            let b = j * 6;
            if snow > 0.0 {
                for _ in 0..self.count(b, snow * of(34.0, 12.0) * (k + sl * 0.7), dt) {
                    let (a, c, e) = (self.rf(-0.15, 0.15), self.rf(-0.15, 0.15), self.rf(0.0, 1.6));
                    let born = Born { p: [x + a, y + 0.14, z + c], v: [v.x * 0.42 + sx * e, self.rf(0.5, 1.7) * (0.5 + k), v.z * 0.42 + sz * e], life: self.rf(0.7, 1.5), size: 0.16, grow: self.rf(0.7, 1.5), drag: 2.2, weight: 0.5, color: [0.95, 0.98, 1.06, 0.26], stretch: 0.0, drift: 0.7, glow: 0.0 };
                    self.spawn(false, t, born);
                }
            } else if loose > 0.0 && dry > 0.0 {
                let c = if grass { [0.52, 0.46, 0.28, 0.16] } else { [0.72, 0.58, 0.46, 0.25] };
                for _ in 0..self.count(b, loose * dry * of(30.0, 9.0) * (k * 0.9 + sl), dt) {
                    let (a, q, e) = (self.rf(-0.12, 0.12), self.rf(-0.12, 0.12), self.rf(-0.2, 1.1));
                    let born = Born { p: [x + a, y + 0.12, z + q], v: [v.x * 0.30 + sx * e, self.rf(0.35, 1.2), v.z * 0.30 + sz * e], life: self.rf(1.1, 2.3), size: 0.22, grow: self.rf(1.0, 2.1), drag: 1.7, weight: 0.06, color: c, stretch: 0.0, drift: 0.85, glow: 0.0 };
                    self.spawn(false, t, born);
                }
            }
            if loose > 0.0 && snow < 0.6 {
                for _ in 0..self.count(b + 1, loose * of(26.0, 8.0) * (k * 0.7 + sl * 1.4) * (0.4 + 0.6 * gas + sl), dt) {
                    let (q, m, e) = (self.rf(0.75, 1.15), self.rf(0.15, 0.5), self.rf(-0.8, 1.6));
                    let c = if grass { [0.24 * q, 0.25 * q, 0.10 * q, 1.0] } else { [0.42 * q, 0.34 * q, 0.29 * q, 1.0] };
                    let born = Born { p: [x, y + 0.06, z], v: [v.x * m + sx * e, self.rf(1.0, 3.3) * (0.4 + 0.6 * k + sl * 0.5), v.z * m + sz * e], life: self.rf(0.4, 0.8), size: self.rf(0.008, 0.021), grow: 0.0, drag: 0.3, weight: 9.8, color: c, stretch: 0.004, drift: 0.0, glow: 0.0 };
                    self.spawn(true, t, born);
                }
            }
            let deep = w.surface == Surface::Water;
            let water = if deep { 1.0 } else { wet };
            if water > 0.0 {
                for _ in 0..self.count(b + 2, water * of(34.0, 13.0) * k * if deep { 2.0 } else { 1.0 }, dt) {
                    let (a, q, e) = (self.rf(-0.1, 0.1), self.rf(-0.1, 0.1), self.rf(-0.1, 1.0));
                    let born = Born { p: [x + a, y + 0.16, z + q], v: [v.x * 0.5 + sx * e, self.rf(0.5, 1.5) * (0.4 + k), v.z * 0.5 + sz * e], life: self.rf(0.45, 1.0), size: 0.14, grow: self.rf(0.7, 1.4), drag: 2.6, weight: 0.7, color: [0.84, 0.90, 0.98, 0.17], stretch: 0.0, drift: 0.6, glow: 0.0 };
                    self.spawn(false, t, born);
                }
                for _ in 0..self.count(b + 3, water * of(46.0, 26.0) * (k + 0.04 * sp) * if deep { 2.0 } else { 0.8 }, dt) {
                    let (m, e) = (self.rf(0.4, 0.85), self.rf(0.2, 2.4));
                    let born = Born { p: [x, y + 0.05, z], v: [v.x * m + sx * e, self.rf(0.8, 2.6) * (0.3 + k), v.z * m + sz * e], life: self.rf(0.25, 0.55), size: self.rf(0.005, 0.011), grow: 0.0, drag: 0.5, weight: 9.8, color: [0.85, 0.92, 1.0, 0.55], stretch: 0.018, drift: 0.0, glow: 0.0 };
                    self.spawn(true, t, born);
                }
            }
            if w.surface == Surface::Asphalt && snow < 0.3 && sl > 0.25 && dry > 0.0 {
                for _ in 0..self.count(b + 4, dry * 40.0 * smooth(0.25, 0.8, sl), dt) {
                    let (a, q, e, f) = (self.rf(-0.1, 0.1), self.rf(-0.1, 0.1), self.rf(-0.4, 0.4), self.rf(-0.4, 0.4));
                    let born = Born { p: [x + a, y + 0.1, z + q], v: [v.x * 0.22 + e, self.rf(0.25, 0.9), v.z * 0.22 + f], life: self.rf(1.0, 2.1), size: 0.17, grow: self.rf(0.9, 1.9), drag: 1.5, weight: -0.18, color: [0.84, 0.84, 0.88, 0.17], stretch: 0.0, drift: 0.8, glow: 0.0 };
                    self.spawn(false, t, born);
                }
            }
        }
        // выхлоп: пар в холод, заметен только на малом ходу
        let at = car.p - car.u * car.pass.h;
        let n0 = clamp01(s.snow_cover.max(s.snow).max(s.night * 0.7).max(1.0 - s.sun_el / 16.0) * 1.1) * (1.0 - smooth(4.0, 13.0, sp));
        if n0 > 0.02 {
            let back = car.pass.length * 0.504;
            for _ in 0..self.count(40, 13.0 * n0 * (0.7 + gas), dt) {
                let (l, e) = (-0.52, self.rf(0.5, 1.1));
                let born = Born { p: [at.x - dir.x * back - dir.z * l, at.y + 0.27, at.z - dir.z * back + dir.x * l], v: [v.x * 0.6 - dir.x * e, self.rf(0.05, 0.25), v.z * 0.6 - dir.z * e], life: self.rf(0.8, 1.7), size: 0.06, grow: self.rf(0.35, 0.7), drag: 1.8, weight: -0.30, color: [0.92, 0.94, 1.0, 0.20 * n0], stretch: 0.0, drift: 0.7, glow: 0.0 };
                self.spawn(false, t, born);
            }
        }
        // встречная: только шлейф
        if let Some(o) = &pass.0 {
            let os = o.vel[0].hypot(o.vel[2]);
            let far = V3 { x: o.pos[0], y: o.pos[1], z: o.pos[2] }.dist(car.p);
            let much = wet.max(snow);
            if far < 90.0 && much > 0.05 && os > 4.0 {
                for _ in 0..self.count(41, much * 34.0 * smooth(4.0, 22.0, os), dt) {
                    let (ux, uz, s) = (o.vel[0] / os, o.vel[2] / os, 0.66 * self.rnd.sign());
                    let (x, z) = (o.pos[0] - ux * 1.3 - uz * s, o.pos[2] - uz * 1.3 + ux * s);
                    let born = Born { p: [x, map.drive(x, z).h + 0.15, z], v: [o.vel[0] * 0.45, self.rf(0.4, 1.3), o.vel[2] * 0.45], life: self.rf(0.5, 1.0), size: 0.15, grow: self.rf(0.7, 1.3), drag: 2.4, weight: 0.6, color: [0.88, 0.93, 1.0, 0.17], stretch: 0.0, drift: 0.6, glow: 0.0 };
                    self.spawn(false, t, born);
                }
            }
        }
        // удар: искры и крошка
        if car.hit > 0.06 {
            for _ in 0..((10.0 + 70.0 * car.hit).round() as usize).min(60) {
                let a = self.rf(0.0, 6.283);
                let nose = self.rnd.chance(0.6);
                let f = if nose { car.pass.length * 0.504 } else { self.rf(0.4, 2.2) };
                let side = if nose { self.rf(-0.85, 0.85) } else { 0.95 * self.rnd.sign() };
                let e = self.rf(1.5, 6.0) * (0.5 + car.hit);
                let born = Born { p: [at.x + dir.x * f - dir.z * side, at.y + self.rf(0.35, 0.6), at.z + dir.z * f + dir.x * side], v: [v.x * 0.5 + a.cos() * e, self.rf(0.6, 4.0), v.z * 0.5 + a.sin() * e], life: self.rf(0.25, 0.75), size: self.rf(0.006, 0.012), grow: 0.0, drag: 0.9, weight: 9.8, color: [1.0, 0.46, 0.12, 1.0], stretch: 0.03, drift: 0.0, glow: 1.0 };
                self.spawn(true, t, born);
            }
        }
    }

    /// Точка ленты: место, время, поперёк хода, вид, плотность. Дробная часть вида это путь в 1/64 м от начала круга.
    #[allow(clippy::too_many_arguments)]
    fn mark(&mut self, tape: usize, i: usize, at: V3, t: f64, side: (f64, f64), kind: u8, k: f64, way: f64) {
        self.marks[tape * TAPE + i] = [[at.x as f32, at.y as f32, at.z as f32, t as f32], [side.0 as f32, side.1 as f32, (kind as f64 + (way / 64.0).fract() * 0.999) as f32, k as f32]];
    }

    fn tracks(&mut self, map: &Map, pl: &Player, s: &sputnik_core::sky::Env, t: f64) -> bool {
        let mut any = false;
        for (j, w) in pl.car.wheels.iter().take(4).enumerate() {
            let (x, z) = (w.pos.x, w.pos.z);
            let sl = clamp01(w.slip);
            let (kind, k) = match w.surface {
                _ if !w.ground => (0, 0.0),
                Surface::Water => (0, 0.0),
                _ if s.snow_cover > 0.12 => (2, smooth(0.12, 0.5, s.snow_cover) * (0.75 + 0.25 * sl)),
                Surface::Asphalt => (0, smooth(0.22, 0.6, sl) * (1.0 - smooth(0.3, 0.7, s.wet))),
                Surface::Grass => (1, 0.55 + 0.45 * sl),
                _ => (1, 0.6 + 0.4 * sl),
            };
            let mut p = self.tapes[j].clone();
            let (dx, dz) = (x - p.x, z - p.z);
            let d = dx.hypot(dz);
            if k < 0.03 || d > 4.0 {
                self.tapes[j] = Tape { on: false, x, z, ..p };
                continue;
            }
            if d < 0.02 {
                continue;
            }
            let side = (-dz / d, dx / d);
            let g = map.drive(x, z).h;
            let at = V3 { x, y: if (w.pos.y - g).abs() > 1.2 { w.pos.y } else { g } + 0.018, z };
            if !p.on || p.kind != kind {
                (p.on, p.kind) = (true, kind);
                p.i = (p.i + 1) % TAPE;
                self.mark(j, p.i, at, t, side, kind, 0.0, p.d);
                p.i = (p.i + 1) % TAPE;
                (p.x, p.z) = (x, z);
                p.d += d;
            }
            self.mark(j, p.i, at, t, side, kind, k, p.d + d);
            let next = (p.i + 1) % TAPE;
            self.mark(j, next, at, t, side, kind, 0.0, p.d + d);
            if d > 0.42 {
                (p.x, p.z, p.i) = (x, z, next);
                p.d += d;
            }
            self.tapes[j] = p;
            any = true;
        }
        if any {
            self.seen = t;
        }
        any
    }
}

fn v4(a: V3, w: f64) -> [f32; 4] {
    [a.x as f32, a.y as f32, a.z as f32, w as f32]
}

#[allow(clippy::too_many_arguments)]
fn tick(
    fx: Option<ResMut<Fx>>,
    time: Res<Time>,
    land: Res<Land>,
    player: Res<Player>,
    panel: Res<Panel>,
    skies: Res<Skies>,
    lamps: Res<Lamps>,
    (cranes, passing): (Res<crate::far::Cranes>, Res<crate::audio::Passing>),
    eye: Single<(&Transform, &Projection), With<Eye>>,
    window: Single<&Window>,
    mut layers: Query<(&Layer, &mut Visibility)>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let Some(mut fx) = fx else { return };
    let fx = &mut *fx;
    let s = &skies.sky.env;
    let t = s.t;
    let dt = if skies.still { 0.0 } else { time.delta_secs_f64().min(0.05) };
    let (at, lens) = *eye;
    let cam = V3 { x: at.translation.x as f64, y: at.translation.y as f64, z: at.translation.z as f64 };
    let look = at.forward().as_dvec3();
    if fx.first {
        fx.cam = cam;
    }
    let jump = cam.dist(fx.cam) > 12.0;
    if dt > 0.0 {
        fx.speed = if jump || fx.first { V3::ZERO } else { fx.speed + ((cam - fx.cam) * (1.0 / dt) - fx.speed) * (1.0 - (-dt * 10.0).exp()) };
    }
    fx.cam = cam;
    fx.heights(&land.map, cam.x + look.x * 14.0, cam.z + look.z * 14.0);
    fx.first = false;

    let car = &player.car;
    let sp = car.v.x.hypot(car.v.z);
    let ground = player.pose.p - player.pose.q.rot(V3::Y) * car.pass.h;
    let dir = player.pose.q.rot(V3::X);
    let gust = 0.8 + 0.2 * (t * 0.7).sin() + 0.12 * (t * 1.9 + 1.0).sin();
    let wv = s.wind * 9.0 * gust;
    let wind = V3 { x: s.wind_dir[0] * wv, y: 0.0, z: s.wind_dir[1] * wv };
    let fov = match lens {
        Projection::Perspective(p) => p.fov as f64,
        _ => 1.0,
    };
    let pix = 2.0 * (fov * 0.5).tan() / (window.physical_height().max(200) as f64);
    let lamp = [0.0, 1.0, 1.7][panel.lights.min(2) as usize] * (0.10 + 0.9 * s.night);
    let tail = if panel.lights > 0 { 0.10 * s.night } else { 0.0 } + car.brake * 0.8 * (0.15 + 0.85 * s.night);

    // сдвиги коробок копятся и берутся по модулю
    let shift = |o: &mut V3, v: V3, a: f64, b: f64| *o = V3 { x: (o.x + v.x * dt) % a, y: (o.y + v.y * dt) % b, z: (o.z + v.z * dt) % a };
    let fall = -(8.4 + 1.5 * s.rain);
    shift(&mut fx.off[0], V3 { y: fall, ..wind * 0.75 }, 2600.0, 1400.0);
    let mut rain = V3 { x: wind.x * 0.75 - fx.speed.x * 0.8, y: fall, z: wind.z * 0.75 - fx.speed.z * 0.8 };
    if rain.len() > 30.0 {
        rain = rain * (30.0 / rain.len());
    }
    shift(&mut fx.off[1], V3 { y: -1.35, ..wind * 0.8 }, 3000.0, 1500.0);
    let snow = V3 { x: wind.x * 0.8 - fx.speed.x, y: -1.35, z: wind.z * 0.8 - fx.speed.z };
    shift(&mut fx.off[2], wind * 1.1, 6000.0, 1.0);
    let drift = smooth(0.15, 0.6, s.snow_cover) * smooth(0.25, 0.75, s.wind);
    shift(&mut fx.off[3], V3 { y: -(0.75 + 0.5 * s.rain), ..wind * 0.45 }, 3400.0, 1300.0);
    shift(&mut fx.off[4], V3 { x: wind.x * 0.12 + 0.25, y: 0.0, z: wind.z * 0.12 + 0.1 }, 11600.0, 1.0);

    // листья: в снег и ливень почти не летят
    let here = fx.trees.get(&((car.p.x / 48.0).floor() as i64, (car.p.z / 48.0).floor() as i64)).copied().unwrap_or(0.0);
    fx.forest = if skies.still { clamp01(here / 16.0) } else { lerp(fx.forest, clamp01(here / 16.0), (dt * 1.5).min(1.0)) };
    let leaves = fx.forest * (1.0 - 0.8 * smooth(0.1, 0.4, s.snow_cover)) * if skies.adv { 1.1 } else { 0.55 };
    let last = fx.trail[(fx.next + TRAIL - 1) % TRAIL];
    if (car.p.x - last[0] as f64).hypot(car.p.z - last[1] as f64) > 3.0 {
        fx.trail[fx.next] = [car.p.x as f32, car.p.z as f32, smooth(4.0, 20.0, sp) as f32, t as f32];
        fx.next = (fx.next + 1) % TRAIL;
    }

    let fog = clamp01(s.fog * 0.85);
    fx.fog = if skies.still { fog } else { fx.fog + (fog - fx.fog) * (dt * 0.6).min(1.0) };
    let wisps = if fx.fog > 0.02 { 0.35 + 0.65 * fx.fog } else { 0.0 };

    // живность
    let fair = (1.0 - smooth(0.02, 0.25, s.rain + s.snow)) * (1.0 - smooth(0.3, 0.7, s.fog));
    let birds = fair * smooth(-2.0, 4.0, s.sun_el);
    let flies = fair * smooth(2.0, 9.0, s.sun_el) * (1.0 - smooth(0.45, 0.8, s.wind)) * (1.0 - smooth(0.0, 0.1, s.snow_cover));
    if fx.birds.is_none_or(|(p, _, _)| (p.x - cam.x).hypot(p.z - cam.z) > 330.0) {
        let a = look.z.atan2(look.x) + fx.rf(-0.55, 0.55);
        let y = cam.y + fx.rf(32.0, 58.0);
        fx.birds = Some((V3 { x: cam.x + a.cos() * 230.0, y, z: cam.z + a.sin() * 230.0 }, a + std::f64::consts::PI * fx.rf(0.5, 1.5), 0.0));
    }
    let (p, a, k) = fx.birds.as_mut().unwrap();
    *k = (*k + dt * 0.4).min(1.0);
    *a += (t * 0.13).sin() * 0.12 * dt + 0.035 * dt;
    p.x += a.cos() * 11.0 * dt;
    p.z += a.sin() * 11.0 * dt;
    let (flock, head, seen) = (V3 { y: p.y + (t * 0.21).sin() * 3.0, ..*p }, (a.cos(), a.sin()), *k);
    let moths = s.night * fair * if panel.lights > 0 { 1.0 } else { 0.0 } * (1.0 - smooth(8.0, 22.0, sp) * 0.7) * (1.0 - s.snow_cover);

    if dt > 0.0 && !jump {
        fx.car(&land.map, &player, &passing, s, t, dt);
        if fx.tracks(&land.map, &player, s, t)
            && let Some(mut b) = buffers.get_mut(&fx.mark_buffer)
        {
            b.clear();
            b.extend_from_slice(&fx.marks);
        }
    }
    for (ring, h) in [(&mut fx.soft, &fx.soft_buffer), (&mut fx.hard, &fx.hard_buffer)] {
        if std::mem::take(&mut ring.fresh)
            && let Some(mut b) = buffers.get_mut(h)
        {
            b.clear();
            b.extend_from_slice(&ring.bits);
        }
    }

    // слой слабее 0.012 выключен совсем
    let many = |n: f64, k: f64| if k > 0.012 { (n * clamp01(k)).round().max(1.0) } else { 0.0 };
    let splash = s.rain * (1.0 - s.snow_cover);
    let count = [many(RAIN, s.rain), many(SPLASH, splash), many(SNOW, s.snow), many(DRIFT, drift)];
    let more = [many(LEAVES, leaves), many(WISPS, wisps), many(MOTHS, moths), 0.0];
    for (layer, mut v) in &mut layers {
        let on = match layer {
            Layer::Rain => count[0] > 0.0,
            Layer::Splash => count[1] > 0.0,
            Layer::Snow => count[2] > 0.0,
            Layer::Drift => count[3] > 0.0,
            Layer::Leaves => more[0] > 0.0,
            Layer::Wisps => more[1] > 0.0,
            Layer::Moths => more[2] > 0.0,
            Layer::Wings => birds + flies > 0.02,
            Layer::Soft => t < fx.soft.until,
            Layer::Hard => t < fx.hard.until,
            Layer::Tracks => t - fx.seen < 110.0,
            Layer::Smoke | Layer::Blob | Layer::Fire => true,
            Layer::Lights => s.night > 0.3,
            Layer::Cranes => cranes.fly,
            Layer::Halo => s.night > 0.2 && skies.adv,
            Layer::Glow => !lamps.glow.is_empty(),
        };
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }

    let ctr = V3 { x: cam.x + look.x * 9.0, y: cam.y + 1.5, z: cam.z + look.z * 9.0 };
    let mut r: Vec<[f32; 4]> = Vec::with_capacity(ROWS);
    r.extend([
        v4(ctr, t),
        v4(ground, pix),
        v4(dir, lamp),
        v4(wind, tail),
        v4(rain, 0.55 + 0.45 * s.rain),
        v4(fx.off[0], 0.6 + 0.4 * s.rain),
        v4(snow, 0.7 + 0.3 * s.snow),
        v4(fx.off[1], 0.5 + 0.5 * drift),
        v4(fx.off[2], 0.62 * smooth(0.0, 0.6, fx.fog)),
        v4(fx.off[3], 0.16 + 0.22 * s.wind),
        v4(fx.off[4], 0.8),
        v4(flock, birds * seen),
        [head.0 as f32, head.1 as f32, flies as f32, s.wind as f32],
        count.map(|x| x as f32),
        more.map(|x| x as f32),
    ]);
    r.extend(fx.trail);
    r.push(v4(cranes.p, if cranes.fly { 1.0 } else { 0.0 }));
    r.push([cranes.dir[0] as f32, cranes.dir[1] as f32, 0.0, 0.0]);
    r.extend(fx.heights.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]));
    // пустые места гаснут: сила и ширина ноль
    let fill = |from: Vec<[f32; 4]>, n: usize| from.into_iter().chain(std::iter::repeat([0.0; 4])).take(n).collect::<Vec<_>>();
    for (h, rows) in [(&fx.glow_buffer, fill(lamps.glow.concat(), GLOWS * 2)), (&fx.blob_buffer, fill(lamps.blobs.concat(), BLOBS * 3))] {
        if let Some(mut b) = buffers.get_mut(h) {
            b.clear();
            b.extend(rows);
        }
    }
    if let Some(mut b) = buffers.get_mut(&fx.values) {
        b.clear();
        b.extend(r);
    }
}
