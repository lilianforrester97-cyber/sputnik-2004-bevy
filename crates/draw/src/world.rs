//! Большая карта одной картинкой: грани рельефа, лес, вода, дороги, имена. Перенос mapview.js.
use crate::{
    Face,
    canvas::{Align, Canvas, Ink, Letter, Path, hex, poly, rgba, then},
};
use serde::Deserialize;
use sputnik_core::{
    kit::{clamp, clamp01, noise, smooth},
    land::{LAKE, lake_r, river_w, river_z},
    map::{Map, Road, SIZE},
};
use std::{
    collections::{BTreeMap, HashMap},
    f64::consts::{PI, TAU},
    path::Path as File,
};
use swash::zeno::{Cap, Fill, Join, Stroke, Transform};

const VIEW: [f64; 4] = [-2010.0, 2010.0, -1130.0, 1090.0];
const DARK: Ink = hex(0x2a2028);
const HALO: Ink = rgba(248.0, 239.0, 226.0, 0.92);
/// Сторона клетки, по которой считаются деревья.
const CELL: f64 = 48.0;

/// Место с именем.
#[derive(Deserialize, Clone, Debug)]
pub struct Place {
    pub name: String,
    pub kind: String,
    pub x: f64,
    pub z: f64,
}

/// Места из `world/world.json`; дома без имени пропускаются, деревня добавляется сама.
pub fn places(assets: &File, map: &Map) -> std::io::Result<Vec<Place>> {
    Ok(places_of(&serde_json::from_slice(&std::fs::read(assets.join("world/world.json"))?)?, map))
}
/// То же из уже прочитанного `world.json`.
pub fn places_of(about: &serde_json::Value, map: &Map) -> Vec<Place> {
    let mut out: Vec<Place> = about["places"].as_array().into_iter().flatten().filter_map(|p| Place::deserialize(p).ok()).collect();
    out.push(Place { name: "Деревня".into(), kind: "village".into(), x: map.village.x, z: map.village.z + 20.0 });
    out
}

/// Линия дороги на карте: ширина, цвет, штрих.
pub struct Line {
    pub w: f32,
    pub ink: Ink,
    pub dash: Option<[f32; 2]>,
}
const LINES: [Line; 5] = [
    Line { w: 8.0, ink: hex(0xffb33e), dash: None },
    Line { w: 6.5, ink: hex(0xd9d2d6), dash: None },
    Line { w: 5.0, ink: hex(0xf3e2c4), dash: None },
    Line { w: 3.6, ink: hex(0x8a4b26), dash: Some([13.0, 6.0]) },
    Line { w: 3.2, ink: hex(0x8a4b26), dash: Some([3.5, 6.0]) },
];
pub fn line_of(r: &Road) -> &'static Line {
    &LINES[(r.kind.rank as usize).min(4)]
}

/// Сколько деревьев в клетке 48 м. Порядок по z, чтобы ближние значки ложились поверх дальних.
#[derive(Default, Clone)]
pub struct Woods(BTreeMap<(i32, i32), u32>);
impl Woods {
    pub fn add(&mut self, x: f64, z: f64) {
        *self.0.entry(((z / CELL).floor() as i32, (x / CELL).floor() as i32)).or_default() += 1;
    }
    fn at(&self, x: f64, z: f64) -> u32 {
        self.0.get(&((z / CELL).floor() as i32, (x / CELL).floor() as i32)).copied().unwrap_or(0)
    }
}

/// Перевод метров в точки картинки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub k: f64,
    pub ox: f64,
    pub oz: f64,
    /// Единица размера: высота / 1080.
    pub u: f64,
}
impl Scale {
    pub fn new(w: u32, h: u32) -> Scale {
        let (w, h) = (w as f64, h as f64);
        let k = (w / (VIEW[1] - VIEW[0])).max(h / (VIEW[3] - VIEW[2]));
        Scale { k, ox: w / 2.0 - (VIEW[0] + VIEW[1]) / 2.0 * k, oz: h / 2.0 - (VIEW[2] + VIEW[3]) / 2.0 * k, u: h / 1080.0 }
    }
    pub fn at(&self, x: f64, z: f64) -> [f32; 2] {
        [(x * self.k + self.ox) as f32, (z * self.k + self.oz) as f32]
    }
    /// Место под щелчком: не дальше 34 единиц, рощи не считаются.
    pub fn pick<'a>(&self, places: &'a [Place], px: f64, py: f64) -> Option<&'a Place> {
        let (x, z) = ((px - self.ox) / self.k, (py - self.oz) / self.k);
        let far = |p: &Place| (p.x - x).hypot(p.z - z);
        places.iter().filter(|p| p.kind != "grove" && far(p) < 34.0 * self.u / self.k).min_by(|a, b| far(a).total_cmp(&far(b)))
    }
}

