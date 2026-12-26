//! Стада пасутся, бродят и расступаются перед машиной, над хребтами кружат орлы. Перенос `game/src/fauna.js`.
use crate::{
    kit::{Rand, clamp},
    land::TAU,
    map::Map,
    vec::{Quat, V3, v3},
    vehicle::Colliders,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::FRAC_PI_2, fs, io, path::Path};

/// Вид зверя. Скорость под нарисованный шаг, м/с.
pub struct Kind {
    pub id: &'static str,
    v: f64,
    /// Сколько разных обликов в стаде.
    pub looks: usize,
    /// Есть ли поза «бежит».
    runs: bool,
}
const fn kind(id: &'static str, v: f64, looks: usize, runs: bool) -> Kind {
    Kind { id, v, looks, runs }
}
pub const KINDS: [Kind; 15] = [
    kind("horse", 0.62, 4, false),
    kind("sarlyk", 0.42, 3, false),
    kind("maral", 0.66, 2, false),
    kind("argali", 0.5, 2, false),
    kind("cow", 0.55, 3, false),
    kind("sheep", 0.5, 4, true),
    kind("dog", 1.05, 4, true),
    kind("fox", 0.95, 2, true),
    kind("reindeer", 0.62, 3, false),
    kind("bear", 0.7, 1, false),
    kind("goat", 0.6, 3, false),
    kind("cat", 0.5, 2, false),
    kind("chicken", 0.36, 4, false),
    kind("goose", 0.4, 3, false),
    kind("snow_leopard", 0.42, 1, false),
];
impl Kind {
    /// Облик у головы i: один самец марала, каждый третий архар баран, остальные по кругу.
    fn look(&self, i: usize) -> usize {
        match self.id {
            "maral" => usize::from(i > 0),
            "argali" => usize::from(!i.is_multiple_of(3)),
            _ => i % self.looks,
        }
    }
}

/// Кадров в цикле вблизи, средне и далеко.
pub const FRAMES: [usize; 3] = [18, 10, 1];
/// Границы ступеней, м. Дальше последней зверь не виден и не думает.
pub const NEAR: [f64; 3] = [42.0, 130.0, 700.0];

/// 1: загон, не гуляют и не пугаются. 2: вольер, гуляют.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Herd {
    pub id: String,
    pub n: usize,
    pub x: f64,
    pub z: f64,
    pub r: f64,
    #[serde(default)]
    pub pen: u8,
}
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct Nest {
    x: f64,
    y: f64,
    z: f64,
    r: f64,
}
#[derive(Deserialize, Clone, Debug)]
pub struct Herds {
    pub herds: Vec<Herd>,
    pub birds: Vec<Nest>,
}
impl Herds {
    pub fn load(assets: &Path) -> io::Result<Herds> {
        Herds::read(&serde_json::from_slice(&fs::read(assets.join("world/world.json"))?)?)
    }
    /// Из уже прочитанного `world.json`.
    pub fn read(about: &serde_json::Value) -> io::Result<Herds> {
        #[derive(Deserialize)]
        struct File {
            fauna: Herds,
        }
        Ok(File::deserialize(about)?.fauna)
    }
}

/// Какая сетка нужна: поза 0 пасётся или лежит, 1 идёт, 2 стоит, 3 бежит.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frame {
    pub pose: u8,
    pub lod: u8,
    pub step: u8,
}

/// Где и как нарисовать.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub p: V3,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub scale: f64,
}
impl Spot {
    /// Порядок поворотов YZX, модель смотрит в −x.
    pub fn turn(&self) -> Quat {
        Quat::axis(V3::Y, self.yaw).times(Quat::axis(V3::Z, self.pitch)).times(Quat::axis(V3::X, self.roll))
    }
}

