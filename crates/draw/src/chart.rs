//! Карта вокруг машины: полтора километра в окошке, север вверху. Перенос `drawChart` и `drawMap` из ui.js.
use crate::{
    canvas::{Canvas, hex, poly, rgba},
    dash::AMBER,
    world::{Place, line_of},
};
use sputnik_core::{
    land::{LAKE, lake_r, river_z},
    map::Map,
};
use std::f64::consts::TAU;
use swash::zeno::{Cap, Fill};

pub const W: f32 = 236.0;
pub const H: f32 = 204.0;
/// Единиц интерфейса на метр.
const K: f64 = 0.155;
const X0: f64 = -2100.0;
const Z0: f64 = -1150.0;
const SPAN: [f64; 2] = [4200.0, 2200.0];

/// Готовая картинка всей местности, `scale` точек на единицу интерфейса.
pub struct Chart {
    scale: f64,
    all: Canvas,
    /// Окошко и его края: непрозрачность 0..256.
    size: [u32; 2],
    edge: Vec<u16>,
}

impl Chart {
    /// `w`, `h`: окошко в точках экрана.
    pub fn new(map: &Map, places: &[Place], w: u32, h: u32, scale: f32) -> Chart {
        let q = scale as f64;
        let mut c = Canvas::new((SPAN[0] * K * q).round() as u32, (SPAN[1] * K * q).round() as u32);
        c.t = swash::zeno::Transform::scale(scale, scale);
        let at = |x: f64, z: f64| [((x - X0) * K) as f32, ((z - Z0) * K) as f32];
        let (dark, water) = (rgba(18.0, 15.0, 22.0, 0.42), hex(0x7fbecb));
        let river = poly(&(-115..=115).map(|i| i as f64 * 20.0).map(|x| at(x, river_z(x))).collect::<Vec<_>>(), false);
        c.round(&river, 5.5, dark);
        c.round(&river, 3.6, water);
        let lake: Vec<_> = (0..60).map(|i| i as f64 / 60.0 * TAU).map(|a| (a, lake_r(a))).map(|(a, q)| at(LAKE.x + a.cos() * LAKE.rx * q, LAKE.z + a.sin() * LAKE.rz * q)).collect();
        let lake = poly(&lake, true);
        c.round(&lake, 2.5, dark);
        c.draw(&lake, Fill::NonZero, water);
        let roads: Vec<_> = map
            .roads
            .iter()
            .rev()
            .map(|r| {
                let mut p: Vec<_> = (0..r.n).step_by(4).map(|i| at(r.x[i] as f64, r.z[i] as f64)).collect();
                let last = if r.closed { 0 } else { r.n - 1 };
                p.push(at(r.x[last] as f64, r.z[last] as f64));
                (poly(&p, false), line_of(r))
            })
            .collect();
        for (p, l) in &roads {
            c.round(p, l.w * 0.52 + 3.0, rgba(18.0, 15.0, 22.0, 0.80));
        }
        for (p, l) in &roads {
            match l.dash {
                Some(d) => c.dashed(p, l.w * 0.52, &d.map(|v| v * 0.45), Cap::Round, hex(0xe2a877)),
                None => c.round(p, l.w * 0.52, l.ink),
            }
        }
        for p in places.iter().filter(|p| p.kind != "grove" && p.kind != "lake") {
            let [x, y] = at(p.x, p.z);
            c.circle(x, y, 5.2, rgba(18.0, 15.0, 22.0, 0.85));
            c.circle(x, y, 3.0, AMBER);
        }
        // края окошка растворяются по кругу
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let edge = (0..w * h).map(|i| ((i % w) as f32 + 0.5 - cx, (i / w) as f32 + 0.5 - cy)).map(|(x, y)| ((1.0 - ((x.hypot(y) / cy - 0.72) / 0.28).clamp(0.0, 1.0)) * 256.0).round() as u16).collect();
        Chart { scale: q, all: c, size: [w, h], edge }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Окошко вокруг машины. `dir` направление машины, `other` ближайшая чужая.
    pub fn around(&self, at: [f64; 2], dir: [f64; 2], other: Option<[f64; 2]>) -> Canvas {
        let [w, h] = self.size;
        let mut c = Canvas::scaled(w, h, self.scale as f32);
        c.flood(rgba(28.0, 24.0, 32.0, 0.46));
        // картинка со сдвигом на доли точки
        let q = self.scale;
        let (ox, oy) = ((at[0] - X0) * K * q - w as f64 / 2.0, (at[1] - Z0) * K * q - h as f64 / 2.0);
        let (ix, iy) = (ox.floor() as i64, oy.floor() as i64);
        let (fx, fy) = (((ox - ox.floor()) * 256.0) as u32, ((oy - oy.floor()) * 256.0) as u32);
        let k = [(256 - fx) * (256 - fy), fx * (256 - fy), (256 - fx) * fy, fx * fy];
        let (aw, ah) = (self.all.w as i64, self.all.h as i64);
        let get = |x: i64, y: i64| if x >= 0 && y >= 0 && x < aw && y < ah { self.all.px[(y * aw + x) as usize] } else { [0; 4] };
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let i = (y * w as i64 + x) as usize;
                if self.edge[i] == 0 {
                    continue;
                }
                let (u, v) = (x + ix, y + iy);
                let near = [get(u, v), get(u + 1, v), get(u, v + 1), get(u + 1, v + 1)];
                if near.iter().all(|p| p[3] == 0) {
                    continue;
                }
                let s: [u32; 4] = std::array::from_fn(|j| (0..4).map(|n| near[n][j] as u32 * k[n]).sum::<u32>() + 32768 >> 16);
                let d = &mut c.px[i];
                *d = std::array::from_fn(|j| (s[j] + (d[j] as u32 * (255 - s[3]) + 127) / 255).min(255) as u8);
            }
        }
        let mid = [w as f32 / q as f32 / 2.0, h as f32 / q as f32 / 2.0];
        if let Some(o) = other {
            let (x, y) = (((o[0] - at[0]) * K) as f32, ((o[1] - at[1]) * K) as f32);
            if x.abs() < mid[0] && y.abs() < mid[1] {
                c.circle(mid[0] + x, mid[1] + y, 6.4, rgba(18.0, 15.0, 22.0, 0.9));
                c.circle(mid[0] + x, mid[1] + y, 4.4, hex(0xe0453a));
            }
        }
        let (s, k) = (dir[1].atan2(dir[0]) as f32).sin_cos();
        let me = poly(&[[13.0, 0.0], [-8.0, -8.5], [-4.5, 0.0], [-8.0, 8.5]].map(|p: [f32; 2]| [mid[0] + p[0] * k - p[1] * s, mid[1] + p[0] * s + p[1] * k]), true);
        c.round(&me, 5.0, rgba(18.0, 15.0, 22.0, 0.95));
        c.fill(&me, hex(0x7fb0ff));
        for (p, e) in c.px.iter_mut().zip(&self.edge) {
            if *e < 256 {
                *p = p.map(|v| (v as u32 * *e as u32 + 128 >> 8) as u8);
            }
        }
        c
    }
}
