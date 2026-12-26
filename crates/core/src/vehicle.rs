//! Физика машины: колёса на пружинах, один мотор, сцепление по покрытию, прицеп на шаре.
//! Перенос классов `Car`, `Colliders`, `joint`, `touch` из `game/src/car.js` один в один. Оси тела: x вперёд, y вверх, z вправо.
use crate::kit::{clamp, clamp01, lerp, smooth};
use crate::map::{Drive, Map, Surface};
use crate::vec::{Quat, V3, v3};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::{fs, io, path::Path};

const G: f64 = 9.81;

/// Погода, которую чувствуют шины.
#[derive(Clone, Copy, Debug, Default)]
pub struct Weather {
    pub wet: f64,
    pub snow: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub throttle: f64,
    pub brake: f64,
    /// -1 влево, 1 вправо.
    pub steer: f64,
    pub hand: bool,
}

/// (сцепление, сопротивление качению)
fn tyre(s: Surface) -> (f64, f64) {
    match s {
        Surface::Asphalt => (1.02, 0.013),
        Surface::Gravel => (0.66, 0.035),
        Surface::Dirt => (0.64, 0.04),
        Surface::Grass => (0.52, 0.075),
        Surface::Water => (0.60, 0.09),
    }
}
pub fn grip(s: Surface, w: Weather) -> f64 {
    let road = s == Surface::Asphalt;
    tyre(s).0 * lerp(1.0, if road { 0.74 } else { 0.86 }, w.wet) * lerp(1.0, if road { 0.42 } else { 0.62 }, w.snow)
}

fn curve(t: &[[f64; 2]], x: f64) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    if x <= t[0][0] {
        return t[0][1];
    }
    for p in t.windows(2) {
        if x < p[1][0] {
            return lerp(p[0][1], p[1][1], (x - p[0][0]) / (p[1][0] - p[0][0]));
        }
    }
    0.0
}
fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn flag<'a, D: serde::Deserializer<'a>>(d: D) -> Result<bool, D::Error> {
    // в паспортах встречаются и true, и 1
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Bool(b) => b,
        serde_json::Value::Number(n) => n.as_f64() != Some(0.0),
        _ => false,
    })
}

/// Паспорт машины из `vehicles/passports.json`.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Passport {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "flag")]
    pub trailer: bool,
    pub m: f64,
    /// Высота центра масс.
    pub h: f64,
    pub droop: f64,
    #[serde(rename = "L")]
    pub length: f64,
    #[serde(rename = "W")]
    pub width: f64,
    #[serde(rename = "T")]
    pub height: f64,
    #[serde(rename = "R")]
    pub radius: f64,
    pub mid: f64,
    pub ox: f64,
    pub oz: f64,
    pub cz: f64,
    pub base: f64,
    pub grip: f64,
    pub cd: f64,
    /// Наибольший поворот колёс.
    pub max: f64,
    pub curve: Vec<[f64; 2]>,
    pub nm: f64,
    pub idle: f64,
    pub red: f64,
    pub gears: Vec<f64>,
    pub fin: f64,
    pub drv: String,
    pub nd: f64,
    /// Обычная скорость в трафике, м/с.
    pub v: f64,
    pub fire: f64,
    /// [x, z, переднее, имя колеса, доля веса]
    pub contacts: Vec<(f64, f64, f64, Option<String>, f64)>,
    pub circles: Vec<f64>,
    pub body: Vec<[f64; 3]>,
    pub hitch: Option<[f64; 2]>,
    pub ball: Option<[f64; 2]>,
    /// Глаз камеры на капоте: вперёд и вверх.
    pub eye: [f64; 2],
    /// Мотоцикл.
    #[serde(deserialize_with = "flag")]
    pub wire: bool,
    /// Двухколёсный, держит равновесие.
    #[serde(deserialize_with = "flag")]
    pub bal: bool,
    #[serde(deserialize_with = "flag")]
    pub lean: bool,
    pub model: Wheels,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Wheels {
    pub wheels: HashMap<String, Vec<serde_json::Value>>,
    pub rt: f64,
}

impl Default for Passport {
    fn default() -> Self {
        Passport { id: String::new(), name: String::new(), trailer: false, m: 1.0, h: 0.5, droop: 0.119, length: 1.0, width: 1.0, height: 1.0, radius: 0.5, mid: 0.0, ox: 0.0, oz: 0.0, cz: 0.0, base: 1.0, grip: 1.0, cd: 0.0, max: 0.0, curve: Vec::new(), nm: 0.0, idle: 0.0, red: 1.0, gears: vec![1.0, 1.0], fin: 1.0, drv: "r".into(), nd: 1.0, v: 0.0, fire: 1.0, contacts: Vec::new(), circles: Vec::new(), body: Vec::new(), hitch: None, ball: None, eye: [0.6, 1.2], wire: false, bal: false, lean: false, model: Wheels::default() }
    }
}

