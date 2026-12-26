//! Всё на колёсах, кроме игрока: стоящие машины, прицепы и трафик. Перенос класса `Fleet` из `game/src/fleet.js`.
//! Движение самих машин трафика в `fleet_traffic.rs`.
use crate::{
    data::Layout,
    fleet_traffic::{Block, Traffic},
    kit::{Rand, clamp, clamp01, lerp},
    land::water_at,
    map::Map,
    sky::Env,
    vec::{Quat, V3, v3},
    vehicle::{Car, Colliders, Passport, Solid, Weather, touch},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, f64::consts::PI, fs, io, path::Path, sync::Arc};

/// Порядок машин в `models.json`: от него зависит, что вынется из мешка трафика.
pub const ORDER: [&str; 19] = ["bmw-e34-touring", "vaz-2107", "niva", "uaz469", "volga", "vaz2109", "mosk2141", "oka", "mark2", "buhanka", "gazelle", "paz3205", "zil130", "ural4320", "kamaz5410", "mtz82", "uralmoto", "izh", "mmz81021"];
pub const TRAILER: &str = "mmz81021";
/// Цвета гаража, кроме своего: белый, серебро, графит, чёрный, синий, вишня, красный, зелёный, песок, жёлтый.
pub const COLORS: [u32; 10] = [0xd6d5d0, 0xa0a4a8, 0x45484c, 0x18191c, 0x1c429a, 0x6d1422, 0xa81a12, 0x25523a, 0xb99a68, 0xd89c20];
/// Прицепы карты: номер записи в списке стоянок игры, место, радиус поиска, что в кузове.
const TRAILERS: [(usize, &str, f64, usize); 5] = [(14, "Выпас и ферма", 40.0, 3), (17, "Пилорама", 40.0, 3), (22, "Турбаза", 34.0, 2), (35, "Стоянка у озера", 34.0, 1), (42, "дом", 5.0, 0)];
/// Дрова.
const WOOD: usize = 3;

/// Паспорта по имени модели.
pub type Passports = HashMap<String, Arc<Passport>>;

/// Пыль и грязь машины, 0..1. Одни вымыты, большинство в пыли, с просёлков приезжают грязные; в дождь пыли меньше, грязи больше.
pub fn stage(p: &Passport, rank: f64, wet: f64, r: &mut Rand) -> [f64; 2] {
    let rough = if ["uaz", "ural", "buhanka", "mtz", "zil", "kamaz", "niva", "izh"].iter().any(|k| p.id.contains(k)) { 1.0 } else { 0.0 };
    let (a, b, c) = (r.next(), r.next(), r.next());
    if c < 0.16 - rough * 0.08 {
        return [0.04 * a, 0.0];
    }
    let dust = clamp01(a.powf(if rough > 0.0 { 0.9 } else { 1.6 }) * 0.8 + rank * 0.10 + rough * 0.06) * (1.0 - 0.7 * wet);
    let mud = clamp01((b.powf(2.4) * 0.75 + if b > 0.4 { rank * 0.09 + rough * 0.08 } else { 0.0 }) * (0.55 + 0.75 * wet));
    [dust, mud]
}

/// Запись о стоящей машине из `world.json`.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Stand {
    pub id: String,
    pub x: f64,
    pub z: f64,
    pub yaw: f64,
    pub paint: Option<u32>,
    #[serde(default)]
    pub opt: Option<Vec<usize>>,
}
#[derive(Deserialize, Clone, Debug)]
struct Spot {
    #[serde(default)]
    name: String,
    x: Option<f64>,
    z: Option<f64>,
    d: Option<f64>,
    a: Option<Gate>,
}
/// Точка дороги напротив дома.
#[derive(Deserialize, Clone, Copy, Debug)]
struct Gate {
    x: f64,
    z: f64,
    tx: f64,
    tz: f64,
}
/// Что стоит на карте.
#[derive(Deserialize, Clone, Debug)]
pub struct Stands {
    pub cars: Vec<Stand>,
    places: Vec<Spot>,
}
impl Stands {
    pub fn load(assets: &Path) -> io::Result<Stands> {
        Stands::read(&serde_json::from_slice(&fs::read(assets.join("world/world.json"))?)?)
    }
    /// Из уже прочитанного `world.json`.
    pub fn read(about: &serde_json::Value) -> io::Result<Stands> {
        Ok(Stands::deserialize(about)?)
    }
}

