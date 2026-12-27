//! Где растёт трава: `lawn.js`. Квадраты 12 м, у каждого своё зерно, поэтому трава всегда одна и та же.
use crate::{
    kit::{Rand, noise},
    land::{shore, water_at},
    map::{Map, Surface},
};
use serde::Deserialize;
use std::{collections::HashMap, fs, io, path::Path};

/// Сторона квадрата, м.
pub const S: f64 = 12.0;
/// Во сколько раз гуще густой ковёр.
const THICK: f64 = 7.0;
/// (сколько видов, размер): луг, сухая, ромашки, кипрей, крупный луг
const KINDS: [(usize, f64); 5] = [(4, 1.0), (3, 0.9), (2, 0.9), (2, 0.8), (1, 1.3)];
/// Картинка каждого вида: крупный луг рисуется той же, что обычный.
const CARD: [u8; 5] = [0, 1, 2, 3, 0];

/// Один куст. Его номер в квадрате это ранг: где травы нужно меньше, лишние сжимаются в ноль. Порядок менять нельзя.
#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub pos: [f64; 3],
    pub card: u8,
    /// Какой из двенадцати кустов стоит здесь в режиме «Травинками».
    pub kind: u8,
    /// (cos, sin) поворота, умноженные на размер по горизонтали
    pub turn: [f64; 2],
    pub size: f64,
    pub tint: f64,
}

/// Где трава не растёт.
#[derive(Deserialize, Clone, Default, Debug)]
pub struct Bans {
    /// x, z, радиус
    pub keep: Vec<[f64; 3]>,
    /// x, z, cos, sin, половина длины, половина ширины
    pub floors: Vec<Vec<f64>>,
}

pub struct Lawn {
    keep: HashMap<(i64, i64), Vec<[f64; 3]>>,
    floors: Vec<Vec<f64>>,
    pub density: f64,
}

struct Soil {
    ok: bool,
    h: f64,
    e: f64,
    rank: u8,
    lane: f64,
}

