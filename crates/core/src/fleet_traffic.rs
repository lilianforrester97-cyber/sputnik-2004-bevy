//! Трафик: машина едет по своей полосе, видит повороты, соседей, игрока и помехи. Перенос класса `Traffic` и появления машин из `game/src/fleet.js`.
use crate::{
    fleet::{COLORS, Fleet, ORDER, TRAILER, stage},
    kit::{clamp, lerp},
    map::{At, Map},
    sky::Env,
    vec::{Quat, V3, v3},
    vehicle::{Car, Mover, Passport, touch_fixed},
};
use std::sync::Arc;

/// Стоящая помеха на дороге.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub road: usize,
    pub s: f64,
    pub d: f64,
    pub width: f64,
    pub length: f64,
}

/// Прицеп машины трафика.
#[derive(Clone, Debug)]
pub struct Tail {
    pub pass: Arc<Passport>,
    /// Что в кузове: 0 пусто, 1 полог, 2 тент, 3 дрова.
    pub opt: usize,
    pub p: V3,
    pub q: Quat,
    pub f: V3,
}

/// Машина трафика. Физики у неё нет: место считается из дороги.
#[derive(Clone, Debug)]
pub struct Traffic {
    pub pass: Arc<Passport>,
    pub live: bool,
    /// Меняется с каждой новой машиной: по нему картинка и звук узнают подмену.
    pub key: u32,
    pub road: usize,
    pub s: f64,
    /// 1 вдоль дороги, -1 против.
    pub dir: f64,
    pub v: f64,
    /// Сдвиг от середины своей полосы.
    pub off: f64,
    /// Точка на земле под серединой машины.
    pub p: V3,
    pub q: Quat,
    pub f: V3,
    pub vel: V3,
    pub stop: f64,
    /// Гудит, пока больше нуля.
    pub horn: f64,
    wait: f64,
    pub pitch: f64,
    pub roll: f64,
    pub lean: f64,
    /// Аварийка, пока больше нуля.
    pub haz: f64,
    pub steer: f64,
    pub brake: bool,
    pub rpm: f64,
    pub end: f64,
    /// Метров пути: угол колеса это путь, делённый на радиус.
    pub way: f64,
    pub(crate) retry: f64,
    pub tail: Option<Tail>,
    pub paint: Option<u32>,
    pub opt: Option<usize>,
    pub dirt: [f64; 2],
}

/// Расстояние по кольцу.
fn ring(a: f64, len: f64) -> f64 {
    ((a % len) + len) % len
}
fn sign(x: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x.signum() }
}

/// Место на дороге для машины с половиной базы half: (точка, поворот, вперёд).
fn stand(map: &Map, road: usize, dir: f64, s: f64, half: f64, d: f64) -> (V3, Quat, V3) {
    let r = &map.roads[road];
    let fit = |q: f64| if r.closed { q } else { clamp(q, 0.0, r.len) };
    let v = |a: At| v3(a.x, a.y, a.z);
    let (a, front, back) = (v(map.at(road, fit(s), d)), v(map.at(road, fit(s + dir * half), d)), v(map.at(road, fit(s - dir * half), d)));
    let side = v(map.at(road, fit(s), d + 1.0));
    let f = (front - back).norm();
    let up = ((side - a).norm() * dir).cross(f).norm();
    (v3(a.x, (front.y + back.y) / 2.0, a.z), Quat::basis(f, up, f.cross(up)), f)
}

impl Traffic {
    pub fn new(pass: Arc<Passport>) -> Traffic {
        Traffic { pass, live: false, key: 0, road: 0, s: 0.0, dir: 1.0, v: 12.0, off: 0.0, p: V3::ZERO, q: Quat::ONE, f: V3::X, vel: V3::ZERO, stop: 0.0, horn: 0.0, wait: 0.0, pitch: 0.0, roll: 0.0, lean: 0.0, haz: 0.0, steer: 0.0, brake: false, rpm: 1200.0, end: 0.0, way: 0.0, retry: 0.0, tail: None, paint: None, opt: None, dirt: [0.0; 2] }
    }
    /// Другая машина на этом месте списка.
    fn put(&mut self, pass: Arc<Passport>, road: usize, s: f64, dir: f64) {
        // взгляд и скорость остаются от прежней машины до первого шага, как в игре
        *self = Traffic { live: self.live, key: self.key + 1, road, s, dir, v: pass.v * 0.8, p: self.p, q: self.q, f: self.f, vel: self.vel, retry: self.retry, ..Traffic::new(pass) };
    }