/// Машина ровно на земле, колёса её касаются.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub p: V3,
    pub q: Quat,
    pub f: V3,
    pub r: V3,
    pub up: V3,
    pub twist: f64,
    pub tilt: f64,
}

pub fn level(map: &Map, p: &Passport, x: f64, z: f64, yaw: f64) -> Level {
    let (f, r) = ([yaw.cos(), -yaw.sin()], [yaw.sin(), yaw.cos()]);
    let g = |a: f64, b: f64| {
        let (x, z) = (x + f[0] * a + r[0] * b, z + f[1] * a + r[1] * b);
        v3(x, map.drive(x, z).h, z)
    };
    let a = p.contacts.iter().filter(|c| c.2 != 0.0).map(|c| c.0 - p.ox).reduce(f64::max).unwrap_or(1.4);
    let b = p.contacts.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) - p.ox;
    let w = (p.width * 0.4).max(0.35);
    let q = [g(a, -w), g(a, w), g(b, -w), g(b, w)];
    let (front, back) = ((q[0] + q[1]) * 0.5, (q[2] + q[3]) * 0.5);
    let ff = (front - back).norm();
    let up = ((q[1] + q[3] - q[0] - q[2]) * 0.5).norm().cross(ff).norm();
    let rr = ff.cross(up);
    let y = lerp(back.y, front.y, -b / (a - b));
    Level { p: v3(x, y, z), q: Quat::basis(ff, up, rr), f: ff, r: rr, up, twist: (q[0].y + q[3].y - q[1].y - q[2].y).abs(), tilt: 1.0 - up.y }
}

/// Круги столкновений стоящей машины.
fn rings<'a>(p: &'a Passport, at: &'a Level) -> impl Iterator<Item = Solid> + 'a {
    p.circles.iter().map(|c| Solid::Post { x: at.p.x + at.f.x * c + at.r.x * p.cz, z: at.p.z + at.f.z * c + at.r.z * p.cz, r: p.radius, y: Some(at.p.y + 0.6) })
}

/// Стоящая машина.
#[derive(Clone, Debug)]
pub struct Parked {
    /// Не повторяется: по нему находится картинка.
    pub key: u32,
    pub pass: Arc<Passport>,
    pub yaw: f64,
    pub paint: Option<u32>,
    pub opt: Option<usize>,
    pub at: Level,
    pub dirt: [f64; 2],
    rings: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Trailer {
    pub key: u32,
    pub opt: usize,
    pub dirt: [f64; 2],
    /// Пусто, пока прицеп едет за машиной игрока: тогда он лежит в `car.tow`.
    pub body: Option<Box<Car>>,
}

/// Чем отличается машина игрока, кроме физики.
#[derive(Clone, Debug, Default)]
pub struct Ride {
    pub id: String,
    pub paint: Option<u32>,
    pub opt: Option<usize>,
    pub dirt: [f64; 2],
}

#[derive(Clone)]
pub struct Fleet {
    pub pass: Passports,
    pub parked: Vec<Parked>,
    pub trailers: Vec<Trailer>,
    pub traffic: Vec<Traffic>,
    /// Сколько машин в трафике.
    pub want: usize,
    pub dice: Rand,
    pub(crate) bags: [Vec<&'static str>; 3],
    blocks: Vec<Block>,
    look: f64,
    pub(crate) started: bool,
    keys: u32,
    /// Кому не нашлось места.
    pub log: Vec<String>,
}

impl Fleet {
    pub fn new(pass: Passports, want: usize, dice: Rand) -> Fleet {
        Fleet { pass, parked: Vec::new(), trailers: Vec::new(), traffic: Vec::new(), want, dice, bags: Default::default(), blocks: Vec::new(), look: 0.0, started: false, keys: 0, log: Vec::new() }
    }
    /// Трафик заново, как после «начать заново».
    pub fn restart(&mut self) {
        self.traffic.clear();
        self.bags = Default::default();
        self.blocks.clear();
        self.look = 0.0;
        self.started = false;
    }
    fn key(&mut self) -> u32 {
        self.keys += 1;
        self.keys
    }

