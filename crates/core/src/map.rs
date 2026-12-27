//! Карта: рельеф, дороги, земля под колёсами. Перенос `game/src/map.js` и `meshOf()` из `relief.js` один в один.
//! Массивы дорог и рельефа хранятся в f32, как Float32Array в игре, а считается всё в f64: иначе числа не сойдутся.
use crate::kit::{clamp, clamp01, fbm, lerp, noise, smooth};
use crate::land::{LAKE, lake_d, river_d, river_w, river_z, shore, water_at, water_y};
use serde::Deserialize;
use std::sync::RwLock;
use std::collections::HashMap;
use std::{fs, io, path::Path};

/// Половина подробной части карты.
pub const SIZE: [f64; 2] = [2400.0, 1700.0];
/// Метров между отсчётами дороги, примерно.
const STEP: f64 = 2.0;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    Asphalt,
    Gravel,
    Dirt,
    Grass,
    Water,
}

#[derive(Deserialize, Clone, Debug)]
pub struct RoadType {
    pub rank: u8,
    pub half: f64,
    pub sh: f64,
    pub grade: f64,
    pub bank: f64,
    pub lane: f64,
    pub surf: Surface,
    pub lift: f64,
    pub label: String,
}

#[derive(Deserialize)]
struct Valley {
    w0: f64,
    w1: f64,
    pts: Vec<[f64; 3]>,
    #[serde(skip)]
    x: [f64; 2],
    #[serde(skip)]
    z: [f64; 2],
}

#[derive(Deserialize)]
struct Gorge {
    x: f64,
    z: f64,
    d: f64,
    w0: f64,
    w1: f64,
}

#[derive(Deserialize, Clone, Copy, Debug)]
pub struct Village {
    pub x: f64,
    pub z: f64,
    pub rx: f64,
    pub rz: f64,
}

#[derive(Deserialize)]
struct End {
    road: String,
    x: Option<f64>,
    z: Option<f64>,
    through: bool,
}

#[derive(Deserialize, Clone, Debug)]
struct SpanDef {
    kind: String,
    x: f64,
    half: f64,
    lift: f64,
}

#[derive(Deserialize)]
struct RoadDef {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    closed: bool,
    grade: Option<f64>,
    soft: Option<usize>,
    span: Option<SpanDef>,
    from: Option<End>,
    to: Option<End>,
    pts: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct Def {
    types: HashMap<String, RoadType>,
    corr: Vec<Valley>,
    gorges: Vec<Gorge>,
    village: Village,
    roads: Vec<RoadDef>,
}

/// Ровная площадка под домом.
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct Pad {
    pub x: f64,
    pub z: f64,
    pub y: f64,
    pub r: f64,
    pub w: f64,
    /// До скольких метров мельчают под ней клетки рельефа.
    #[serde(default)]
    pub f: Option<f64>,
}

/// Двор или стоянка: своё покрытие в круге.
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct Yard {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    #[serde(rename = "type")]
    pub kind: Surface,
    /// 1: видна на земле, 0: только под колёсами.
    #[serde(default)]
    pub vis: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Join {
    /// Главная дорога.
    pub parent: usize,
    /// Её отсчёт у стыка.
    pub i: usize,
    /// Стык в конце боковой дороги, а не в начале.
    pub end: bool,
    /// С какой стороны главной дороги лежит боковая.
    pub side: f64,
    pub through: bool,
}

/// Мост с прямым участком.
#[derive(Clone, Debug)]
pub struct Span {
    pub kind: String,
    pub x: f64,
    pub z: f64,
    pub y: f64,
    pub half: f64,
}

pub struct Road {
    pub id: String,
    pub name: String,
    pub kind: RoadType,
    pub index: usize,
    pub closed: bool,
    pub n: usize,
    pub ds: f64,
    pub len: f64,
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub z: Vec<f32>,
    pub tx: Vec<f32>,
    pub tz: Vec<f32>,
    pub kap: Vec<f32>,
    pub bank: Vec<f32>,
    pub br: Vec<u8>,
    pub joins: Vec<Join>,
    pub span: Option<Span>,
    pub bridges: Vec<[f64; 2]>,
}

impl Road {
    pub fn w(&self, i: i64) -> usize {
        wrap(i, self.n, self.closed)
    }
    /// Высота полотна: поперечный уклон, скат к обочине.
    pub fn deck(&self, y: f64, bank: f64, d: f64) -> f64 {
        let a = d.abs();
        y - bank * clamp(d, -self.kind.sh, self.kind.sh) - 0.012 * a.min(self.kind.half) - if a > self.kind.half { (a.min(self.kind.sh + 0.6) - self.kind.half) * 0.055 } else { 0.0 }
    }
}

fn wrap(i: i64, n: usize, closed: bool) -> usize {
    if closed { i.rem_euclid(n as i64) as usize } else { i.clamp(0, n as i64 - 1) as usize }
}

/// Точка на дороге.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub tx: f64,
    pub tz: f64,
    pub kap: f64,
    pub bridge: bool,
    pub i: usize,
    pub grade: f64,
}

/// Проекция точки на дорогу.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub road: usize,
    pub i: usize,
    pub f: f64,
    pub s: f64,
    /// Поперёк дороги, плюс справа.
    pub d: f64,
    pub y: f64,
    pub bank: f64,
    pub bridge: bool,
    /// Расширение у стыка.
    pub w: f64,
    /// Метров до края, внутри минус.
    pub e: f64,
}

/// Что чувствует колесо.
#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub h: f64,
    pub surface: Surface,
    pub d: f64,
    pub s: f64,
    pub road: Option<usize>,
}