    pub fn update<'a, I: Iterator<Item = &'a Traffic>>(&mut self, dt: f64, s: &Env, car: &mut Car, others: impl Fn() -> I, blocks: &[Block], map: &Map) {
        let p = self.pass.clone();
        let rd = &map.roads[self.road];
        let (len, lane, dir) = (rd.len, rd.kind.lane * self.dir, self.dir);
        let slow = (1.0 - 0.22 * s.wet) * (1.0 - 0.35 * s.snow_cover) * (1.0 - 0.25 * s.fog) * (1.0 - 0.1 * s.night);
        let mut lim = p.v * slow * [1.0, 0.85, 0.62, 0.42, 0.34][rd.kind.rank as usize];
        let heavy = p.m > 3000.0;
        let lat = if heavy { 2.0 } else { 3.0 };
        // повороты впереди
        for i in 0..11 {
            let a = 4.0 + i as f64 * 7.0;
            let q = self.s + dir * a;
            let k = map.at(self.road, if rd.closed { q } else { clamp(q, 0.0, len) }, 0.0).kap.abs();
            let vc = (lat * (1.0 - 0.4 * s.wet - 0.24 * s.snow_cover) / k.max(0.002)).sqrt();
            lim = lim.min((vc * vc + 2.0 * 1.8 * a).sqrt());
        }
        if rd.index == 0 {
            let at = ring(self.s, len);
            if at > 240.0 && at < 800.0 {
                lim = lim.min(13.5); // деревня
            }
        } else if !rd.closed {
            let left = if dir > 0.0 { len - 14.0 - self.s } else { self.s - 14.0 };
            lim = lim.min((2.0 * 1.6 * left).max(0.0).sqrt());
            if left < 1.0 {
                self.end += dt;
                self.haz = 1.0;
            }
        }
        let here = self.s;
        let gap = |s2: f64| {
            let a = (s2 - here) * dir;
            if rd.closed { ring(a, len) } else { a }
        };
        // до машины впереди столько, чтобы встать, даже если она резко затормозит; на однополосной дороге встречные притормаживают и жмутся вправо
        let (mut give, mut hard) = (0.0, false);
        for o in others().filter(|o| o.live && o.road == self.road) {
            let (a, len2) = (gap(o.s), (p.length + o.pass.length) / 2.0);
            let room = a - len2 - if o.tail.is_some() { 8.0 } else { 5.0 };
            if o.dir == dir {
                if a > 0.0 && a < 110.0 {
                    let (b, t) = (5.0, 0.9 * 5.0);
                    lim = lim.min(((t * t + o.v * o.v + 2.0 * b * room).max(0.0).sqrt() - t).max(0.0));
                    hard |= room < -3.0;
                }
            } else if rd.kind.lane == 0.0 && a > -len2 - 4.0 && a < 60.0 {
                lim = lim.min((14.0 + 2.0 * 1.8 * (a - 26.0).max(0.0)).sqrt());
                if a < 45.0 {
                    give = dir * ((p.width + o.pass.width) / 4.0 + 0.25);
                }
            }
        }
        // игрок на пути
        let r = map.road(car.p.x, car.p.z, Some(self.road), None);
        let ahead = r.filter(|r| (r.d - lane - self.off).abs() < (p.width + car.pass.width) / 2.0 + 0.25).map(|r| gap(r.s)).filter(|a| *a > 0.0 && *a < 75.0);
        if let Some(ahead) = ahead {
            let rel = car.v.dot(self.f);
            let room = ahead - (p.length + car.pass.length) / 2.0 - 4.3;
            lim = lim.min(((2.0 * 3.6 * room).max(0.0).sqrt() + rel.max(0.0)).max(0.0));
            if room < 26.0 && self.v > 3.0 && self.horn <= -5.0 {
                self.horn = 0.9;
            }
            if self.v < 0.5 {
                self.wait += dt;
                if self.wait > 3.0 && self.horn <= -4.0 {
                    self.horn = 0.5;
                }
            }
        } else {
            self.wait = 0.0;
        }
        self.horn -= dt;
        // стоящие помехи объезжает внутри дороги, если есть куда
        let mut side = 0.0;
        for b in blocks.iter().filter(|b| b.road == self.road) {
            let (a, w) = (gap(b.s), (p.width + b.width) / 2.0 + 0.45);
            if a > -8.0 && a < 60.0 && (b.d - lane).abs() < w {
                let g = if (lane - b.d).abs() < 0.2 { -sign(if lane == 0.0 { 1.0 } else { lane }) } else { sign(lane - b.d) };
                let (k, k2) = (b.d + g * w - lane, b.d - g * w - lane);
                let ok = |x: f64| (lane + x).abs() < rd.kind.sh + 0.7;
                side = if ok(k) { k } else if ok(k2) { k2 } else { 0.0 };
                lim = lim.min(if side != 0.0 { (36.0 + 2.0 * 1.8 * (a - 14.0).max(0.0)).sqrt() } else { (2.0 * 2.0 * (a - (p.length + b.length) / 2.0 - 3.0)).max(0.0).sqrt() });
            }
        }
        if side == 0.0 {
            side = give;
        }
        if side != 0.0 {
            self.off += clamp(side - self.off, -1.6 * dt, 1.6 * dt);
        }
        if self.stop > 0.0 {
            self.stop -= dt;
            lim = 0.0;
            if self.stop <= 0.0 {
                self.haz = 3.0;
            }
        }
        self.haz -= dt;
        let a = clamp((lim - self.v) * if lim < self.v { 2.6 } else { 1.4 }, -6.5, if heavy { 1.0 } else { 1.9 });
        self.v = if hard { 0.0 } else { (self.v + a * dt).max(0.0) };
        self.brake = a < -0.7 || (self.v < 0.3 && lim < 0.3);
        self.s += dir * self.v * dt;
        if rd.closed {
            self.s = ring(self.s, len);
        }
        if side == 0.0 {
            self.off *= (-dt * 0.5).exp();
        }
        (self.p, self.q, self.f) = stand(map, self.road, dir, self.s, p.base / 2.0, lane + self.off);
        let kap = map.at(self.road, self.s, 0.0).kap;
        let turn = kap * dir * self.v * self.v;
        self.pitch = lerp(self.pitch, -a * if p.lean { 0.002 } else { 0.006 }, (dt * 4.0).min(1.0));
        self.roll = lerp(self.roll, if p.lean { 0.0 } else { turn * 0.006 }, (dt * 3.0).min(1.0));
        self.lean = lerp(self.lean, if p.lean { (turn / 9.81).atan() } else { 0.0 }, (dt * 3.0).min(1.0));
        self.vel = self.f * self.v;
        self.steer = lerp(self.steer, kap * dir * p.base * 1.1, (dt * 5.0).min(1.0));
        self.way += self.v * dt;
        self.rpm = (850.0 + if self.v < 4.0 { self.v * 500.0 } else { 1500.0 + (self.v * 190.0) % 1500.0 } + a.max(0.0) * 260.0) * if p.red > 4000.0 { 1.0 } else { 0.55 };

        if let (Some(t), Some(hitch)) = (&mut self.tail, p.hitch) {
            let d = -hitch[0] + p.ox + t.pass.ball.map_or(0.0, |b| b[0]);
            let f;
            (t.p, t.q, f) = stand(map, self.road, dir, self.s - dir * d, 0.6, lane + self.off * 0.7);
            // дышло смотрит на шар
            let x = self.f * (hitch[0] - p.ox) + self.p - t.p;
            let x = v3(x.x, 0.0, x.z).norm();
            t.f = v3(x.x, f.y, x.z).norm();
            let right = v3(-t.f.z, 0.0, t.f.x).norm();
            t.q = Quat::basis(t.f, right.cross(t.f).norm(), right);
        }

        // удары об игрока и его прицеп
        for mine in [false, true] {
            for tail in [false, true] {
                let m = match (&self.tail, tail) {
                    (_, false) => Mover { pass: &p, p: self.p, f: self.f, v: self.vel },
                    (Some(t), true) => Mover { pass: &t.pass, p: t.p, f: t.f, v: self.vel },
                    (None, true) => continue,
                };
                let x = if mine { car.tow.as_deref_mut() } else { Some(&mut *car) };
                let Some(x) = x else { continue };
                let h = touch_fixed(x, &m, 0.85);
                if h <= 0.04 {
                    continue;
                }
                let (at, xp, k) = (x.hit_at, x.p, (x.pass.m / p.m).min(1.0));
                car.hit = car.hit.max(h);
                if mine {
                    car.hit_at = at;
                }
                let t = map.at(self.road, self.s, 0.0);
                self.v *= 1.0 - 0.7 * h * k;
                self.stop = self.stop.max(3.0 + h * 5.0);
                self.off += clamp((self.p.x - xp.x) * -t.tz + (self.p.z - xp.z) * t.tx, -1.0, 1.0) * h * 0.8 * k;
                self.haz = 12.0;
            }
        }
    }
}