type C3 = [f64; 3];
fn mix(a: C3, b: C3, t: f64) -> C3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn relief(c: &mut Canvas, s: &Scale, map: &Map, woods: &Woods) {
    const S: f64 = 38.0;
    let (w, h) = (c.w as f64, c.h as f64);
    let lim = |a: f64| (a / s.k / S).floor() as i32 - 1;
    let top = |a: f64| (a / s.k / S).ceil() as i32 + 1;
    let (i0, i1, j0, j1) = (lim(-s.ox), top(w - s.ox), lim(-s.oz), top(h - s.oz));
    let node = |i: i32, j: i32| {
        let (a, b) = (i as f64, j as f64);
        let x = (a + noise(a * 3.1, 1.0, b * 2.7, 5) * 0.36) * S;
        let z = (b + noise(a * 2.3, 7.0, b * 3.9, 6) * 0.36) * S;
        [x, map.base_at(clamp(x, -SIZE[0], SIZE[0]), clamp(z, -SIZE[1], SIZE[1])), z]
    };
    let wide = (i1 - i0 + 1) as usize;
    let nodes: Vec<C3> = (j0..=j1).flat_map(|j| (i0..=i1).map(move |i| (i, j))).map(|(i, j)| node(i, j)).collect();
    let [grass, dry, wood, gold]: [C3; 4] = [[146.0, 141.0, 62.0], [214.0, 164.0, 84.0], [92.0, 104.0, 52.0], [214.0, 140.0, 44.0]];
    let [rock, snow, shade]: [C3; 3] = [[150.0, 126.0, 128.0], [236.0, 226.0, 230.0], [70.0, 62.0, 92.0]];
    let mut tri = |a: C3, b: C3, d: C3| {
        let (u, v) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| d[i] - a[i]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() * if n[1] < 0.0 { -1.0 } else { 1.0 };
        let [nx, ny, nz] = n.map(|v| v / l);
        let [x, y, z] = [0, 1, 2].map(|i| (a[i] + b[i] + d[i]) / 3.0);
        let mut q = mix(grass, dry, clamp01(0.40 + noise(x / 170.0, 2.0, z / 170.0, 7) * 0.5 + (0.92 - ny) * 1.4));
        let t = clamp01(woods.at(x, z) as f64 / 20.0);
        q = mix(q, mix(wood, gold, clamp01(0.34 + noise(x / 95.0, 7.0, z / 95.0, 61) * 0.9)), t * 0.78);
        q = mix(q, rock, clamp01(smooth(0.80, 0.62, ny) * 0.7 + smooth(250.0, 420.0, y) * 0.8));
        if y > 380.0 {
            q = mix(q, snow, smooth(380.0, 500.0, y));
        }
        let l = 0.80 + 0.62 * (-0.55 * nx + 0.62 * ny - 0.56 * nz) + noise(x * 1.3, 3.0, z * 1.3, 9) * 0.045;
        q = if l > 1.0 { q.map(|v| v * (1.0 + (l - 1.0) * 0.62)) } else { mix(shade, q, clamp(l, 0.3, 1.0)) };
        let ink = Ink(q.map(|v| v as f32), 1.0);
        let p = poly(&[a, b, d].map(|p| s.at(p[0], p[2])), true);
        // обводка своим цветом закрывает щели между гранями
        c.fill(&p, ink);
        c.draw(&p, *Stroke::new(1.0).join(Join::Round), ink);
    };
    for j in j0..j1 {
        for i in i0..i1 {
            let at = |i: i32, j: i32| nodes[(j - j0) as usize * wide + (i - i0) as usize];
            let (a, b, d, e) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            if (i + j) & 1 != 0 {
                tri(a, b, d);
                tri(a, d, e);
            } else {
                tri(a, b, e);
                tri(b, d, e);
            }
        }
    }
}