const G: f64 = 6.0;
const C: f64 = 8.0;
const REACH: f64 = 96.0;
const CHUNK: usize = 20;
pub(crate) const EXT: f64 = 4096.0;
pub(crate) const ROOT: f64 = 512.0;

pub struct Map {
    corr: Vec<Valley>,
    gorges: Vec<Gorge>,
    pub village: Village,
    grid: Vec<f32>,
    gx: usize,
    gz: usize,
    pub roads: Vec<Road>,
    ids: HashMap<String, usize>,
    pub pads: Vec<Pad>,
    pub yards: Vec<Yard>,
    cx: usize,
    cz: usize,
    head: Vec<i32>,
    next: Vec<i32>,
    val: Vec<u32>,
    /// Клетки сетки рельефа: (уровень, i, j) -> какие стороны разбиты.
    pub(crate) leaves: HashMap<(i32, i32, i32), u8>,
    /// Высоты вершин сетки, считаются по мере надобности.
    pub(crate) corners: RwLock<HashMap<(i64, i64), f64>>,
}

fn hypot(a: f64, b: f64) -> f64 {
    a.hypot(b)
}
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn spline(p: &[[f64; 2]], per: usize, closed: bool) -> Vec<[f64; 2]> {
    let n = p.len() as i64;
    let g = |i: i64| -> [f64; 2] {
        if closed {
            p[i.rem_euclid(n) as usize]
        } else if i < 0 {
            [2.0 * p[0][0] - p[1][0], 2.0 * p[0][1] - p[1][1]]
        } else if i >= n {
            let (a, b) = (p[p.len() - 1], p[p.len() - 2]);
            [2.0 * a[0] - b[0], 2.0 * a[1] - b[1]]
        } else {
            p[i as usize]
        }
    };
    let mut out = Vec::new();
    for i in 0..if closed { n } else { n - 1 } {
        for k in 0..per {
            let t = k as f64 / per as f64;
            let (a, b, c, d) = (g(i - 1), g(i), g(i + 1), g(i + 2));
            out.push([0, 1].map(|q| 0.5 * (2.0 * b[q] + (c[q] - a[q]) * t + (2.0 * a[q] - 5.0 * b[q] + 4.0 * c[q] - d[q]) * t * t + (3.0 * b[q] - a[q] - 3.0 * c[q] + d[q]) * t * t * t)));
        }
    }
    if !closed {
        out.push(p[p.len() - 1]);
    }
    out
}

fn blur(a: &mut [f32], q: i64, times: usize, closed: bool) {
    let n = a.len();
    for _ in 0..times {
        let s = a.to_vec();
        let at = |i: i64| s[wrap(i, n, closed)] as f64;
        let mut t = 0.0;
        for k in -q..=q {
            t += at(k);
        }
        for i in 0..n as i64 {
            a[i as usize] = (t / (2 * q + 1) as f64) as f32;
            t += at(i + q + 1) - at(i - q);
        }
    }
}

impl Map {
    /// Карта с дворами и сеткой рельефа из запечённых данных.
    pub fn load(assets: &Path) -> io::Result<Map> {
        #[derive(Deserialize)]
        struct Yards {
            pads: Vec<Pad>,
            tracks: Vec<Yard>,
        }
        let mut m = Map::build();
        let y: Yards = serde_json::from_slice(&fs::read(assets.join("world/world.json"))?)?;
        m.pads = y.pads;
        m.yards = y.tracks;
        let raw = fs::read(assets.join("world/leaves.bin"))?;
        for c in raw.as_chunks::<16>().0 {
            let v = |k: usize| i32::from_le_bytes([c[k * 4], c[k * 4 + 1], c[k * 4 + 2], c[k * 4 + 3]]);
            m.leaves.insert((v(0), v(1), v(2)), v(3) as u8);
        }
        Ok(m)
    }

    /// `buildMap()`: рельеф и дороги, без дворов и сетки.
    pub fn build() -> Map {
        let mut def: Def = serde_json::from_str(include_str!("../data/map.json")).expect("map.json");
        for c in &mut def.corr {
            let lim = |k: usize| c.pts.iter().fold([f64::MAX, f64::MIN], |a, p| [a[0].min(p[k]), a[1].max(p[k])]);
            let (x, z) = (lim(0), lim(1));
            c.x = [x[0] - c.w1, x[1] + c.w1];
            c.z = [z[0] - c.w1, z[1] + c.w1];
        }
        let (gx, gz) = (round(2.0 * SIZE[0] / G) as usize + 1, round(2.0 * SIZE[1] / G) as usize + 1);
        let (cx, cz) = ((2.0 * SIZE[0] / C).ceil() as usize, (2.0 * SIZE[1] / C).ceil() as usize);
        let mut m = Map { corr: def.corr, gorges: def.gorges, village: def.village, grid: Vec::new(), gx, gz, roads: Vec::new(), ids: HashMap::new(), pads: Vec::new(), yards: Vec::new(), cx, cz, head: vec![-1; cx * cz], next: Vec::new(), val: Vec::new(), leaves: HashMap::new(), corners: RwLock::default() };
        let mut grid = Vec::with_capacity(gx * gz);
        for j in 0..gz {
            for k in 0..gx {
                grid.push(m.base(k as f64 * G - SIZE[0], j as f64 * G - SIZE[1]) as f32);
            }
        }
        m.grid = grid;
        for (index, d) in def.roads.iter().enumerate() {
            let r = m.make(d, def.types[&d.kind].clone(), index);
            m.ids.insert(d.id.clone(), index);
            m.roads.push(r);
        }
        m.cells();
        m
    }