    /* ---------- стоящие машины ---------- */

    #[allow(clippy::too_many_arguments)]
    pub fn park(&mut self, map: &Map, col: &mut Colliders, id: &str, x: f64, z: f64, yaw: f64, paint: Option<u32>, opt: Option<usize>) -> Option<&mut Parked> {
        let pass = self.pass.get(id)?.clone();
        let at = level(map, &pass, x, z, yaw);
        let round = |v: f64| (v + 0.5).floor() as i64;
        let dirt = stage(&pass, 1.0, 0.0, &mut Rand::new(format!("dirt{id}{}/{}", round(x), round(z))));
        let rings = rings(&pass, &at).map(|o| col.add(o)).collect();
        let key = self.key();
        self.parked.push(Parked { key, pass, yaw, paint, opt, at, dirt, rings });
        self.parked.last_mut()
    }
    /// Переставить стоящую машину в редакторе карты.
    pub fn shift(&mut self, map: &Map, col: &mut Colliders, i: usize, x: f64, z: f64, yaw: f64) {
        let o = &mut self.parked[i];
        (o.yaw, o.at) = (yaw, level(map, &o.pass, x, z, yaw));
        o.rings.iter().zip(rings(&o.pass, &o.at)).for_each(|(id, r)| col.set(*id, Some(r)));
    }
    /// Убрать стоящую машину: теперь на ней едут.
    pub fn lift(&mut self, col: &mut Colliders, i: usize) -> Parked {
        let o = self.parked.remove(i);
        o.rings.iter().for_each(|r| col.cut(*r));
        o
    }
    /// Стоящая машина рядом с игроком.
    pub fn beside(&self, car: &Car) -> Option<usize> {
        let (mut best, mut bd) = (None, 1e9);
        for (i, o) in self.parked.iter().enumerate() {
            let d = (o.at.p.x - car.p.x).hypot(o.at.p.z - car.p.z) - (o.pass.length + car.pass.length) * 0.42;
            if d < 3.4 && d < bd {
                (best, bd) = (Some(i), d);
            }
        }
        best
    }
    /// Пересесть в стоящую машину: своя остаётся на том же месте. Возвращает номер оставленной.
    pub fn swap(&mut self, map: &Map, col: &mut Colliders, car: &mut Car, ride: &mut Ride, i: usize) -> Option<usize> {
        let (x, z, yaw) = (car.p.x, car.p.z, (-car.f.z).atan2(car.f.x));
        self.unhitch(car);
        let o = self.lift(col, i);
        let old = std::mem::replace(ride, Ride { id: o.pass.id.clone(), paint: o.paint, opt: o.opt, dirt: o.dirt });
        let left = self.park(map, col, &old.id, x, z, yaw, old.paint, old.opt).map(|l| l.dirt = old.dirt).is_some();
        car.setup(o.pass);
        car.stand(o.at.p.x, o.at.p.y, o.at.p.z, o.yaw);
        car.q = o.at.q;
        car.axes();
        left.then(|| self.parked.len() - 1)
    }

    /* ---------- прицепы ---------- */