fn trees(c: &mut Canvas, s: &Scale, woods: &Woods) {
    for (&(b, a), &n) in &woods.0 {
        let (a, b) = (a as f64, b as f64);
        let mut i = 0.0;
        while i < (n as f64 / 4.0).min(5.0) {
            let h = noise(a * 5.3 + i * 9.1, 1.0, b * 4.7 + i, 3);
            let h2 = noise(a * 3.3 + i * 4.1, 5.0, b * 6.1 + i * 7.0, 3);
            let [x, z] = s.at((a + 0.5 + h * 0.62) * CELL, (b + 0.5 + h2 * 0.62) * CELL);
            let q = ((4.6 + 2.0 * h2) * s.u) as f32;
            c.fill(&poly(&[[x - q * 0.5, z], [x + q * 0.95, z + q * 0.2], [x + q * 0.45, z]], true), rgba(48.0, 40.0, 44.0, 0.30));
            let ink = match (noise(a / 2.2, 7.0, b / 2.2, 61) > 0.12, h) {
                (true, h) if h > 0.0 => hex(0xc8832c),
                (true, _) => hex(0xdfa13b),
                (false, h) if h > 0.1 => hex(0x5a6636),
                _ => hex(0x6d7a3d),
            };
            c.fill(&poly(&[[x - q * 0.52, z], [x, z - q * 1.75], [x + q * 0.52, z]], true), ink);
            i += 1.0;
        }
    }
}

fn water(c: &mut Canvas, s: &Scale) {
    let river = |g: f64| {
        let (mut up, mut down) = (Vec::new(), Vec::new());
        let mut x = VIEW[0] - 260.0;
        while x <= VIEW[1] + 260.0 {
            let t = (river_z(x + 2.0) - river_z(x - 2.0)) / 4.0;
            let (l, w) = (1.0f64.hypot(t), river_w(x) + g);
            up.push(s.at(x + t / l * w, river_z(x) - w / l));
            down.push(s.at(x - t / l * w, river_z(x) + w / l));
            x += 9.0;
        }
        up.extend(down.into_iter().rev());
        poly(&up, true)
    };
    let lake = |g: f64| {
        let p: Vec<_> = (0..90).map(|i| i as f64 / 90.0 * TAU).map(|a| (a, lake_r(a) * (1.0 + g / 180.0))).map(|(a, q)| s.at(LAKE.x + a.cos() * LAKE.rx * q, LAKE.z + a.sin() * LAKE.rz * q)).collect();
        poly(&p, true)
    };
    let (sand, deep, open) = (rgba(232.0, 208.0, 170.0, 0.75), hex(0x3f7f8b), hex(0x69a9b0));
    for (p, ink) in [(river(9.0), sand), (river(2.0), deep), (river(-4.0), open), (lake(9.0), sand), (lake(2.0), deep), (lake(-18.0), open), (lake(-52.0), hex(0x57979f))] {
        c.fill(&p, ink);
    }
}

fn roads(c: &mut Canvas, s: &Scale, map: &Map) {
    let wl = s.u.max(0.7) as f32;
    let path = |r: &Road| {
        let mut p: Vec<_> = (0..r.n).step_by(3).map(|i| s.at(r.x[i] as f64, r.z[i] as f64)).collect();
        if !r.closed {
            p.push(s.at(r.x[r.n - 1] as f64, r.z[r.n - 1] as f64));
        }
        poly(&p, r.closed)
    };
    let all: Vec<(Path, &Line)> = map.roads.iter().rev().map(|r| (path(r), line_of(r))).collect();
    for (p, l) in &all {
        let (w, ink) = if l.dash.is_some() { (3.4, rgba(248.0, 232.0, 204.0, 0.86)) } else { (4.6, rgba(42.0, 30.0, 38.0, 0.88)) };
        c.round(p, (l.w + w) * wl, ink);
    }
    for (p, l) in &all {
        match l.dash {
            Some(d) => c.dashed(p, l.w * wl, &d.map(|v| v * wl), Cap::Butt, l.ink),
            None => c.round(p, l.w * wl, l.ink),
        }
    }
    // осевая тракта
    if let Some((p, _)) = all.last() {
        c.dashed(p, 1.6 * wl, &[9.0 * wl, 7.0 * wl], Cap::Butt, rgba(120.0, 64.0, 20.0, 0.8));
    }
}