    pub fn road_id(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    /* ---------- рельеф до дорог ---------- */

    fn gorge(&self, x: f64, z: f64) -> (f64, f64) {
        let (mut k, mut f) = (0.0, 0.0);
        for g in &self.gorges {
            let l = (z - g.z) * g.d;
            if l < 0.0 {
                continue;
            }
            let c = g.x + 70.0 * (l / 310.0).sin() + l * 0.06;
            let a = (x - c).abs();
            let q = (1.0 - smooth(g.w0, g.w1 + l * 0.05, a)) * smooth(0.0, 190.0, l);
            if q > k {
                k = q;
                f = 0.105 * l + (a - g.w0).max(0.0) * 0.16;
            }
        }
        (k, f)
    }

    fn carve(&self, x: f64, z: f64, h: f64, n: f64) -> f64 {
        let (mut w, mut t, mut m) = (0.0, 0.0, 0.0f64);
        for c in &self.corr {
            if x < c.x[0] || x > c.x[1] || z < c.z[0] || z > c.z[1] {
                continue;
            }
            let (mut bd, mut bh) = (1e12, 0.0);
            for p in c.pts.windows(2) {
                let (a, b) = (p[0], p[1]);
                let (vx, vz) = (b[0] - a[0], b[1] - a[1]);
                let t = clamp01(((x - a[0]) * vx + (z - a[1]) * vz) / (vx * vx + vz * vz));
                let (ex, ez) = (x - a[0] - vx * t, z - a[1] - vz * t);
                let d = ex * ex + ez * ez;
                if d < bd {
                    bd = d;
                    bh = lerp(a[2], b[2], t);
                }
            }
            let d = bd.sqrt();
            let k = 1.0 - smooth(c.w0, c.w1, d);
            if k <= 0.0 {
                continue;
            }
            w += k;
            t += k * (bh + n * 0.2 + (d - c.w0).max(0.0) * 0.07);
            m = m.max(k);
        }
        if w != 0.0 { lerp(h, t / w, m) } else { h }
    }

    pub fn base(&self, x: f64, z: f64) -> f64 {
        let (d, w, rw) = (river_d(x, z), water_y(x), river_w(x));
        let (a, north) = (d.abs(), d < 0.0);
        let mut h;
        if a < rw + 14.0 {
            h = if a < rw { -2.4 * (1.0 - (a / rw) * (a / rw)) - 0.35 } else { lerp(-0.35, 2.1, smooth(rw, rw + 14.0, a)) };
            if a < rw + 6.0 {
                let k = 1.0 - smooth(9.0, 30.0, (x - 360.0).abs());
                if k > 0.0 {
                    h = lerp(h, h.max(-0.36), k);
                }
            }
            h += w;
        } else {
            let t = a - rw - 14.0;
            h = if north {
                2.1 + 12.0 * smooth(0.0, 62.0, t) + t * 0.035 + 620.0 * (1.0 - (-(t - 215.0).max(0.0) / 1250.0).exp())
            } else {
                2.1 + 13.0 * smooth(0.0, 70.0, t) + 0.095 * t.min(800.0) + 520.0 * (1.0 - (-(t - 260.0).max(0.0) / 1500.0).exp())
            };
            let v = self.village;
            let far = smooth(20.0, 300.0, t);
            let flat = 1.0 - smooth(0.75, 1.35, hypot((x - v.x) / v.rx, (z - v.z) / v.rz));
            let ridge = 1.0 - noise(x / 330.0 + 7.0, 1.5, z / 330.0, 5).abs();
            let mut n = fbm(x / 210.0, 3.1, z / 210.0, 11, 4) * lerp(4.0, 54.0, far) + ridge * ridge * 60.0 * smooth(160.0, 700.0, t);
            n += fbm(x / 34.0, 8.2, z / 34.0, 23, 2) * lerp(1.2, 4.5, far);
            h += n * (1.0 - 0.94 * flat) + w;
            // рёбра и промоины там, где нет дорог
            let wild = smooth(if north { 262.0 } else { 350.0 }, if north { 470.0 } else { 620.0 }, t) * (1.0 - 0.94 * flat);
            if wild > 0.0 {
                let u = x + 60.0 * noise(x / 260.0, 6.0, z / 260.0, 31);
                let rib = 1.0 - noise(u / 128.0, 2.5, z / 620.0, 37).abs() * 2.0;
                let sub = 1.0 - noise(u / 47.0, 9.5, z / 260.0, 43).abs() * 2.0;
                let ms = 0.35 + 0.65 * smooth(-0.35, 0.4, noise(x / 480.0, 3.3, z / 480.0, 53));
                h += wild * ms * (27.0 * rib + 7.0 * sub);
                h += wild * (1.1 - ms) * 8.5 * ((h + 14.0 * noise(x / 150.0, 5.0, z / 150.0, 59)) / 8.6).sin();
            }
            let (gk, gf) = self.gorge(x, z);
            if gk > 0.0 {
                h = lerp(h, h.min(w + 34.0 + gf + n * 0.22), gk);
            }
            let c = self.carve(x, z, h, n);
            h = lerp(h, c, smooth(20.0, 90.0, t));
            // чаша озера
            let l = lake_d(x, z);
            if l < 300.0 {
                let b = LAKE.y + if l < 0.0 { -0.3 - 6.0 * (1.0 - (l / 45.0).exp()) } else { -0.3 + 2.4 * smooth(0.0, 24.0, l) + l * 0.05 + n * 0.08 * smooth(10.0, 80.0, l) };
                h = lerp(b, h, smooth(34.0, 260.0, l));
            }
        }
        // вдали долина замыкается холмами
        let r = (x.abs() - 2250.0).max(z.abs() - 1500.0).max(0.0);
        h += (r * 0.10 + 90.0 * smooth(0.0, 1500.0, r) * (0.6 + 0.4 * noise(x / 700.0, 4.0, z / 700.0, 9))) * if r > 0.0 { 1.0 - 0.8 * self.gorge(x, z).0 } else { 1.0 };
        if a > 60.0 {
            let g = ((a - 60.0) / 200.0).min(1.0);
            h += 45.0 * g * smooth(2050.0, 2900.0, x.abs());
        }
        h.min(640.0)
    }

    /// Рельеф с сетки 6 м, читается плавно.
    pub fn base_at(&self, x: f64, z: f64) -> f64 {
        let (u, v) = ((x + SIZE[0]) / G, (z + SIZE[1]) / G);
        let (a, b) = (u.floor(), v.floor());
        if a < 0.0 || b < 0.0 || a >= self.gx as f64 - 1.0 || b >= self.gz as f64 - 1.0 {
            return self.base(x, z);
        }
        let (f, g, i) = (u - a, v - b, b as usize * self.gx + a as usize);
        let h = |k: usize| self.grid[k] as f64;
        (h(i) * (1.0 - f) + h(i + 1) * f) * (1.0 - g) + (h(i + self.gx) * (1.0 - f) + h(i + self.gx + 1) * f) * g
    }

    /* ---------- одна дорога ---------- */

    fn make(&self, def: &RoadDef, kind: RoadType, index: usize) -> Road {
        let closed = def.closed;
        let mut p = def.pts.clone();
        let mut joins: Vec<Join> = Vec::new();
        for (end, at) in [(&def.from, false), (&def.to, true)] {
            let Some(e) = end else { continue };
            let parent = self.ids[&e.road];
            let q = &self.roads[parent];
            let i = if e.through {
                q.n - 1
            } else {
                let (x, z) = (e.x.unwrap(), e.z.unwrap());
                let (mut b, mut bd) = (0, 1e12);
                for i in 0..q.n {
                    let (dx, dz) = (q.x[i] as f64 - x, q.z[i] as f64 - z);
                    let d = dx * dx + dz * dz;
                    if d < bd {
                        bd = d;
                        b = i;
                    }
                }
                b
            };
            let c = [q.x[i] as f64, q.z[i] as f64];
            let mut side = 0.0;
            let mut add = vec![c];
            if !e.through {
                let tip = if at { p[p.len() - 1] } else { p[0] };
                let (nx, nz) = (-(q.tz[i] as f64), q.tx[i] as f64);
                let v = (tip[0] - c[0]) * nx + (tip[1] - c[1]) * nz;
                side = if v < 0.0 { -1.0 } else { 1.0 };
                add.push([c[0] + nx * side * 19.0, c[1] + nz * side * 19.0]);
            }
            if at {
                p.extend(add.into_iter().rev());
            } else {
                p.splice(0..0, add);
            }
            joins.push(Join { parent, i, end: at, side, through: e.through });
        }
        let mut raw = spline(&p, 24, closed);
        let rn = raw.len();
        for _ in 0..def.soft.unwrap_or(14) {
            let old = raw.clone();
            for i in 0..rn {
                if !closed && (i == 0 || i == rn - 1) {
                    continue;
                }
                let (a, b) = (old[(i + rn - 1) % rn], old[(i + 1) % rn]);
                raw[i] = [0, 1].map(|q| old[i][q] * 0.5 + (a[q] + b[q]) * 0.25);
            }
        }
        let span = def.span.as_ref().map(|s| Span { kind: s.kind.clone(), x: s.x, half: s.half, z: river_z(s.x), y: water_y(s.x) + s.lift });
        if let Some(s) = &span {
            for p in &mut raw {
                if (p[0] - s.x).abs() < 60.0 {
                    p[0] = lerp(p[0], s.x, 1.0 - smooth(s.half + 3.0, s.half + 13.0, (p[1] - s.z).abs()));
                }
            }
        }
        let seg = if closed { rn } else { rn - 1 };
        let (mut len, mut cum) = (0.0, vec![0.0]);
        for i in 0..seg {
            let (a, b) = (raw[i], raw[(i + 1) % rn]);
            len += hypot(b[0] - a[0], b[1] - a[1]);
            cum.push(len);
        }
        let iv = round(len / STEP);
        let n = if closed { iv as usize } else { iv as usize + 1 };
        let ds = len / iv;
        let w = |i: i64| wrap(i, n, closed);
        let zero = || vec![0f32; n];
        let (mut x, mut y, mut z, mut tx, mut tz, mut kap, mut bank, mut br) = (zero(), zero(), zero(), zero(), zero(), zero(), zero(), vec![0u8; n]);
        let mut k = 0;
        for i in 0..n {
            let s = (i as f64 * ds).min(len - 1e-6);
            while k < seg - 1 && cum[k + 1] < s {
                k += 1;
            }
            let g = cum[k + 1] - cum[k];
            let f = (s - cum[k]) / if g == 0.0 { 1.0 } else { g };
            let (a, b) = (raw[k], raw[(k + 1) % rn]);
            x[i] = lerp(a[0], b[0], f) as f32;
            z[i] = lerp(a[1], b[1], f) as f32;
        }
        for i in 0..n {
            let (a, b) = (w(i as i64 - 1), w(i as i64 + 1));
            let (dx, dz) = (x[b] as f64 - x[a] as f64, z[b] as f64 - z[a] as f64);
            let l = some(hypot(dx, dz));
            tx[i] = (dx / l) as f32;
            tz[i] = (dz / l) as f32;
        }
        for i in 0..n {
            let (a, b) = (w(i as i64 - 4), w(i as i64 + 4));
            let l = if closed { 8.0 } else { (b - a) as f64 };
            let (ax, az, bx, bz) = (tx[a] as f64, tz[a] as f64, tx[b] as f64, tz[b] as f64);
            kap[i] = ((ax * bz - az * bx).atan2(ax * bx + az * bz) / (l * ds)) as f32;
        }

        /* высоты: по земле, выше воды, через реку по мостам */
        let on_span = |i: usize, e: f64| span.as_ref().is_some_and(|s| (x[i] as f64 - s.x).abs() < 3.0 && (z[i] as f64 - s.z).abs() < s.half + e);
        let (ford, paved) = (def.id == "brod", kind.rank < 2);
        let mut hold = vec![0u8; n];
        for i in 0..n {
            let (px, pz) = (x[i] as f64, z[i] as f64);
            let (d, wy, l, b) = (river_d(px, pz).abs() - river_w(px), water_y(px), lake_d(px, pz), self.base_at(px, pz));
            if paved {
                y[i] = b.max(wy + 9.5) as f32;
                if d < 26.0 {
                    hold[i] = 1;
                }
                if d < 13.0 {
                    br[i] = 1;
                }
            } else if ford && d < 5.0 {
                y[i] = (wy - 0.30) as f32;
                hold[i] = 2;
            } else {
                y[i] = b.max(if d < 60.0 { wy + if ford { 0.2 } else { 1.3 } } else { b }) as f32;
            }
            if l < 60.0 {
                y[i] = (y[i] as f64).max(LAKE.y + 1.6) as f32;
            }
            if on_span(i, 3.0) {
                y[i] = span.as_ref().unwrap().y as f32;
                hold[i] = 3;
                if on_span(i, 0.0) {
                    br[i] = 1;
                }
            }
        }
        let k = match kind.rank {
            0 | 1 => 1.0,
            2 => 0.7,
            _ => 0.4,
        };
        let g = def.grade.unwrap_or(kind.grade) * ds;
        let mut pins: Vec<(usize, f64)> = joins.iter().map(|j| (if j.end { n - 1 } else { 0 }, self.roads[j.parent].y[j.i] as f64)).collect();
        blur(&mut y, round(18.0 * k) as i64, 3, closed);
        for i in 0..n {
            match hold[i] {
                1 => y[i] = (y[i] as f64).max(water_y(x[i] as f64) + 9.5) as f32,
                2 => y[i] = (water_y(x[i] as f64) - 0.30) as f32,
                3 => y[i] = span.as_ref().unwrap().y as f32,
                _ => {}
            }
        }
        blur(&mut y, round(14.0 * k) as i64, 2, closed);
        // не круче допустимого: посередине между огибающими
        {
            let (mut lo, mut hi) = (y.clone(), y.clone());
            let r = if closed { 2 } else { 1 };
            for q in 0..r * n - usize::from(!closed) {
                let (i, j) = (q % n, w((q % n) as i64 + 1));
                lo[j] = (lo[j] as f64).min(lo[i] as f64 + g) as f32;
                hi[j] = (hi[j] as f64).max(hi[i] as f64 - g) as f32;
            }
            for q in (1..r * n).rev() {
                let (i, j) = (q % n, w((q % n) as i64 - 1));
                lo[j] = (lo[j] as f64).min(lo[i] as f64 + g) as f32;
                hi[j] = (hi[j] as f64).max(hi[i] as f64 - g) as f32;
            }
            for i in 0..n {
                y[i] = ((lo[i] as f64 + hi[i] as f64) / 2.0) as f32;
            }
        }
        for i in 0..n {
            if hold[i] == 2 {
                pins.push((i, water_y(x[i] as f64) - 0.30));
            }
            if hold[i] == 3 {
                pins.push((i, span.as_ref().unwrap().y));
            }
        }
        let pin = |y: &mut [f32]| {
            for &(pi, py) in &pins {
                for (i, v) in y.iter_mut().enumerate() {
                    let m = (i.abs_diff(pi) as f64 - 4.0).max(0.0) * g;
                    *v = clamp(*v as f64, py - m, py + m) as f32;
                }
            }
        };
        pin(&mut y);
        blur(&mut y, (round(6.0 * k) as i64).max(2), 2, closed);
        pin(&mut y);
        for i in 0..n {
            bank[i] = clamp(kap[i] as f64 * 2.4, -kind.bank, kind.bank) as f32;
        }
        blur(&mut bank, 8, 2, closed);
        for &(pi, _) in &pins {
            if hold[pi] == 0 {
                for (i, v) in bank.iter_mut().enumerate() {
                    *v = (*v as f64 * smooth(4.0, 18.0, i.abs_diff(pi) as f64)) as f32;
                }
            }
        }
        let mut bridges = Vec::new();
        for i in 0..n {
            if br[i] != 0 && (i == 0 || br[w(i as i64 - 1)] == 0) {
                let mut q = i;
                while br[w(q as i64)] != 0 && q - i < n {
                    q += 1;
                }
                bridges.push([i as f64 * ds, q as f64 * ds]);
            }
        }
        Road { id: def.id.clone(), name: def.name.clone(), kind, index, closed, n, ds, len, x, y, z, tx, tz, kap, bank, br, joins, span, bridges }
    }

    /// `r.at(s, d)`: место на дороге, s метров вдоль и d вправо от середины.
    pub fn at(&self, road: usize, s: f64, d: f64) -> At {
        let r = &self.roads[road];
        let (mut u, mut over) = (s / r.ds, 0.0);
        if r.closed {
            u = u.rem_euclid(r.n as f64);
            if u >= r.n as f64 {
                u = 0.0;
            }
        } else {
            let c = clamp(u, 0.0, r.n as f64 - 1.0001);
            over = (u - c) * r.ds;
            u = c;
        }
        let i = u.floor() as usize;
        let (f, j) = (u - i as f64, r.w(i as i64 + 1));
        let mix = |a: &[f32]| lerp(a[i] as f64, a[j] as f64, f);
        let (tx, tz) = (mix(&r.tx), mix(&r.tz));
        let l = some(hypot(tx, tz));
        let x = mix(&r.x) - (tz / l) * d + (tx / l) * over;
        let z = mix(&r.z) + (tx / l) * d + (tz / l) * over;
        let y = self.join(r, s, x, z, r.deck(mix(&r.y), mix(&r.bank), d));
        let grade = (r.y[r.w(i as i64 + 3)] as f64 - r.y[r.w(i as i64 - 3)] as f64) / (6.0 * r.ds);
        At { x, y, z, tx: tx / l, tz: tz / l, kap: r.kap[i] as f64, bridge: r.br[i] != 0, i, grade }
    }

    /// Расширение боковой дороги у стыка с главной.
    pub fn wid(&self, r: &Road, s: f64) -> f64 {
        let mut w = 0.0f64;
        for j in r.joins.iter().filter(|j| !j.through) {
            let e = if j.end { r.len - s } else { s };
            if e < 24.0 {
                let sh = self.roads[j.parent].kind.sh;
                w = w.max(3.4 * (1.0 - smooth(sh - 1.0, sh + 13.0, e)).powf(1.4));
            }
        }
        w
    }

    /// У стыка боковая дорога ложится на поверхность главной.
    fn join(&self, r: &Road, s: f64, x: f64, z: f64, mut y: f64) -> f64 {
        for j in r.joins.iter().filter(|j| !j.through) {
            let e = if j.end { r.len - s } else { s };
            if e > 34.0 {
                continue;
            }
            let p = &self.roads[j.parent];
            let (b, _) = walk(p, j.i as i64, j.i as i64 - 16, j.i as i64 + 16, x, z);
            let q = project(p, b, x, z);
            y = lerp(p.deck(q.y, q.bank, q.d), y, smooth(p.kind.sh, p.kind.sh + 14.0, q.d.abs()).max(smooth(17.0, 34.0, e)));
        }
        y
    }

    /* ---------- клетки 8 м: ближайшие отсчёты каждого 40-метрового куска ---------- */

    fn cells(&mut self) {
        for r in &self.roads {
            for a in (0..r.n).step_by(CHUNK) {
                let e = (r.n - 1).min(a + CHUNK);
                let lim = |v: &[f32]| v[a..=e].iter().fold([1e9, -1e9], |m: [f64; 2], &q| [m[0].min(q as f64), m[1].max(q as f64)]);
                let (x, z) = (lim(&r.x), lim(&r.z));
                let lo = |v: f64, s: f64| ((v - REACH + s) / C).floor().max(0.0) as usize;
                let hi = |v: f64, s: f64, n: usize| ((v + REACH + s) / C).floor().min(n as f64 - 1.0);
                let (u0, u1) = (lo(x[0], SIZE[0]), hi(x[1], SIZE[0], self.cx));
                let (v0, v1) = (lo(z[0], SIZE[1]), hi(z[1], SIZE[1], self.cz));
                for v in v0 as i64..=v1 as i64 {
                    for u in u0 as i64..=u1 as i64 {
                        let (px, pz) = (u as f64 * C + C / 2.0 - SIZE[0], v as f64 * C + C / 2.0 - SIZE[1]);
                        let (mut b, mut bd) = (None, REACH * REACH);
                        let mut i = a;
                        while i < e || i == a {
                            let (dx, dz) = (r.x[i] as f64 - px, r.z[i] as f64 - pz);
                            let d = dx * dx + dz * dz;
                            if d < bd {
                                bd = d;
                                b = Some(i);
                            }
                            i += 2;
                        }
                        if let Some(b) = b {
                            let k = v as usize * self.cx + u as usize;
                            self.next.push(self.head[k]);
                            self.val.push((r.index * 65536 + b) as u32);
                            self.head[k] = self.next.len() as i32 - 1;
                        }
                    }
                }
            }
        }
    }

    /// Ближайший отсчёт каждого куска дороги рядом с точкой: (дорога, отсчёт, квадрат расстояния).
    fn around(&self, x: f64, z: f64) -> impl Iterator<Item = (&Road, usize, f64)> {
        let (a, b) = (((x + SIZE[0]) / C).floor(), ((z + SIZE[1]) / C).floor());
        let mut e = if a >= 0.0 && b >= 0.0 && a < self.cx as f64 && b < self.cz as f64 { self.head[b as usize * self.cx + a as usize] } else { -1 };
        std::iter::from_fn(move || {
            if e < 0 {
                return None;
            }
            let v = self.val[e as usize];
            e = self.next[e as usize];
            let (r, i) = (&self.roads[v as usize >> 16], v as usize & 65535);
            let c = i - i % CHUNK;
            let (b, wd) = walk(r, i as i64, c as i64, (r.n - 1).min(c + CHUNK) as i64, x, z);
            Some((r, b, wd))
        })
    }

    /// Дорога под точкой или ближайшая. only: только эта дорога, skip: кроме этой.
    pub fn road(&self, x: f64, z: f64, only: Option<usize>, skip: Option<usize>) -> Option<Near> {
        let (mut best, mut found) = (1e9, None);
        for (r, i, wd) in self.around(x, z) {
            if only.is_some_and(|k| k != r.index) || skip == Some(r.index) {
                continue;
            }
            let mut v = wd.sqrt() - r.kind.sh - if r.joins.is_empty() { 0.0 } else { self.wid(r, i as f64 * r.ds) };
            if v < 0.0 {
                v = -100.0 + r.kind.rank as f64 * 10.0 + v * 0.01;
            }
            if v < best {
                best = v;
                found = Some((r, i));
            }
        }
        let (r, i) = found?;
        let mut q = project(r, i, x, z);
        q.w = if r.joins.is_empty() { 0.0 } else { self.wid(r, q.s) };
        q.e = q.d.abs() - r.kind.sh - q.w;
        Some(q)
    }

    /// Метров до края любой другой дороги.
    pub fn clear(&self, x: f64, z: f64, skip: Option<usize>) -> f64 {
        self.around(x, z).filter(|q| skip != Some(q.0.index)).fold(1e9, |b, (r, i, wd)| b.min(wd.sqrt() - r.kind.sh - if r.joins.is_empty() { 0.0 } else { self.wid(r, i as f64 * r.ds) }))
    }

    /// Высота поверхности дороги в точке проекции.
    pub fn surf(&self, q: &Near, x: f64, z: f64) -> f64 {
        let r = &self.roads[q.road];
        let y = r.deck(q.y, q.bank, q.d);
        if r.joins.is_empty() { y } else { self.join(r, q.s, x, z, y) }
    }

    /// Земля: рельеф, подогнанный под дороги и площадки.
    pub fn ground(&self, x: f64, z: f64) -> f64 {
        let mut h = self.base_at(x, z);
        for p in &self.pads {
            let (dx, dz) = (x - p.x, z - p.z);
            if dx.abs() > 40.0 || dz.abs() > 40.0 {
                continue;
            }
            let d = hypot(dx, dz);
            if d < p.r + p.w {
                h = lerp(p.y, h, smooth(p.r, p.r + p.w, d));
            }
        }
        let (mut w_sum, mut t_sum, mut ditch, mut cap) = (0.0, 0.0, 0.0f64, 1e9f64);
        let (mut core, mut cr, mut cd) = (None, 99, 1e9);
        let (mut e1, mut r1, mut e2) = (1e9f64, usize::MAX, 1e9f64);
        for (r, i, wd) in self.around(x, z) {
            if wd > 5000.0 {
                continue;
            }
            let q = project(r, i, x, z);
            let a = q.d.abs();
            let sh = r.kind.sh + if r.joins.is_empty() { 0.0 } else { self.wid(r, q.s) };
            let y = self.surf(&q, x, z) - r.kind.lift;
            if q.bridge {
                if a < sh + 2.0 {
                    cap = cap.min(y - 0.64);
                }
                continue;
            }
            let ed = a - sh;
            if r.index == r1 {
                e1 = e1.min(ed);
            } else if ed < e1 {
                e2 = e1;
                e1 = ed;
                r1 = r.index;
            } else {
                e2 = e2.min(ed);
            }
            let rank = r.kind.rank;
            let w = clamp((h - y).abs() * if h > y { 1.15 } else { 1.75 }, if rank > 2 { 3.5 } else { 5.0 }, 60.0);
            let t = smooth(0.5, 0.5 + w, ed);
            if t <= 0.0 {
                if rank < cr || (rank == cr && a < cd) {
                    cr = rank;
                    core = Some(y);
                    cd = a;
                }
            } else if t < 1.0 {
                let v = (1.0 - t) / t;
                w_sum += v;
                t_sum += v * y;
                if rank < 3 && h > y - 1.2 {
                    let k = (ed - 2.8) / 1.9;
                    ditch = ditch.max(if rank == 2 { 0.14 } else { 0.24 } * (-(k * k)).exp());
                }
            }
        }
        if let Some(y) = core {
            return y.min(cap);
        }
        if w_sum != 0.0 {
            h = (h + t_sum) / (1.0 + w_sum) - ditch * clamp01((e2 - 1.0) / 4.0);
        }
        h.min(cap)
    }

    /// Высота нарисованной сетки рельефа: по ней едут колёса вне дорог.
    pub fn mesh(&self, x: f64, z: f64) -> f64 {
        for l in (0..=8).rev() {
            let s = ROOT / (1 << l) as f64;
            let (i, j) = (((x + EXT) / s).floor(), ((z + EXT) / s).floor());
            let Some(&e) = self.leaves.get(&(l, i as i32, j as i32)) else { continue };
            let (x0, z0) = (-EXT + i * s, -EXT + j * s);
            let (a, b, c, d, h2) = ([x0, z0], [x0 + s, z0], [x0 + s, z0 + s], [x0, z0 + s], s / 2.0);
            if e != 0 {
                let o = [x0 + h2, z0 + h2];
                let mut p = vec![a];
                for (bit, mid, next) in [(1, [x0 + h2, z0], Some(b)), (2, [x0 + s, z0 + h2], Some(c)), (4, [x0 + h2, z0 + s], Some(d)), (8, [x0, z0 + h2], None)] {
                    if e & bit != 0 {
                        p.push(mid);
                    }
                    p.extend(next);
                }
                for k in 0..p.len() {
                    if let Some(y) = self.in_tri(x, z, o, p[(k + 1) % p.len()], p[k]) {
                        return y;
                    }
                }
            } else {
                let t = if (i as i64 + j as i64) & 1 != 0 { [[a, c, b], [a, d, c]] } else { [[a, d, b], [b, d, c]] };
                for [p, q, r] in t {
                    if let Some(y) = self.in_tri(x, z, p, q, r) {
                        return y;
                    }
                }
            }
            return self.ground(x, z);
        }
        self.ground(x, z)
    }

    pub(crate) fn corner(&self, p: [f64; 2]) -> f64 {
        // вершины лежат на целых метрах
        let k = (p[0] as i64, p[1] as i64);
        if let Some(&h) = self.corners.read().unwrap().get(&k) {
            return h;
        }
        let h = self.ground(p[0], p[1]);
        self.corners.write().unwrap().insert(k, h);
        h
    }

    fn in_tri(&self, x: f64, z: f64, a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<f64> {
        let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
        let u = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (z - c[1])) / d;
        let v = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (z - c[1])) / d;
        (u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6).then(|| u * self.corner(a) + v * self.corner(b) + (1.0 - u - v) * self.corner(c))
    }