impl Passport {
    pub fn load_all(assets: &Path) -> io::Result<HashMap<String, Arc<Passport>>> {
        #[derive(Deserialize)]
        struct File {
            vehicles: HashMap<String, Passport>,
        }
        let f: File = serde_json::from_slice(&fs::read(assets.join("vehicles/passports.json"))?)?;
        Ok(f.vehicles.into_iter().map(|(k, v)| (k, Arc::new(v))).collect())
    }
    pub fn wheel_radius(&self, name: Option<&str>) -> f64 {
        let r = name.and_then(|n| self.model.wheels.get(n)).and_then(|w| w.get(3)).and_then(|v| v.as_f64()).unwrap_or(0.0);
        if r == 0.0 { self.model.rt } else { r }
    }
}

/// По чему едут: карта или ровная проверочная площадка.
pub trait Road {
    fn drive(&self, x: f64, z: f64) -> Drive;
}
impl Road for Map {
    fn drive(&self, x: f64, z: f64) -> Drive {
        Map::drive(self, x, z)
    }
}
/// Бесконечный ровный асфальт.
pub struct Flat;
impl Road for Flat {
    fn drive(&self, _: f64, _: f64) -> Drive {
        Drive { h: 0.0, surface: Surface::Asphalt, d: 0.0, s: 0.0, road: None }
    }
}

/* ---------- препятствия в клетках 12 м ---------- */

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(untagged)]
pub enum Solid {
    Line {
        a: [f64; 2],
        b: [f64; 2],
        #[serde(default)]
        rail: Option<f64>,
    },
    Post {
        x: f64,
        z: f64,
        r: f64,
        y: Option<f64>,
    },
}

#[derive(Default)]
pub struct Colliders {
    all: Vec<Option<Solid>>,
    cells: HashMap<i64, Vec<u32>>,
}

impl Colliders {
    pub fn load(assets: &Path) -> io::Result<Colliders> {
        Ok(Colliders::read(&serde_json::from_slice(&fs::read(assets.join("world/world.json"))?)?))
    }
    /// Из уже прочитанного `world.json`: сначала круги, потом отрезки, номера идут подряд.
    pub fn read(about: &serde_json::Value) -> Colliders {
        let mut c = Colliders::default();
        for v in ["circles", "segs"].iter().filter_map(|k| about.get(k)?.as_array()).flatten() {
            let p = |k: &str| v.get(k).and_then(|q| q.as_array()).map(|q| [q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0)]);
            let n = |k: &str| v.get(k).and_then(|q| q.as_f64());
            let truthy = v.get("rail").is_some_and(|q| !matches!(q, serde_json::Value::Null | serde_json::Value::Bool(false)));
            match (p("a"), p("b")) {
                (Some(a), Some(b)) => c.add(Solid::Line { a, b, rail: truthy.then_some(1.0) }),
                _ => c.add(Solid::Post { x: n("x").unwrap(), z: n("z").unwrap(), r: n("r").unwrap(), y: n("y") }),
            };
        }
        c
    }
    fn key(x: f64, z: f64) -> i64 {
        (x / 12.0).floor() as i64 * 4096 + (z / 12.0).floor() as i64
    }
    fn keys(o: &Solid) -> Vec<i64> {
        let mut k = Vec::new();
        match *o {
            Solid::Post { x, z, r, .. } => {
                for i in [-1.0, 0.0, 1.0] {
                    for j in [-1.0, 0.0, 1.0] {
                        k.push(Self::key(x + i * (r + 1.4), z + j * (r + 1.4)));
                    }
                }
            }
            Solid::Line { a, b, .. } => {
                let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 4.0).ceil() as i64 + 1;
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    for u in [-1.5, 1.5] {
                        for v in [-1.5, 1.5] {
                            k.push(Self::key(lerp(a[0], b[0], t) + u, lerp(a[1], b[1], t) + v));
                        }
                    }
                }
            }
        }
        k.sort_unstable();
        k.dedup();
        k
    }
    pub fn add(&mut self, o: Solid) -> u32 {
        let id = self.all.len() as u32;
        for k in Self::keys(&o) {
            self.cells.entry(k).or_default().push(id);
        }
        self.all.push(Some(o));
        id
    }
    pub fn cut(&mut self, id: u32) {
        self.set(id, None);
    }
    /// Переставить или убрать, номер остаётся прежним.
    pub fn set(&mut self, id: u32, new: Option<Solid>) {
        if let Some(o) = std::mem::replace(&mut self.all[id as usize], new) {
            for k in Self::keys(&o) {
                if let Some(c) = self.cells.get_mut(&k) {
                    c.retain(|q| *q != id);
                }
            }
        }
        for k in new.iter().flat_map(Self::keys) {
            self.cells.entry(k).or_default().push(id);
        }
    }
    pub fn at(&self, x: f64, z: f64) -> impl Iterator<Item = Solid> + '_ {
        self.cells.get(&Self::key(x, z)).into_iter().flatten().filter_map(|i| self.all[*i as usize])
    }
}

/* ---------- машина ---------- */