/// Мазок значка: путь SVG в круге радиусом 1.
#[derive(Deserialize)]
struct Mark {
    t: String,
    d: String,
    #[serde(default)]
    w: f32,
    #[serde(default)]
    cap: String,
}
pub struct Marks(HashMap<String, Vec<Mark>>);
impl Marks {
    pub fn load() -> Marks {
        Marks(serde_json::from_str(include_str!("../data/icons.json")).expect("icons.json"))
    }
    fn draw(&self, c: &mut Canvas, kind: &str, x: f32, y: f32, k: f32, ink: Ink) {
        let was = c.t;
        c.t = then(&Transform::new(k, 0.0, 0.0, k, x, y), &was);
        for m in &self.0[kind] {
            match m.t.as_str() {
                "stroke" => c.draw(m.d.as_str(), *Stroke::new(m.w).cap(if m.cap == "round" { Cap::Round } else { Cap::Butt }), ink),
                "fill-evenodd" => c.draw(m.d.as_str(), Fill::EvenOdd, ink),
                _ => c.draw(m.d.as_str(), Fill::NonZero, ink),
            }
        }
        c.t = was;
    }
}

/// Занятые места и точки дорог: подписи их обходят.
struct Room {
    taken: Vec<[f32; 4]>,
    dots: Vec<[f32; 2]>,
    u: f32,
}
impl Room {
    fn hit(&self, b: &[f32; 4]) -> bool {
        self.taken.iter().any(|t| b[0] < t[2] && b[2] > t[0] && b[1] < t[3] && b[3] > t[1])
    }
    /// Сколько точек дорог под повёрнутой подписью.
    fn over(&self, cx: f32, cy: f32, angle: f32, w: f32, h: f32) -> usize {
        let (s, k) = angle.sin_cos();
        let near = |p: &&[f32; 2]| {
            let (a, b) = (p[0] - cx, p[1] - cy);
            (a * k + b * s).abs() < w / 2.0 + 4.0 * self.u && (b * k - a * s).abs() < h / 2.0 + 4.0 * self.u
        };
        self.dots.iter().filter(near).count()
    }
}