    pub fn add_trailer(&mut self, map: &Map, x: f64, z: f64, yaw: f64, opt: usize) -> Option<usize> {
        let mut b = Car::new(self.pass.get(TRAILER)?.clone());
        b.stand(x, map.drive(x, z).h, z, yaw);
        if opt == WOOD {
            b.cargo(260.0);
        }
        let dirt = stage(&b.pass, 1.0, 0.0, &mut self.dice);
        let key = self.key();
        self.trailers.push(Trailer { key, opt, dirt, body: Some(Box::new(b)) });
        Some(self.trailers.len() - 1)
    }
    /// Прицеп, чьё дышло рядом с шаром машины.
    pub fn reach(&mut self, car: &Car) -> Option<usize> {
        let hitch = car.pass.hitch.filter(|_| car.tow.is_none())?;
        let a = car.arm(hitch) + car.p;
        let (mut best, mut bd) = (None, 1.5);
        for (i, o) in self.trailers.iter_mut().enumerate() {
            let Some(b) = &mut o.body else { continue };
            b.axes();
            let d = (b.arm(b.pass.ball.unwrap_or_default()) + b.p).dist(a);
            if d < bd {
                (best, bd) = (Some(i), d);
            }
        }
        best
    }
    pub fn hitch(&mut self, car: &mut Car, i: usize) {
        if car.tow.is_none() {
            car.tow = self.trailers[i].body.take();
            if let Some(t) = &mut car.tow {
                t.sleep = 0.0;
            }
        }
    }
    /// Отцепить: прицеп остаётся на месте.
    pub fn unhitch(&mut self, car: &mut Car) -> Option<usize> {
        let mut t = car.tow.take()?;
        t.sleep = 0.0;
        let i = self.trailers.iter().position(|o| o.body.is_none())?;
        self.trailers[i].body = Some(t);
        Some(i)
    }
    /// Убрать прицеп, который едет за машиной.
    pub fn drop_towed(&mut self, car: &mut Car) {
        if car.tow.take().is_some() {
            self.trailers.retain(|t| t.body.is_some());
        }
    }
    /// Какой прицеп сейчас за машиной.
    pub fn towed(&self) -> Option<&Trailer> {
        self.trailers.iter().find(|t| t.body.is_none())
    }

    /* ---------- расстановка ---------- */

    /// Прицепы ищут себе место, машины встают по списку владельца.
    pub fn settle(&mut self, map: &Map, col: &mut Colliders, stands: &Stands, layout: &Layout) {
        let homes: Vec<(Gate, f64)> = stands.places.iter().filter_map(|p| Some((p.a?, p.d.unwrap_or(0.0)))).collect();
        let Some(pass) = self.pass.get(TRAILER).cloned() else { return };
        let mut taken = Vec::new();
        for (n, name, radius, opt) in TRAILERS {
            let (x, z, lim) = if name == "дом" {
                let (a, d) = homes[radius as usize % homes.len()];
                let s = if d < 0.0 { -1.0 } else { 1.0 };
                (a.x - a.tz * 9.0 * s, a.z + a.tx * 9.0 * s, 40.0)
            } else {
                match stands.places.iter().find(|p| p.name.contains(name)) {
                    Some(Spot { x: Some(x), z: Some(z), .. }) => (*x, *z, radius),
                    _ => {
                        self.log.push(format!("нет места {name}"));
                        continue;
                    }
                }
            };
            let room = Room::new(map, col, layout, &pass, x, z, lim * 2.0);
            match room.find(x, z, lim, &taken, n).or_else(|| room.find(x, z, lim * 2.0, &taken, n + 100)) {
                Some([x, z, yaw]) => {
                    taken.push([x, z, pass.length]);
                    self.add_trailer(map, x, z, yaw, opt);
                }
                None => self.log.push(format!("не нашлось места прицепу: {name}")),
            }
        }
        for c in &stands.cars {
            let opt = c.opt.as_ref().and_then(|o| o.first().copied());
            if self.park(map, col, &c.id, c.x, c.z, c.yaw, c.paint, opt).is_none() {
                self.log.push(format!("нет такой машины: {}", c.id));
            }
        }
    }

    /* ---------- каждый шаг ---------- */