#[derive(Clone, Debug)]
pub struct Wheel {
    pub name: Option<String>,
    pub x: f64,
    pub z: f64,
    pub front: bool,
    pub drive: bool,
    load: f64,
    k: f64,
    pair: Option<usize>,
    pub r: f64,
    /// Опора прицепа, а не колесо.
    rest: bool,
    pub comp: f64,
    pub spin: f64,
    pub slip: f64,
    pub ground: bool,
    pub surface: Surface,
    pub pos: V3,
    pub n: f64,
}

#[derive(Clone, Debug)]
pub struct Car {
    pub pass: Arc<Passport>,
    /// Центр масс.
    pub p: V3,
    pub q: Quat,
    pub v: V3,
    pub w: V3,
    pub f: V3,
    pub u: V3,
    pub r: V3,
    inertia: V3,
    im: f64,
    pub wheels: Vec<Wheel>,
    dw: usize,
    pub auto: bool,
    /// 0 задняя, 1.. вперёд.
    pub gear: usize,
    pub rpm: f64,
    pub shift: f64,
    held: f64,
    pub steer: f64,
    pub steer_n: f64,
    pub throttle: f64,
    pub brake: f64,
    hand: bool,
    pub hit: f64,
    pub hit_at: V3,
    pub slip: f64,
    pub air: f64,
    pub lean: f64,
    /// Сколько секунд отцепленный прицеп стоит неподвижно.
    pub sleep: f64,
    pub km: f64,
    pub fuel: f64,
    pub tow: Option<Box<Car>>,
    /// Прицеп: прицеплен ли к машине и её тормоз.
    hung: Option<f64>,
    pub ball_gap: f64,
}

impl Car {
    pub fn new(pass: Arc<Passport>) -> Car {
        let mut c = Car { pass: pass.clone(), p: V3::ZERO, q: Quat::ONE, v: V3::ZERO, w: V3::ZERO, f: V3::X, u: V3::Y, r: V3::Z, inertia: V3::ZERO, im: 0.0, wheels: Vec::new(), dw: 0, auto: true, gear: 1, rpm: 0.0, shift: 0.0, held: 0.0, steer: 0.0, steer_n: 0.0, throttle: 0.0, brake: 0.0, hand: false, hit: 0.0, hit_at: V3::ZERO, slip: 0.0, air: 0.0, lean: 0.0, sleep: 0.0, km: 214306.4, fuel: 0.72, tow: None, hung: None, ball_gap: 0.0 };
        c.setup(pass);
        c
    }

    /// Другая машина на месте этой.
    pub fn setup(&mut self, pass: Arc<Passport>) {
        let p = &*pass;
        let wide = if p.wire { 0.9 } else { p.width.min(2.4) };
        self.inertia = v3(p.m * wide * wide * 0.126, p.m * p.length * p.length * 0.0772, p.m * p.length * p.length * 0.0702);
        self.im = self.inertia.y * 0.945;
        let n = p.contacts.len();
        self.wheels = p
            .contacts
            .iter()
            .enumerate()
            .map(|(i, (x, z, front, name, k))| {
                let (load, front) = (k * p.m, *front != 0.0);
                Wheel { x: x - p.ox, z: z - p.oz, front, drive: !p.trailer && (p.drv == "a" || (p.drv == "f") == front) && name.as_deref() != Some("S"), load, k: load * G / p.droop, pair: (i ^ 1 < n).then_some(i ^ 1), r: p.wheel_radius(name.as_deref()), rest: name.is_none(), name: name.clone(), comp: p.droop, spin: 0.0, slip: 0.0, ground: true, surface: Surface::Asphalt, pos: V3::ZERO, n: load * G }
            })
            .collect();
        self.dw = self.wheels.iter().position(|w| w.drive && !w.front).or(self.wheels.iter().position(|w| w.drive)).unwrap_or(0);
        self.gear = 1;
        self.rpm = p.idle;
        (self.shift, self.steer, self.steer_n, self.throttle, self.brake, self.hit, self.slip, self.air, self.lean, self.sleep) = Default::default();
        self.hand = false;
        self.pass = pass;
    }