    /// Что под колесом: полотно, если оно есть, иначе земля.
    pub fn drive(&self, x: f64, z: f64) -> Drive {
        let q = self.road(x, z, None, None);
        if let Some(q) = q.filter(|q| q.e < 0.15) {
            let r = &self.roads[q.road];
            let (a, rank) = (q.d.abs(), r.kind.rank);
            let mut h = self.surf(&q, x, z);
            let mut surface = r.kind.surf;
            if rank < 2 {
                surface = if a < r.kind.half + q.w { Surface::Asphalt } else { Surface::Gravel };
            } else {
                let k = if rank == 2 { 0.014 } else { 0.026 };
                h += (noise(x * 0.9, 2.0, z * 0.9, 77) + 0.6 * noise(x * 2.7, 5.0, z * 2.7, 78)) * k;
                if rank > 2 {
                    let c = (a - 0.74) / 0.22;
                    h -= 0.05 * (-(c * c)).exp();
                }
                if r.id == "brod" && h < water_y(x) - 0.12 {
                    surface = Surface::Water;
                }
                if q.bridge {
                    surface = Surface::Asphalt;
                    h = self.surf(&q, x, z) + 0.012 * noise(x * 3.1, 2.0, z * 3.1, 79);
                }
            }
            return Drive { h, surface, d: q.d, s: q.s, road: Some(q.road) };
        }
        let mut h = if self.leaves.is_empty() { self.ground(x, z) } else { self.mesh(x, z) };
        if let Some(q) = q.filter(|q| q.e < 1.8 && !q.bridge) {
            h = lerp(self.surf(&q, x, z), h, smooth(0.1, 1.8, q.e));
        }
        let (sh, wy) = (shore(x, z), water_at(x, z));
        let mut surface = if sh < 4.0 && h < wy - 0.15 {
            Surface::Water
        } else if sh < 9.0 {
            Surface::Gravel
        } else {
            Surface::Grass
        };
        if let Some(t) = self.yards.iter().find(|t| hypot(x - t.x, z - t.z) < t.r) {
            surface = t.kind;
        }
        Drive { h, surface, d: q.map_or(1e9, |q| q.d), s: q.map_or(-1.0, |q| q.s), road: q.map(|q| q.road) }
    }