fn names(c: &mut Canvas, s: &Scale, map: &Map, places: &[Place], face: &Face) {
    let u = s.u as f32;
    let marks = Marks::load();
    let r = 15.0 * u;
    let wide = c.w as f32;
    let shown: Vec<&Place> = places.iter().filter(|p| marks.0.contains_key(&p.kind)).collect();
    let mut room = Room { taken: Vec::new(), dots: Vec::new(), u };
    for p in &shown {
        let [x, y] = s.at(p.x, p.z);
        room.taken.push([x - r, y - r, x + r, y + r]);
    }
    // угол легенды
    room.taken.push([0.0, 0.0, 370.0 * u, 310.0 * u]);
    room.dots = map.roads.iter().flat_map(|r| (0..r.n).step_by(5).map(|i| s.at(r.x[i] as f64, r.z[i] as f64))).collect();
    let plain = |px: f32, ink: Ink, align: Align| Letter { px, weight: 500.0, slant: false, ink, halo: Some((px * 0.26, HALO)), align };

    for p in shown {
        let [x, y] = s.at(p.x, p.z);
        c.circle(x + 1.5 * u, y + 2.5 * u, r, rgba(42.0, 30.0, 38.0, 0.35));
        c.circle(x, y, r, hex(0xf8efe2));
        c.ring(x, y, r, 2.2 * u, DARK);
        let ink = match p.kind.as_str() {
            "spring" | "ford" | "fish" => hex(0x2f7683),
            "honey" => hex(0xc97a12),
            _ => hex(0xb5371c),
        };
        marks.draw(c, &p.kind, x, y, r * 0.86, ink);
        let px = if p.kind == "village" || p.kind == "pass" { 25.0 } else { 20.0 } * u;
        let (w, h) = (face.width(&p.name, px, 500.0), px * 1.05);
        let (side, corner, low) = (r + 6.0 * u, r + 2.0 * u, r + 4.0 * u);
        let tries = [
            (side, 0.0, Align::Left),
            (-side, 0.0, Align::Right),
            (0.0, -r - h * 0.62, Align::Center),
            (0.0, r + h * 0.66, Align::Center),
            (corner, -corner, Align::Left),
            (corner, low, Align::Left),
            (-corner, -corner, Align::Right),
            (-corner, low, Align::Right),
        ];
        let mut best: Option<(f32, f32, Align, [f32; 4], usize)> = None;
        for (dx, dy, al) in tries {
            let left = x + dx - match al {
                Align::Left => 0.0,
                Align::Right => w,
                Align::Center => w / 2.0,
            };
            let b = [left - 3.0 * u, y + dy - h / 2.0, left + w + 3.0 * u, y + dy + h / 2.0];
            if room.hit(&b) || b[0] <= 0.0 || b[2] >= wide {
                continue;
            }
            let n = room.over((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0, 0.0, w, h * 0.7);
            if best.as_ref().is_none_or(|q| n < q.4) {
                best = Some((dx, dy, al, b, n));
            }
            if n == 0 {
                break;
            }
        }
        let (dx, dy, al, b, _) = best.unwrap_or((side, 0.0, Align::Left, [0.0; 4], 0));
        room.taken.push(b);
        c.text(face, &p.name, x + dx, y + dy, plain(px, DARK, al));
    }
    if let Some(p) = places.iter().find(|p| p.kind == "lake") {
        let [x, y] = s.at(p.x, p.z);
        c.text(face, "Озеро", x, y, Letter { px: 27.0 * u, weight: 500.0, slant: true, ink: rgba(240.0, 250.0, 250.0, 0.95), halo: None, align: Align::Center });
    }
    for p in places.iter().filter(|p| p.kind == "grove") {
        let px = 19.0 * u;
        let ([x, mut y], w) = (s.at(p.x, p.z), face.line(&p.name, px, 400.0, true).w);
        for dy in [0.0, -34.0, 34.0, -66.0, 66.0, 98.0] {
            let b = [x - w / 2.0, y + dy * u - px * 0.6, x + w / 2.0, y + dy * u + px * 0.6];
            if !room.hit(&b) {
                y += dy * u;
                room.taken.push(b);
                break;
            }
        }
        c.text(face, &p.name, x, y, Letter { px, weight: 400.0, slant: true, ink: hex(0xfbf0d6), halo: Some((4.5 * u, rgba(42.0, 34.0, 30.0, 0.55))), align: Align::Center });
    }

    // имена дорог идут вдоль линии
    const RING: [f64; 12] = [0.2, 0.22, 0.24, 0.27, 0.34, 0.6, 0.65, 0.68, 0.7, 0.72, 0.86, 0.9];
    const OPEN: [f64; 19] = [0.5, 0.46, 0.54, 0.42, 0.58, 0.38, 0.62, 0.34, 0.66, 0.3, 0.7, 0.26, 0.74, 0.22, 0.78, 0.18, 0.82, 0.14, 0.86];
    for road in &map.roads {
        let px = if road.kind.rank < 2 { 18.0 } else { 16.0 } * u;
        let w = face.width(&road.name, px, 500.0);
        let mut left = if road.closed { 2 } else { 1 };
        for &t in if road.closed { &RING[..] } else { &OPEN[..] } {
            if left == 0 {
                break;
            }
            let at = |d: f64| map.at(road.index, t * road.len + d, 0.0);
            let (a, e, g) = (at(0.0), at(40.0), at(-40.0));
            let mut angle = (e.z - g.z).atan2(e.x - g.x);
            if angle.abs() > PI / 2.0 {
                angle -= angle.signum() * PI;
            }
            let angle = angle as f32;
            let (sn, cs) = angle.sin_cos();
            for sd in [-1.0, 1.0] {
                let [x, y] = s.at(a.x, a.z);
                let (cx, cy) = (x - sn * 19.0 * u * sd, y + cs * 19.0 * u * sd);
                let (hw, hh) = (cs.abs() * w / 2.0 + 6.0 * u, sn.abs() * w / 2.0 + 9.0 * u);
                let b = [cx - hw, cy - hh, cx + hw, cy + hh];
                if room.hit(&b) || room.over(cx, cy, angle, w, px) > 0 {
                    continue;
                }
                room.taken.push(b);
                c.text_turned(face, &road.name, cx, cy, angle, plain(px, hex(0x5a2c14), Align::Center));
                left -= 1;
                break;
            }
        }
    }
}

/// «12,4 км»
pub fn km(m: f64) -> String {
    format!("{:.1} км", m / 1000.0).replace('.', ",")
}

fn legend(c: &mut Canvas, s: &Scale, map: &Map, face: &Face) {
    let u = s.u as f32;
    let (x, y, w, h) = (28.0 * u, 28.0 * u, 330.0 * u, 275.0 * u);
    c.rect(x, y, w, h, rgba(248.0, 239.0, 226.0, 0.93));
    c.draw(&poly(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], true), Stroke::new(2.0 * u), DARK);
    let text = |px: f32, weight: f32, align: Align| Letter { px: px * u, weight, slant: false, ink: DARK, halo: None, align };
    c.text(face, "Дороги", x + 20.0 * u, y + 30.0 * u, text(24.0, 500.0, Align::Left));
    for (i, l) in LINES.iter().enumerate() {
        let ly = y + (66.0 + i as f32 * 31.0) * u;
        let own = || map.roads.iter().filter(|r| r.kind.rank as usize == i);
        let bar = poly(&[[x + 20.0 * u, ly], [x + 78.0 * u, ly]], false);
        match l.dash {
            Some(d) => c.dashed(&bar, l.w * u, &d.map(|v| v * u), Cap::Butt, l.ink),
            None => {
                c.draw(&bar, Stroke::new((l.w + 4.0) * u), DARK);
                c.draw(&bar, Stroke::new(l.w * u), l.ink);
            }
        }
        if let Some(r) = own().next() {
            c.text(face, &r.kind.label, x + 92.0 * u, ly, text(20.0, 400.0, Align::Left));
        }
        c.text(face, &km(own().map(|r| r.len).sum()), x + w - 16.0 * u, ly, text(20.0, 400.0, Align::Right));
    }
    let (by, bl) = (y + h - 32.0 * u, (500.0 * s.k) as f32);
    c.rect(x + 20.0 * u, by, bl, 3.0 * u, DARK);
    c.rect(x + 20.0 * u, by - 6.0 * u, 2.5 * u, 9.0 * u, DARK);
    c.rect(x + 20.0 * u + bl - 2.5 * u, by - 6.0 * u, 2.5 * u, 9.0 * u, DARK);
    c.text(face, "500 м", x + 30.0 * u + bl, by, text(17.0, 400.0, Align::Left));
}