    /// Поставить на дорогу: s метров вдоль, d от середины, dir вдоль (1) или против (-1).
    pub fn place(&mut self, m: &Map, road: usize, s: f64, d: f64, dir: f64) {
        let a = m.at(road, s, d);
        self.stand(a.x, a.y, a.z, (-a.tz * dir).atan2(a.tx * dir));
    }
    pub fn stand(&mut self, x: f64, y: f64, z: f64, yaw: f64) {
        self.q = Quat::axis(V3::Y, yaw);
        self.p = v3(x, y + self.pass.h + 0.03, z);
        self.v = V3::ZERO;
        self.w = V3::ZERO;
        self.gear = 1;
        self.steer = 0.0;
        self.shift = 0.0;
        for w in &mut self.wheels {
            w.comp = self.pass.droop;
        }
        self.axes();
        self.pull();
    }
    pub fn axes(&mut self) {
        self.f = self.q.rot(V3::X);
        self.u = self.q.rot(V3::Y);
        self.r = self.q.rot(V3::Z);
    }
    /// Груз в прицепе: тяжелее становятся тело и колёса, инерция прежняя.
    pub fn cargo(&mut self, kg: f64) {
        let (m, mut p) = (self.pass.m, (*self.pass).clone());
        p.m = m + kg;
        for w in &mut self.wheels {
            w.load *= p.m / m;
            w.k *= p.m / m;
        }
        self.pass = Arc::new(p);
    }
    /// Точка модели (вперёд, вверх) относительно центра масс.
    pub fn arm(&self, a: [f64; 2]) -> V3 {
        self.f * (a[0] - self.pass.ox) + self.u * (a[1] - self.pass.h) + self.r * -self.pass.oz
    }
    /// Прицеп встаёт за машину.
    pub fn pull(&mut self) {
        let Some(mut t) = self.tow.take() else { return };
        if let (Some(h), Some(b)) = (self.pass.hitch, t.pass.ball) {
            let a = self.arm(h) + self.p;
            t.q = self.q;
            t.axes();
            t.p = a - t.arm(b);
            t.v = self.v;
            t.w = V3::ZERO;
            for w in &mut t.wheels {
                w.comp = t.pass.droop;
            }
            t.hung = Some(0.0);
        }
        self.tow = Some(t);
    }
    pub fn speed(&self) -> f64 {
        self.v.len()
    }

    pub fn update(&mut self, dt: f64, inp: Input, s: Weather, road: &impl Road, col: &Colliders) {
        let p = self.pass.clone();
        let vf = self.v.dot(self.f);
        let sp = vf.abs();
        let reverse = self.auto && inp.brake > 0.05 && inp.throttle < 0.05 && vf < 0.6;
        let (mut gas, mut brk) = (inp.throttle, inp.brake);
        if self.auto {
            if reverse && self.gear != 0 && sp < 0.8 {
                self.gear = 0;
            }
            if self.gear == 0 {
                if inp.throttle > 0.05 && vf > -0.8 {
                    self.gear = 1;
                } else {
                    gas = inp.brake * clamp01((if p.wire || self.tow.is_some() { 3.0 } else { 10.5 } + vf) / 3.0);
                    brk = inp.throttle;
                }
            }
        }
        self.throttle += (gas - self.throttle) * (dt * 9.0).min(1.0);
        self.brake += (brk - self.brake) * (dt * 12.0).min(1.0);
        self.hand = inp.hand;
        // руль: чем быстрее, тем меньше угол, в заносе сам доворачивает
        let mg = grip(self.wheels[0].surface, s) * p.grip;
        let lim = if p.bal { 0.55 } else { 1.0 };
        let max = p.max.min((p.base * 1.12 * mg * G * lim) / (sp * sp).max(1.0) + lerp(0.11, if p.bal { 0.02 } else { 0.06 }, smooth(8.0, 35.0, sp)));
        let rate = lerp(2.6, 1.15, smooth(5.0, 35.0, sp)) * if p.m > 3000.0 { 0.7 } else { 1.0 };
        let b0 = if vf > 4.0 { self.v.dot(self.r).atan2(vf) } else { 0.0 };
        let beta = sign(b0) * clamp(b0.abs() - 0.075, 0.0, 0.45);
        let tgt = clamp(inp.steer * max + beta * 0.8 * smooth(4.0, 9.0, sp), -p.max - 0.02, p.max + 0.02);
        self.steer += clamp(tgt - self.steer, -rate * dt * if sign(tgt) != sign(self.steer) { 1.6 } else { 1.0 }, rate * dt * if tgt.abs() < 0.01 { 1.5 } else { 1.0 });
        self.steer_n = self.steer / max;
        self.hit = 0.0;
        self.slip = 0.0;
        let n = (dt / 0.0085).ceil().max(1.0);
        let h = dt / n;
        let mut tow = self.tow.take();
        if let Some(t) = &mut tow {
            t.hit = 0.0;
            t.slip = 0.0;
        }
        for _ in 0..n as usize {
            self.step(h, s, road, col);
            if let Some(t) = &mut tow {
                t.hung = Some(self.brake);
                t.step(h, s, road, col);
                joint(self, t, h);
            }
        }
        self.gears(dt, vf, tow.as_ref().map(|t| t.pass.m));
        if let Some(t) = &tow {
            self.hit = self.hit.max(t.hit * 0.6);
        }
        self.tow = tow;
        let yaw = self.w.dot(self.u);
        self.lean += (if p.lean { clamp((vf * yaw).atan2(G), -0.75, 0.75) } else { 0.0 } - self.lean) * (dt * 7.0).min(1.0);
        let d = self.v.len() * dt;
        self.km += d / 1000.0;
        self.fuel = (self.fuel - d / 1000.0 * 0.0012).max(0.03);
    }