    /// live: игра идёт. В полёте трафик живёт, но прицепы никто не толкает.
    pub fn update(&mut self, dt: f64, s: &Env, car: &mut Car, map: &Map, col: &Colliders, live: bool) {
        while self.traffic.len() < self.want {
            self.traffic.push(Traffic::new(self.pass["vaz-2107"].clone()));
        }
        self.look -= dt;
        if self.look < 0.0 {
            self.look = 0.7;
            let stood = self.parked.iter().map(|o| (o.at.p, &o.pass));
            let left = self.trailers.iter().filter_map(|o| o.body.as_ref().map(|b| (b.p, &b.pass)));
            self.blocks = stood.chain(left).filter_map(|(p, pass)| map.road(p.x, p.z, None, None).filter(|r| r.e < 0.4).map(|r| Block { road: r.road, s: r.s, d: r.d, width: pass.width, length: pass.length })).collect();
        }
        let mut spawned = false;
        for i in 0..self.traffic.len() {
            let t = &mut self.traffic[i];
            t.retry -= dt;
            let d = if t.live { (t.p.x - car.p.x).hypot(t.p.z - car.p.z) } else { 1e9 };
            if (!t.live || d > 640.0 || (t.end > 6.0 && d > 180.0)) && t.retry < 0.0 && !spawned {
                self.traffic[i].retry = self.dice.f(1.0, 3.0);
                self.spawn(i, car, map, s.wet, !self.started);
                spawned = self.started;
            }
            if !self.traffic[i].live {
                continue;
            }
            // остальные видны такими, какие они уже есть: первые сдвинулись, последние ещё нет
            let (before, rest) = self.traffic.split_at_mut(i);
            let Some((t, after)) = rest.split_first_mut() else { continue };
            t.update(dt, s, car, || before.iter().chain(after.iter()), &self.blocks, map);
            let k = if map.roads[t.road].kind.rank > 1 { (t.v / 9.0).min(1.0) * dt } else { 0.0 };
            t.dirt[0] = clamp01(t.dirt[0] + k * (1.0 - s.wet) * 0.010 * (1.0 - t.dirt[0]) - s.rain * dt * 0.02);
            t.dirt[1] = clamp01(t.dirt[1] + k * s.wet * 0.014 * (1.0 - t.dirt[1]));
        }
        self.started = true;
        let tyres = Weather { wet: s.wet, snow: s.snow_cover };
        for b in self.trailers.iter_mut().filter_map(|o| o.body.as_mut()) {
            let d = (b.p.x - car.p.x).hypot(b.p.z - car.p.z);
            if d < 160.0 || b.sleep < 1.0 {
                b.rest(dt, tyres, false, map, col);
                if live && d < 14.0 {
                    touch(car, b, 0.85);
                    if let Some(t) = &mut car.tow {
                        touch(t, b, 0.85);
                    }
                }
            }
        }
    }