/// Всё, что не движется.
pub fn draw(w: u32, h: u32, map: &Map, places: &[Place], woods: &Woods, face: &Face) -> Canvas {
    let s = Scale::new(w, h);
    let mut c = Canvas::new(w, h);
    c.flood(hex(0x8a7f5a));
    relief(&mut c, &s, map, woods);
    trees(&mut c, &s, woods);
    water(&mut c, &s);
    roads(&mut c, &s, map);
    names(&mut c, &s, map, places, face);
    legend(&mut c, &s, map, face);
    c
}

/// Точка стоящей машины или прицепа поверх карты.
pub fn dot(c: &mut Canvas, s: &Scale, at: [f64; 2], ink: Ink) {
    let ([x, y], u) = (s.at(at[0], at[1]), s.u as f32);
    c.circle(x, y, 3.4 * u, ink);
    c.ring(x, y, 3.4 * u, 1.2 * u, rgba(20.0, 17.0, 24.0, 0.8));
}
/// Машина стрелкой.
pub fn arrow(c: &mut Canvas, s: &Scale, at: [f64; 2], dir: [f64; 2], ink: Ink) {
    let ([x, y], u) = (s.at(at[0], at[1]), s.u as f32);
    let (sn, cs) = (dir[1].atan2(dir[0]) as f32).sin_cos();
    let p = poly(&[[20.0, 0.0], [-13.0, -13.0], [-7.0, 0.0], [-13.0, 13.0]].map(|p: [f32; 2]| [x + (p[0] * cs - p[1] * sn) * u, y + (p[0] * sn + p[1] * cs) * u]), true);
    c.round(&p, 7.0 * u, hex(0xffffff));
    c.fill(&p, ink);
}