    /// Прицеп, который стоит сам по себе. wake: его толкнули.
    pub fn rest(&mut self, dt: f64, s: Weather, wake: bool, road: &impl Road, col: &Colliders) {
        self.hung = None;
        self.hit = 0.0;
        if wake {
            self.sleep = 0.0;
        }
        if self.sleep > 1.2 {
            return;
        }
        let n = (dt / 0.0085).ceil().max(1.0);
        for _ in 0..n as usize {
            self.step(dt / n, s, road, col);
        }
        self.sleep = if self.v.len() < 0.06 && self.w.len() < 0.06 { self.sleep + dt } else { 0.0 };
    }

    fn gears(&mut self, dt: f64, vf: f64, tow: Option<f64>) {
        let p = self.pass.clone();
        let (k, r_g, rw) = (p.red / 6650.0, &p.gears, self.wheels[self.dw].r);
        let wr = vf.abs() / rw * r_g[self.gear] * p.fin * 9.549;
        let spin = self.wheels[self.dw].slip * self.throttle * if self.gear < 2 { 1500.0 } else { 500.0 } * k;
        let free = p.idle + self.throttle * 2300.0 * k;
        let mut r = (wr + spin).max(p.idle + if self.air > 0.2 { self.throttle * 4500.0 * k } else { 0.0 });
        if self.gear <= 1 && wr < free {
            r = r.max(lerp(free, wr, clamp01(wr / (2400.0 * k))));
        }
        if self.shift > 0.0 {
            self.shift -= dt;
            r = lerp(r, 1900.0 * k, 0.25);
        }
        self.rpm += (r.min(p.red) - self.rpm) * (dt * if r > self.rpm { 9.0 } else { 6.0 }).min(1.0);
        if self.auto && self.gear > 0 && self.shift <= 0.0 {
            let up = lerp(2350.0, 6150.0, self.throttle.powf(1.5)) * k;
            let dn = lerp(1250.0, 2900.0, self.throttle.powf(1.3)) * k;
            let g = self.gear;
            let need = (p.m + tow.unwrap_or(0.0)) * G * (self.f.y.max(0.0) + 0.03) + p.cd * vf * vf;
            let pull = if g < r_g.len() - 1 { p.nm * curve(&p.curve, wr * r_g[g + 1] / r_g[g] / p.red) * r_g[g + 1] * p.fin * 0.9 / rw } else { 0.0 };
            self.held = (self.held - dt).max(0.0);
            if wr > up && g < r_g.len() - 1 && self.held == 0.0 && (pull > need * 1.12 || self.throttle < 0.25) {
                self.change(1);
            } else if g > 1 && wr < dn && wr * r_g[g - 1] / r_g[g] < up * 0.92 {
                self.change(-1);
            }
        }
    }
    pub fn change(&mut self, d: i32) {
        let g = (self.gear as i32 + d).clamp(i32::from(self.auto), self.pass.gears.len() as i32 - 1) as usize;
        if g != self.gear {
            if g < self.gear {
                self.held = 1.6;
            }
            self.gear = g;
            self.shift = if self.pass.m > 3000.0 { 0.4 } else { 0.24 };
        }
    }