const ROUGH: [&str; 9] = ["uaz469", "niva", "buhanka", "ural4320", "mtz82", "izh", "uralmoto", "zil130", "vaz-2107"];
/// Кого красят в цвета гаража.
const PAINTED: [&str; 9] = ["vaz-2107", "niva", "volga", "vaz2109", "mosk2141", "oka", "mark2", "bmw-e34-touring", "gazelle"];

impl Fleet {
    /// Кто выедет следующим: на шоссе все, на плохих дорогах вездеходы и грузовики. Пока мешок не кончится, никто не повторится.
    fn next(&mut self, rank: u8) -> &'static str {
        let k = if rank > 2 { 2 } else { usize::from(rank > 1) };
        if self.bags[k].is_empty() {
            let mut b: Vec<&'static str> = match k {
                0 => ORDER.into_iter().filter(|id| *id != TRAILER).collect(),
                1 => ROUGH.into_iter().chain(["gazelle", "paz3205"]).collect(),
                _ => ROUGH.to_vec(),
            };
            for i in (1..b.len()).rev() {
                let j = (self.dice.next() * (i + 1) as f64).floor() as usize;
                b.swap(i, j);
            }
            self.bags[k] = b;
        }
        self.bags[k].pop().unwrap()
    }

    /// Новая машина на место i. first: самое начало, можно ближе к игроку.
    pub(crate) fn spawn(&mut self, i: usize, car: &Car, map: &Map, wet: f64, first: bool) -> bool {
        let at = map.road(car.p.x, car.p.z, None, None).filter(|r| r.e < 10.0);
        for _ in 0..14 {
            let mut road = 0;
            if let Some(h) = at {
                let quiet = map.roads[h.road].kind.rank < 3 || !self.traffic.iter().enumerate().any(|(k, o)| k != i && o.live && o.road == h.road);
                if quiet && self.dice.next() < 0.75 {
                    road = h.road;
                }
            }
            if self.dice.next() < 0.14 {
                road = (self.dice.next() * map.roads.len() as f64).floor() as usize;
            }
            if map.roads[road].len < 300.0 {
                road = 0;
            }
            let rd = &map.roads[road];
            let s = match at.filter(|h| h.road == road) {
                Some(h) => h.s + if self.dice.next() < 0.6 { 1.0 } else { -1.0 } * self.dice.f(if first { 70.0 } else { 300.0 }, 560.0),
                None => self.dice.f(0.0, rd.len),
            };
            if !rd.closed && (s < 30.0 || s > rd.len - 30.0) {
                continue;
            }
            let s = if rd.closed { ring(s, rd.len) } else { s };
            let a = map.at(road, s, 0.0);
            let d = (a.x - car.p.x).hypot(a.z - car.p.z);
            if d < if first { 65.0 } else { 270.0 } || d > 1300.0 {
                continue;
            }
            if self.traffic.iter().enumerate().any(|(k, o)| k != i && o.live && (o.p.x - a.x).hypot(o.p.z - a.z) < 55.0) {
                continue;
            }
            let id = self.next(rd.kind.rank);
            let pass = self.pass[id].clone();
            // чаще навстречу игроку
            let ahead = car.f.x * a.tx + car.f.z * a.tz >= 0.0;
            let dir = if (self.dice.next() < 0.62) == ahead { -1.0 } else { 1.0 };
            let r = &mut self.dice;
            let t = &mut self.traffic[i];
            if t.key == 0 {
                t.key = (r.next() * 1e6).floor() as u32;
            }
            t.put(pass.clone(), road, s, dir);
            if PAINTED.contains(&id) && r.next() < 0.7 {
                t.paint = Some(COLORS[(r.next() * COLORS.len() as f64).floor() as usize]);
            }
            if id == "ural4320" && r.next() < 0.4 {
                t.opt = Some(1);
            }
            if pass.hitch.is_some() && r.next() < 0.16 {
                let opt = (r.next() * 4.0).floor() as usize;
                t.tail = Some(Tail { pass: self.pass[TRAILER].clone(), opt, p: V3::ZERO, q: Quat::ONE, f: V3::X });
            }
            t.dirt = stage(&pass, rd.kind.rank as f64, wet, r);
            t.live = true;
            return true;
        }
        false
    }
}