#[derive(Clone, Debug)]
pub struct Animal {
    pub kind: usize,
    pub look: usize,
    herd: usize,
    pub x: f64,
    pub z: f64,
    /// Куда идёт.
    pub a: f64,
    pub s: f64,
    pub ph: f64,
    pub t: f64,
    pub fear: f64,
    pub go: bool,
    tx: f64,
    tz: f64,
    pub pose: u8,
    rand: Rand,
    /// Метров до камеры на последнем шаге.
    pub far: f64,
}
impl Animal {
    /// Номер стада.
    pub fn herd(&self) -> usize {
        self.herd
    }
    pub fn seen(&self) -> bool {
        self.far <= NEAR[2]
    }
    pub fn frame(&self) -> Frame {
        let lod = NEAR[..2].iter().take_while(|n| self.far >= **n).count();
        let n = FRAMES[lod];
        Frame { pose: if self.pose == 1 && self.fear > 0.0 && KINDS[self.kind].runs { 3 } else { self.pose }, lod: lod as u8, step: ((self.ph * n as f64).floor() as usize % n) as u8 }
    }
    pub fn spot(&self, map: &Map) -> Spot {
        let (s, c) = self.a.sin_cos();
        let up = map.mesh(self.x + c * 0.9, self.z + s * 0.9) - map.mesh(self.x - c * 0.9, self.z - s * 0.9);
        Spot { p: v3(self.x, map.mesh(self.x, self.z) - 0.02, self.z), yaw: s.atan2(-c), pitch: -up.atan2(1.8), roll: 0.0, scale: self.s }
    }
}

/// Орёл кружит, изредка машет.
#[derive(Clone, Debug)]
pub struct Bird {
    nest: Nest,
    a: f64,
    pub ph: f64,
    dir: f64,
}
impl Bird {
    pub fn spot(&self) -> Spot {
        let (b, h) = (self.nest, self.a + FRAC_PI_2 * self.dir);
        Spot { p: v3(b.x + self.a.cos() * b.r, b.y + (self.a * 0.7).sin() * 5.0, b.z + self.a.sin() * b.r), yaw: h.sin().atan2(-h.cos()), pitch: 0.0, roll: 0.32 * self.dir, scale: 1.35 }
    }
    pub fn step(&self) -> u8 {
        ((self.ph * FRAMES[1] as f64).floor() as usize % FRAMES[1]) as u8
    }
}

pub struct Fauna {
    pub herds: Vec<Herd>,
    pub all: Vec<Animal>,
    pub birds: Vec<Bird>,
}

/// Можно ли здесь стоять: не дорога, не дом, не дерево.
fn open(map: &Map, col: &Colliders, x: f64, z: f64) -> bool {
    map.road(x, z, None, None).is_none_or(|r| r.e >= 4.0) && col.at(x, z).all(|o| o.gap(x, z) >= if matches!(o, crate::vehicle::Solid::Post { .. }) { 0.8 } else { 1.1 })
}

/// Стадо рождается вокруг своего места. key: от чего зависит, как встанут.
fn birth(all: &mut Vec<Animal>, herd: usize, h: &Herd, key: &str, map: &Map, col: &Colliders) {
    let Some(kind) = KINDS.iter().position(|k| k.id == h.id) else { return };
    let root = Rand::new("fauna");
    for i in 0..h.n {
        let mut r = root.sub(&format!("{key}/{i}"));
        let (mut x, mut z) = (h.x, h.z);
        for _ in 0..14 {
            let (a, d) = (r.f(0.0, TAU), r.next().sqrt() * h.r);
            let (u, v) = (h.x + a.cos() * d, h.z + a.sin() * d);
            if open(map, col, u, v) && !all.iter().any(|o| (o.x - u).hypot(o.z - v) < 2.6) {
                (x, z) = (u, v);
                break;
            }
        }
        let (a, s, ph, t) = (r.f(0.0, TAU), r.f(0.93, 1.05), r.next(), r.f(1.0, 16.0));
        all.push(Animal { kind, look: KINDS[kind].look(i), herd, x, z, a, s, ph, t, fear: 0.0, go: false, tx: x, tz: z, pose: 0, rand: r, far: f64::INFINITY });
    }
}

impl Fauna {
    /// Редактор: стадо `i` заново, `n` голов; ноль значит, что его убрали.
    pub fn heads(&mut self, i: usize, n: usize, map: &Map, col: &Colliders) {
        self.all.retain(|o| o.herd != i);
        self.herds[i].n = n;
        let key = format!("e{i}/{}", self.all.len());
        birth(&mut self.all, i, &self.herds[i], &key, map, col);
    }
    /// Редактор: стадо переезжает целиком.
    pub fn carry(&mut self, i: usize, x: f64, z: f64) {
        let h = &mut self.herds[i];
        let (dx, dz) = (x - h.x, z - h.z);
        (h.x, h.z) = (x, z);
        for o in self.all.iter_mut().filter(|o| o.herd == i) {
            (o.x, o.z, o.tx, o.tz) = (o.x + dx, o.z + dz, o.tx + dx, o.tz + dz);
        }
    }
    /// Звать до того, как встанут машины: в игре звери рождаются раньше.
    pub fn new(data: Herds, map: &Map, col: &Colliders) -> Fauna {
        let mut all: Vec<Animal> = Vec::new();
        for (hi, h) in data.herds.iter().enumerate() {
            birth(&mut all, hi, h, &hi.to_string(), map, col);
        }
        let birds = data.birds.iter().enumerate().map(|(i, b)| Bird { nest: *b, a: i as f64 * 1.7, ph: 0.0, dir: if i % 2 == 1 { 1.0 } else { -1.0 } }).collect();
        Fauna { herds: data.herds, all, birds }
    }