    /// Один подшаг: колёса, силы, движение, удары.
    fn step(&mut self, h: f64, s: Weather, road: &impl Road, col: &Colliders) {
        let pass = self.pass.clone();
        let p = &*pass;
        let (tr, hung, m) = (p.trailer, self.hung.filter(|_| p.trailer), p.m);
        self.axes();
        let (f, u, r) = (self.f, self.u, self.r);
        let mut force = v3(0.0, -m * G, 0.0);
        let mut torque = V3::ZERO;
        let sp = self.v.len();
        force += self.v * (-p.cd * sp);
        let mut drive = 0.0;
        if !tr {
            let eng = if self.shift > 0.0 {
                0.0
            } else if self.rpm > p.red * 0.9925 {
                -0.16 * p.nm
            } else {
                self.throttle * p.nm * curve(&p.curve, self.rpm / p.red) - (1.0 - self.throttle) * (self.rpm / p.red) * 0.25 * p.nm * if self.gear == 0 { 0.3 } else { 1.0 } * if sp > 0.6 { 1.0 } else { 0.0 }
            };
            drive = (eng * p.gears[self.gear] * p.fin * 0.90) / self.wheels[self.dw].r * if self.gear == 0 { -1.0 } else { 1.0 } / p.nd;
        }
        let mut up = 0;
        let comps: Vec<f64> = self.wheels.iter().map(|w| w.comp).collect();
        for i in 0..self.wheels.len() {
            let mut w = self.wheels[i].clone();
            let me = w.load;
            if w.rest && hung.is_some() {
                w.comp = 0.0;
                w.ground = false;
                w.n = 0.0;
                self.wheels[i] = w;
                continue;
            }
            let mut c = V3::ZERO + f * w.x + r * w.z + u * (-p.h - p.droop);
            let at = self.p + c;
            let o = road.drive(at.x, at.z);
            let gh = o.h;
            w.surface = o.surface;
            let e = 0.35;
            let hx = road.drive(at.x + e, at.z).h;
            let hz = road.drive(at.x, at.z + e).h;
            let n = v3(gh - hx, e, gh - hz).norm();
            let comp = (gh - at.y) * n.y;
            w.comp = comp;
            w.pos = v3(at.x, gh.max(at.y), at.z);
            if comp <= 0.0 {
                w.ground = false;
                w.n = 0.0;
                w.slip *= 0.9;
                self.wheels[i] = w;
                continue;
            }
            w.ground = true;
            up += 1;
            let vc = self.w.cross(c) + self.v;
            let rate = -vc.dot(n);
            let arb = match w.pair {
                Some(q) if !w.rest => 0.424 * w.k * (comp - comps[q].max(0.0)),
                _ => 0.0,
            };
            let lim2 = p.droop + 0.116;
            let mut load = w.k * comp + 0.1 * w.k * rate + arb;
            if comp > lim2 {
                load += (comp - lim2) * w.k * 7.9 + rate.max(0.0) * w.k * 0.27;
            }
            let load = clamp(load, 0.0, me * 105.0);
            w.n = load;
            let a = if w.front { self.steer * (1.0 + if w.z * self.steer < 0.0 { -0.06 } else { 0.06 }) } else { 0.0 };
            let fw = f * a.cos() + r * a.sin();
            let fw = (fw + n * -fw.dot(n)).norm();
            let sd = fw.cross(n);
            let (vl, vs) = (vc.dot(fw), vc.dot(sd));
            let cap = grip(o.surface, s) * p.grip * if w.front { 1.0 } else { 1.05 } * load;
            let mut fl = if w.drive { drive } else { 0.0 };
            let roll = tyre(o.surface).1 * load;
            let stay = tr && hung.is_none();
            let mut bf = if tr { hung.map_or(14.0, |b| b * 3.0) * me } else { self.brake * if w.front { 16.0 } else { 8.75 } * me } + roll;
            let lock = !tr && !w.front && self.hand;
            if lock {
                bf += 22.0 * me;
            }
            if !tr && self.throttle < 0.02 && self.brake < 0.02 && vl.abs() < 0.5 {
                bf += 3.75 * me;
            }
            fl += -sign(vl) * bf.min(vl.abs() * me / h * 0.45);
            let ang = vs.atan2(vl.abs() + 0.6);
            let b = if o.surface == Surface::Asphalt { 9.5 } else { 6.5 };
            let mut fs = -cap * (1.42 * (b * ang).atan()).sin();
            let lim = vs.abs() * me / h * 0.42;
            fs = clamp(fs, -lim, lim);
            // шина держит в обе стороны вместе не больше предела
            let want = fl.abs();
            let mut slip = 0.0;
            let abs = if self.brake > 0.05 && !lock { 0.94 } else { 1.0 };
            if want > cap * abs {
                slip = clamp01((want - cap * abs) / (cap + 2.0 * me) * if w.front && !w.drive { 0.35 } else { 1.0 });
                fl = sign(fl) * cap * if lock { 0.80 } else { abs * lerp(1.0, 0.86, slip) };
            }
            let q = fl / (cap + 1.0);
            fs *= (if lock { 0.10f64 } else { 0.16 }).max(1.0 - q * q).sqrt();
            if lock {
                fs *= 0.55;
            }
            let drift = smooth(0.13, 0.42, ang.abs()) * smooth(2.5, 8.0, sp);
            w.slip = lerp(w.slip, (slip * smooth(0.1, 3.0, sp + self.throttle * 4.0)).max(drift).max(if lock && sp > 2.0 { 0.9 } else { 0.0 }), 0.25);
            if !stay {
                self.slip = self.slip.max(w.slip);
            }
            let t1 = V3::ZERO + n * load + fw * fl + sd * fs;
            force += t1;
            if p.wire && !p.bal {
                torque += u * (-w.z * fl);
            }
            // сила приложена чуть выше земли: кузов кренится, но не опрокидывается
            c.y += (gh - at.y).max(0.0);
            c += u * (0.16 + (p.h - 0.55).max(0.0) * 0.7);
            torque += c.cross(t1);
            w.spin += (if lock { 0.0 } else { vl / w.r + if w.drive { sign(drive) * slip * 26.0 } else { 0.0 } }) * h;
            self.wheels[i] = w;
        }
        if up > 0 {
            self.air = 0.0;
            let (wy, k) = (self.w.dot(u), self.inertia.y / 2750.0);
            if tr {
                torque += u * (-wy * 500.0 * k);
            } else {
                torque += u * (-wy * 900.0 * k - (wy - self.v.dot(f) * self.steer.tan() / p.base) * 1500.0 * k * smooth(3.0, 12.0, sp));
            }
            if p.bal {
                torque += f * (r.y * m * 34.0 - self.w.dot(f) * m * 4.2);
            }
        } else {
            self.air += h;
        }
        self.v += force * (h / m);
        let i = self.inertia;
        let l = v3(torque.dot(f) / i.x, torque.dot(u) / i.y, torque.dot(r) / i.z);
        self.w = (self.w + f * (l.x * h) + u * (l.y * h) + r * (l.z * h)) * (1.0 - 0.12 * h);
        if self.w.len() > 7.0 {
            self.w = self.w.norm() * 7.0;
        }
        self.p += self.v * h;
        let wl = self.w.len();
        if wl > 1e-6 {
            self.q = Quat::axis(self.w * (1.0 / wl), wl * h).times(self.q).norm();
        }
        // крыша и пороги не уходят в землю
        for b in &p.body {
            let a = V3::ZERO + f * b[0] + u * (b[1] - p.h) + r * b[2];
            let g = road.drive(self.p.x + a.x, self.p.z + a.z).h - (self.p.y + a.y);
            if g > 0.0 {
                self.p.y += g * 0.5;
                let vy = (self.w.cross(a) + self.v).y;
                if vy < 0.0 {
                    self.push(a, V3::Y, -vy * 1.1, 0.35);
                }
            }
        }
        self.collide(col);
    }