    /// Ближайшая дорога к любой точке карты: (дорога, метров вдоль).
    pub fn nearest(&self, x: f64, z: f64) -> (usize, f64) {
        let (mut bd, mut o) = (1e12, (0, 0.0));
        for r in &self.roads {
            for i in (0..r.n).step_by(2) {
                let (dx, dz) = (r.x[i] as f64 - x, r.z[i] as f64 - z);
                let d = dx * dx + dz * dz;
                if d < bd {
                    bd = d;
                    o = (r.index, i as f64 * r.ds);
                }
            }
        }
        o
    }
}

fn some(l: f64) -> f64 {
    if l == 0.0 { 1.0 } else { l }
}

/// Спуск к ближайшему отсчёту от i между lo и hi. Возвращает отсчёт и квадрат расстояния.
fn walk(r: &Road, i: i64, lo: i64, hi: i64, x: f64, z: f64) -> (usize, f64) {
    let dist = |i: i64| {
        let k = r.w(i);
        let (dx, dz) = (r.x[k] as f64 - x, r.z[k] as f64 - z);
        dx * dx + dz * dz
    };
    let (mut b, mut bd) = (i, dist(i));
    for _ in 0..24 {
        let a = if b > lo { dist(b - 1) } else { 1e12 };
        let c = if b < hi { dist(b + 1) } else { 1e12 };
        if a < bd && a <= c {
            b -= 1;
            bd = a;
        } else if c < bd {
            b += 1;
            bd = c;
        } else {
            break;
        }
    }
    (r.w(b), bd)
}