    /// car: место и скорость машины, eye: камера. При dt = 0 все замирают.
    pub fn update(&mut self, dt: f64, car: (V3, V3), eye: V3, map: &Map, col: &Colliders) {
        let sp = car.1.len();
        for o in &mut self.all {
            o.far = (o.x - eye.x).hypot(o.z - eye.z);
            if o.seen() && dt > 0.0 {
                o.think(dt, &self.herds[o.herd], car.0, sp, map, col);
            }
        }
        for b in &mut self.birds {
            b.a += dt * 8.5 / b.nest.r * b.dir;
            b.ph = if (b.a * 1.9 + b.nest.r).sin() > 0.72 {
                (b.ph + dt * 0.9) % 1.0
            } else if b.ph > 0.02 {
                (b.ph + dt * 0.9).min(1.0) % 1.0
            } else {
                0.0
            };
        }
    }
}

impl Animal {
    fn think(&mut self, dt: f64, h: &Herd, car: V3, sp: f64, map: &Map, col: &Colliders) {
        let (dx, dz) = (self.x - car.x, self.z - car.z);
        let dc = dx.hypot(dz);
        self.t -= dt;
        self.fear = (self.fear - dt).max(0.0);
        if h.pen == 0 && (dc < 9.0 || (dc < 24.0 && sp > 5.0)) {
            self.fear = 2.6;
            let a = dz.atan2(dx);
            (self.tx, self.tz) = (self.x + a.cos() * 14.0, self.z + a.sin() * 14.0);
            self.go = true;
            self.t = 6.0;
        }
        let scared = self.fear > 0.0;
        if self.go {
            let e = (self.tz - self.z).atan2(self.tx - self.x) - self.a;
            let e = e.sin().atan2(e.cos());
            self.a += clamp(e, -1.0, 1.0) * (dt * if scared { 5.0 } else { 1.6 }).min(1.0);
            let v = KINDS[self.kind].v * self.s * if scared { 4.6 } else { 1.0 };
            let (nx, nz) = (self.x + self.a.cos() * v * dt, self.z + self.a.sin() * v * dt);
            self.pose = 1;
            self.ph = (self.ph + dt * 0.8 * if scared { 2.6 } else { 1.0 }) % 1.0;
            // от испуга можно выбежать и на дорогу
            if open(map, col, nx, nz) || self.fear > 1.5 {
                (self.x, self.z) = (nx, nz);
            } else {
                self.t = 0.0;
            }
            if self.t <= 0.0 || (self.tx - self.x).hypot(self.tz - self.z) < 0.7 {
                self.go = false;
                self.pose = if self.rand.chance(0.7) { 0 } else { 2 };
                self.t = self.rand.f(7.0, 24.0);
            }
        } else {
            self.ph = (self.ph + dt * 0.16) % 1.0;
            if self.t <= 0.0 {
                if h.pen != 1 && self.rand.chance(0.6) {
                    for _ in 0..6 {
                        let (a, l) = (self.rand.f(0.0, TAU), self.rand.next().sqrt() * h.r);
                        let (x, z) = (h.x + a.cos() * l, h.z + a.sin() * l);
                        if open(map, col, x, z) {
                            (self.tx, self.tz, self.go, self.t) = (x, z, true, 40.0);
                            break;
                        }
                    }
                } else {
                    self.pose = if self.pose != 0 { 0 } else { 2 };
                    self.t = self.rand.f(6.0, 18.0);
                }
            }
        }
        // машина зверя не сбивает: он отступает
        if dc < 2.0 && sp > 0.5 {
            let k = if dc == 0.0 { 1.0 } else { dc };
            self.x += dx / k * (2.2 - dc);
            self.z += dz / k * (2.2 - dc);
        }
    }
}