    /// Удар в точке a вдоль n: изменение скорости j, трение k.
    fn push(&mut self, a: V3, n: V3, j: f64, k: f64) {
        let m = self.pass.m;
        let vt = self.w.cross(a) + self.v;
        let rn = a.cross(n);
        let inv = 1.0 / m + rn.y * rn.y / self.inertia.y + (rn.x * rn.x + rn.z * rn.z) / self.im;
        let j = j / inv;
        self.v += n * (j / m);
        self.w += rn * (j / self.im * 0.9);
        let vt = vt + n * -vt.dot(n);
        let tl = vt.len();
        if tl > 0.1 {
            let f = (k * j / m).min(tl * 0.5);
            self.v += vt * (-f / tl);
        }
    }
    fn impulse(&mut self, a: V3, j: V3) {
        let l = a.cross(j);
        let (f, u, r, i) = (self.f, self.u, self.r, self.inertia);
        self.v += j * (1.0 / self.pass.m);
        self.w = self.w + f * (l.dot(f) / i.x) + u * (l.dot(u) / i.y) + r * (l.dot(r) / i.z);
    }
    fn soft(&self, a: V3, n: V3) -> f64 {
        let l = a.cross(n);
        let sq = |x: f64| x * x;
        1.0 / self.pass.m + sq(l.dot(self.f)) / self.inertia.x + sq(l.dot(self.u)) / self.inertia.y + sq(l.dot(self.r)) / self.inertia.z
    }

    fn collide(&mut self, col: &Colliders) {
        let pass = self.pass.clone();
        let big = pass.radius;
        for x in &pass.circles {
            let a = self.f * *x + self.r * pass.cz;
            let (px, pz) = (self.p.x + a.x, self.p.z + a.z);
            for o in col.at(px, pz) {
                let (nx, nz, pen, y, k) = match o {
                    Solid::Post { x, z, r, y } => {
                        let (dx, dz) = (px - x, pz - z);
                        let d = some(dx.hypot(dz));
                        (dx / d, dz / d, r + big - d, y, 0.4)
                    }
                    Solid::Line { a, b, rail } => {
                        let (vx, vz) = (b[0] - a[0], b[1] - a[1]);
                        let t = clamp01(((px - a[0]) * vx + (pz - a[1]) * vz) / (vx * vx + vz * vz));
                        let (dx, dz) = (px - a[0] - vx * t, pz - a[1] - vz * t);
                        let d = some(dx.hypot(dz));
                        (dx / d, dz / d, big + 0.06 - d, None, if rail.is_some() { 0.16 } else { 0.4 })
                    }
                };
                if pen <= 0.0 || y.is_some_and(|y| (y - self.p.y).abs() > 3.0) {
                    continue;
                }
                let n = v3(nx, 0.0, nz);
                self.p += n * (pen * 0.6);
                let arm = a + n * -big;
                let vn = (self.w.cross(arm) + self.v).dot(n);
                if vn < 0.0 {
                    self.push(arm, n, -vn * 1.18, k);
                    self.hit = self.hit.max(clamp01(-vn / 11.0));
                    self.hit_at = v3(self.p.x + arm.x, self.p.y, self.p.z + arm.z);
                }
            }
        }
    }
}

fn some(d: f64) -> f64 {
    if d == 0.0 { 1e-4 } else { d }
}

/// Шар прицепа: у обоих тел одна общая точка. Скорости уравниваются каждый подшаг, зазор закрывается мягко.
fn joint(a: &mut Car, b: &mut Car, h: f64) {
    let (Some(hitch), Some(ball)) = (a.pass.hitch, b.pass.ball) else { return };
    a.axes();
    b.axes();
    let (ra, rb) = (a.arm(hitch), b.arm(ball));
    let e = b.p + rb - a.p - ra;
    let el = e.len();
    let cl = (0.22 / h).min(4.0 / el.max(0.01));
    for _ in 0..4 {
        for n in [V3::X, V3::Y, V3::Z] {
            let v = b.w.cross(rb) + b.v;
            let va = a.w.cross(ra) + a.v;
            let j = -(v.dot(n) - va.dot(n) + e.dot(n) * cl) / (a.soft(ra, n) + b.soft(rb, n));
            b.impulse(rb, n * j);
            a.impulse(ra, n * -j);
        }
    }
    // дышло упирается в бампер: складывание не больше 70 градусов
    let c = a.f.x * b.f.x + a.f.z * b.f.z;
    let s = sign(a.f.z * b.f.x - a.f.x * b.f.z);
    if c < 0.34 {
        let (d, want) = (b.w.y - a.w.y, -s * (0.34 - c) * 5.0);
        if d * s > want * s {
            let k = (d - want) / (1.0 / a.inertia.y + 1.0 / b.inertia.y);
            b.w.y -= k / b.inertia.y;
            a.w.y += k / a.inertia.y;
        }
    }
    a.ball_gap = el;
}