impl Lawn {
    pub fn load(assets: &Path) -> io::Result<Lawn> {
        let bans: Bans = serde_json::from_slice(&fs::read(assets.join("world/cards.json"))?)?;
        Ok(Lawn::new(bans))
    }
    pub fn new(bans: Bans) -> Lawn {
        let mut keep: HashMap<(i64, i64), Vec<[f64; 3]>> = HashMap::new();
        for k in bans.keep {
            let (c, d) = ((k[0] / 24.0).floor() as i64, (k[1] / 24.0).floor() as i64);
            for (a, b) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                keep.entry((c + a, d + b)).or_default().push(k);
            }
        }
        Lawn { keep, floors: bans.floors, density: 1.5 }
    }

    /// Можно ли расти в точке и какая там высота.
    fn soil(&self, map: &Map, x: f64, z: f64, keep: &[[f64; 3]], floors: &[&Vec<f64>]) -> Soil {
        let near = map.road(x, z, None, None);
        let d = map.drive(x, z);
        let mut o = Soil { ok: false, h: d.h, e: 1e9, rank: 9, lane: 0.0 };
        if let Some(q) = &near {
            (o.e, o.rank) = (q.e, map.roads[q.road].kind.rank);
            // полоса между колеями
            if q.e < 0.1 && o.rank > 2 && q.d.abs() < 0.34 {
                o.lane = if o.rank > 3 { 0.95 } else { 0.6 };
                o.ok = true;
                return o;
            }
        }
        if o.e < if o.rank < 3 { 1.0 } else { 0.25 } || d.surface != Surface::Grass {
            return o;
        }
        let g = |x: f64, z: f64| map.ground(x, z);
        let (sx, sz) = (g(x + 1.6, z) - g(x - 1.6, z), g(x, z + 1.6) - g(x, z - 1.6));
        if sx.hypot(sz) / 3.2 > 0.64 || o.h > 440.0 + 30.0 * noise(x / 60.0, 3.0, z / 60.0, 21) || (shore(x, z) < 13.0 && o.h - water_at(x, z) < 1.1) {
            return o;
        }
        if keep.iter().any(|k| (k[0] - x).hypot(k[1] - z) < k[2] * 0.55) {
            return o;
        }
        o.ok = !floors.iter().any(|f| {
            let (dx, dz) = (x - f[0], z - f[1]);
            (dx * f[2] - dz * f[3]).abs() < f[4] && (dx * f[3] + dz * f[2]).abs() < f[5]
        });
        o
    }

    /// Квадрат (i, j). `dense`: густой ковёр вблизи.
    pub fn cell(&self, map: &Map, i: i64, j: i64, dense: bool) -> Vec<Plant> {
        let mut r = Rand::new(format!("g{i}/{j}"));
        let n = (S * S * self.density * if dense { THICK } else { 1.0 }).round() as usize;
        let (cx, cz) = ((i as f64 + 0.5) * S, (j as f64 + 0.5) * S);
        let none = Vec::new();
        let keep = self.keep.get(&((cx / 24.0).floor() as i64, (cz / 24.0).floor() as i64)).unwrap_or(&none);
        let floors: Vec<&Vec<f64>> = self.floors.iter().filter(|f| (f[0] - cx).abs() < 22.0 && (f[1] - cz).abs() < 22.0).collect();
        // густая трава спрашивает землю раз в метр, между точками сама считает среднее
        const N: usize = S as usize + 1;
        let mut grid: Vec<(u8, f64, f64)> = Vec::new();
        if dense {
            for b in 0..N {
                for a in 0..N {
                    let q = self.soil(map, i as f64 * S + a as f64, j as f64 * S + b as f64, keep, &floors);
                    grid.push((if !q.ok { 0 } else if q.lane > 0.0 { 2 } else { 1 }, q.h as f32 as f64, q.e as f32 as f64));
                }
            }
        }
        let mut out = Vec::new();
        for _ in 0..n {
            let (u, v) = (r.next(), r.next());
            let (x, z) = ((i as f64 + u) * S, (j as f64 + v) * S);
            let mut lane = false;
            let (h, e): (f64, f64);
            if dense {
                let (a, b) = ((u * S).floor().min(S - 1.0), (v * S).floor().min(S - 1.0));
                let (fx, fz) = (u * S - a, v * S - b);
                let o = b as usize * N + a as usize;
                let near = o + usize::from(fx > 0.5) + if fz > 0.5 { N } else { 0 };
                let all = [o, o + 1, o + N, o + N + 1].iter().all(|k| grid[*k].0 > 0);
                if grid[near].0 == 0 || (!all && r.next() < 0.45) {
                    continue;
                }
                lane = grid[near].0 == 2;
                if lane && r.next() < 0.5 {
                    continue;
                }
                let m = |f: &dyn Fn(usize) -> f64| (f(o) * (1.0 - fx) + f(o + 1) * fx) * (1.0 - fz) + (f(o + N) * (1.0 - fx) + f(o + N + 1) * fx) * fz;
                h = if all { m(&|k| grid[k].1) } else { grid[near].1 };
                e = m(&|k| grid[k].2).min(200.0);
            } else {
                let q = self.soil(map, x, z, keep, &floors);
                if !q.ok {
                    continue;
                }
                if q.lane > 0.0 {
                    if r.next() > q.lane {
                        continue;
                    }
                    lane = true;
                } else if q.e < 1.0 + r.next() * 1.3 && q.rank < 3 {
                    continue;
                }
                (h, e) = (q.h, q.e);
            }
            let f = noise(x / 9.0, 1.0, z / 9.0, 31);
            let g2 = noise(x / 17.0, 2.0, z / 17.0, 32);
            let t = r.next();
            let far = e + 5.4;
            // поляны
            if noise(x / 5.0, 4.0, z / 5.0, 9) < if dense { -0.80 } else { -0.45 } && far > 9.0 {
                continue;
            }
            let mut g = usize::from(f <= 0.12);
            if g2 > 0.30 && t < 0.35 {
                g = 2;
            } else if g2 < -0.34 && t < 0.30 && far > 7.0 {
                g = 3;
            } else if t > 0.93 {
                g = 4;
            }
            // вариант вида: на карточках они одинаковые
            let first: usize = KINDS[..g].iter().map(|k| k.0).sum();
            let kind = first + (r.next() * KINDS[g].0 as f64).floor() as usize;
            let size = KINDS[g].1 * r.f(0.7, 1.25) * if lane { 0.42 } else if far < 8.0 { 0.72 } else { 1.0 };
            let a = r.f(0.0, 6.283);
            let k = size * 1.15;
            out.push(Plant { pos: [x, h - 0.03, z], card: CARD[g], kind: kind as u8, turn: [a.cos() * k, a.sin() * k], size, tint: r.f(0.82, 1.14) });
        }
        out
    }
}