fn project(r: &Road, b: usize, x: f64, z: f64) -> Near {
    let mut i = if !r.closed && b == r.n - 1 { b - 1 } else { b };
    let along = |i: usize| (x - r.x[i] as f64) * r.tx[i] as f64 + (z - r.z[i] as f64) * r.tz[i] as f64;
    let mut t = along(i);
    if t < 0.0 && (r.closed || i > 0) {
        i = r.w(i as i64 - 1);
        t = along(i);
    }
    let over = if t < 0.0 {
        -t
    } else if t > r.ds {
        t - r.ds
    } else {
        0.0
    };
    let (f, j) = (clamp01(t / r.ds), r.w(i as i64 + 1));
    let mix = |a: &[f32]| lerp(a[i] as f64, a[j] as f64, f);
    let (px, pz, tx, tz) = (mix(&r.x), mix(&r.z), mix(&r.tx), mix(&r.tz));
    let mut d = (x - px) * -tz + (z - pz) * tx;
    if over > 0.15 {
        d = if d < 0.0 { -1.0 } else { 1.0 } * hypot(d, over);
    }
    Near { road: r.index, i, f, s: (i as f64 + f) * r.ds, d, y: mix(&r.y), bank: mix(&r.bank), bridge: r.br[i] != 0, w: 0.0, e: 0.0 }
}