/// Тело, которое нельзя сдвинуть: машина трафика.
pub struct Mover<'a> {
    pub pass: &'a Passport,
    pub p: V3,
    pub f: V3,
    pub v: V3,
}

/// Машина касается машины трафика. Возвращает силу удара 0..1.
pub fn touch_fixed(a: &mut Car, b: &Mover, bounce: f64) -> f64 {
    let pa = a.pass.clone();
    let reach = pa.length + b.pass.length;
    if (a.p.x - b.p.x).abs() > reach || (a.p.z - b.p.z).abs() > reach || (a.p.y - b.p.y).abs() > 2.6 {
        return 0.0;
    }
    let mut hit = 0.0f64;
    let (rx, rz, arx, arz) = (-b.f.z, b.f.x, -a.f.z, a.f.x);
    for x in &pa.circles {
        for y in &b.pass.circles {
            let (ax, az) = (a.p.x + a.f.x * x + arx * pa.cz, a.p.z + a.f.z * x + arz * pa.cz);
            let (bx, bz) = (b.p.x + b.f.x * y + rx * b.pass.cz, b.p.z + b.f.z * y + rz * b.pass.cz);
            let (dx, dz) = (ax - bx, az - bz);
            let d = dx.hypot(dz).max(1e-3);
            let pen = pa.radius + b.pass.radius - 0.06 - d;
            if pen <= 0.0 {
                continue;
            }
            let n = v3(dx / d, 0.0, dz / d);
            let ra = v3(ax - a.p.x - n.x * pa.radius, 0.0, az - a.p.z - n.z * pa.radius);
            let vr = (a.v.x - b.v.x) * n.x + (a.v.z - b.v.z) * n.z;
            a.p += n * (pen * 0.6);
            if vr < 0.0 {
                a.push(ra, n, -vr * bounce, 0.3);
                hit = hit.max(clamp01(-vr / 12.0));
                a.hit_at = v3((ax + bx) / 2.0, a.p.y, (az + bz) / 2.0);
            }
        }
    }
    if hit > 0.02 {
        a.hit = a.hit.max(hit);
    }
    hit
}

/// Два свободных тела: машина и отдельно стоящий прицеп.
pub fn touch(a: &mut Car, b: &mut Car, bounce: f64) -> f64 {
    let (pa, pb) = (a.pass.clone(), b.pass.clone());
    let reach = pa.length + pb.length;
    if (a.p.x - b.p.x).abs() > reach || (a.p.z - b.p.z).abs() > reach || (a.p.y - b.p.y).abs() > 2.6 {
        return 0.0;
    }
    let mut hit = 0.0f64;
    let (rx, rz, arx, arz) = (-b.f.z, b.f.x, -a.f.z, a.f.x);
    for x in &pa.circles {
        for y in &pb.circles {
            let (ax, az) = (a.p.x + a.f.x * x + arx * pa.cz, a.p.z + a.f.z * x + arz * pa.cz);
            let (bx, bz) = (b.p.x + b.f.x * y + rx * pb.cz, b.p.z + b.f.z * y + rz * pb.cz);
            let (dx, dz) = (ax - bx, az - bz);
            let d = dx.hypot(dz).max(1e-3);
            let pen = pa.radius + pb.radius - 0.06 - d;
            if pen <= 0.0 {
                continue;
            }
            let n = v3(dx / d, 0.0, dz / d);
            let ra = v3(ax - a.p.x - n.x * pa.radius, 0.0, az - a.p.z - n.z * pa.radius);
            let vr = (a.v.x - b.v.x) * n.x + (a.v.z - b.v.z) * n.z;
            let k = pb.m / (pa.m + pb.m);
            a.p += n * (pen * 0.6 * k);
            b.p += n * (-pen * 0.6 * (1.0 - k));
            b.sleep = 0.0;
            if vr < 0.0 {
                let rb = v3(bx - b.p.x + n.x * pb.radius, 0.0, bz - b.p.z + n.z * pb.radius);
                let j = -vr * (1.0 + bounce * 0.2) / (a.soft(ra, n) + b.soft(rb, n));
                a.impulse(ra, n * j);
                b.impulse(rb, n * -j);
                hit = hit.max(clamp01(-vr / 12.0));
                a.hit_at = v3((ax + bx) / 2.0, a.p.y, (az + bz) / 2.0);
            }
        }
    }
    if hit > 0.02 {
        a.hit = a.hit.max(hit);
    }
    hit
}