    /// Ближайшая к точке машина трафика. Прежняя остаётся, пока новая не станет заметно ближе; `held` у света и у звука своя.
    pub fn near(&self, p: V3, held: &mut Option<(usize, u32)>) -> Option<usize> {
        let (mut best, mut bd, mut old) = (None, 1e12, None);
        for (i, t) in self.traffic.iter().enumerate().filter(|(_, t)| t.live) {
            let e = t.p - p;
            let d = e.dot(e);
            if d < bd {
                (best, bd) = (Some(i), d);
            }
            if *held == Some((i, t.key)) {
                old = Some((i, d));
            }
        }
        match old {
            Some((i, d)) if d < bd * 2.2 => Some(i),
            _ => {
                *held = best.map(|i| (i, self.traffic[i].key));
                best
            }
        }
    }
}

/// Поиск места прицепу: что уже занято рядом.
struct Room<'a> {
    map: &'a Map,
    col: &'a Colliders,
    pass: &'a Passport,
    /// (x, z, радиус) деревьев, домов и крупных предметов
    things: Vec<[f64; 3]>,
}

impl<'a> Room<'a> {
    fn new(map: &'a Map, col: &'a Colliders, layout: &Layout, pass: &'a Passport, x: f64, z: f64, reach: f64) -> Room<'a> {
        let mut things = Vec::new();
        for k in &layout.kinds {
            let r = match k.cls.as_str() {
                "tree" => 0.75,
                "big" => 4.6,
                "prop" => 0.9,
                _ => continue,
            };
            things.extend(layout.places(k).map(|p| [p.pos[0] as f64, p.pos[2] as f64, r]).filter(|p| (p[0] - x).hypot(p[1] - z) < reach + 16.0));
        }
        Room { map, col, pass, things }
    }

    fn free(&self, x: f64, z: f64, yaw: f64, taken: &[[f64; 3]]) -> bool {
        let (p, f) = (self.pass, [yaw.cos(), -yaw.sin()]);
        let (hl, hw) = (p.length / 2.0 + 0.3, p.width / 2.0 + 0.25);
        for [a, b] in [[hl, hw], [hl, -hw], [-hl, hw], [-hl, -hw], [0.0, hw], [0.0, -hw]] {
            let (x, z) = (x + f[0] * a - f[1] * b, z + f[1] * a + f[0] * b);
            if self.map.clear(x, z, None) < 0.35 || water_at(x, z) > self.map.ground(x, z) - 0.4 {
                return false;
            }
        }
        let mut a = -hl;
        while a <= hl + 0.01 {
            let (x, z) = (x + f[0] * a, z + f[1] * a);
            if self.col.at(x, z).any(|o| o.gap(x, z) < hw + 0.35) || self.things.iter().any(|t| (x - t[0]).hypot(z - t[1]) < t[2] + hw) {
                return false;
            }
            a += (hl / 3.0).max(0.6);
        }
        if taken.iter().any(|t| (t[0] - x).hypot(t[1] - z) < (t[2] + p.length) / 2.0 + 1.0) {
            return false;
        }
        let l = level(self.map, p, x, z, yaw);
        l.tilt < 0.012 && l.twist < 0.35
    }

    /// Кольца вокруг места, машина вдоль дороги, поперёк или наискосок.
    fn find(&self, x: f64, z: f64, radius: f64, taken: &[[f64; 3]], seed: usize) -> Option<[f64; 3]> {
        let mut r = Rand::new(format!("park{seed}"));
        let mut d = 5.0f64;
        while d <= radius {
            let (k, a0) = (((d * 1.3 + 0.5).floor()).max(8.0) as usize, r.f(0.0, 6.28));
            for i in 0..k {
                let a = a0 + (i as f64 / k as f64) * PI * 2.0;
                let (x, z) = (x + a.cos() * d, z + a.sin() * d);
                let (road, s) = self.map.nearest(x, z);
                let t = self.map.at(road, s, 0.0);
                if (x - t.x).hypot(z - t.z) > 30.0 {
                    continue;
                }
                let along = (-t.tz).atan2(t.tx);
                let (one, two) = (r.next(), r.next());
                for yaw in [along + if one < 0.5 { 0.0 } else { PI }, along + PI / 2.0 * if two < 0.5 { 1.0 } else { -1.0 }, along + 0.6] {
                    if self.free(x, z, yaw, taken) {
                        return Some([x, z, yaw]);
                    }
                }
            }
            d += 1.6;
        }
        None
    }
}

impl Solid {
    /// Метров от точки до препятствия.
    pub fn gap(&self, px: f64, pz: f64) -> f64 {
        match *self {
            Solid::Post { x, z, r, .. } => (px - x).hypot(pz - z) - r,
            Solid::Line { a, b, .. } => {
                let (vx, vz) = (b[0] - a[0], b[1] - a[1]);
                let t = clamp(((px - a[0]) * vx + (pz - a[1]) * vz) / (vx * vx + vz * vz), 0.0, 1.0);
                (px - a[0] - vx * t).hypot(pz - a[1] - vz * t)
            }
        }
    }
}
