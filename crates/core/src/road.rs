//! Дороги числами из `world/roads.json`. Нужны, пока `buildMap()` не перенесён.
use crate::kit::{clamp, lerp};
use serde::Deserialize;
use std::{fs, io, path::Path};

#[derive(Deserialize, Clone, Debug)]
pub struct Road {
    pub id: String,
    pub name: String,
    pub rank: u8,
    pub closed: bool,
    pub half: f64,
    pub shoulder: f64,
    pub lane: f64,
    pub n: usize,
    /// Метров между отсчётами.
    pub ds: f64,
    pub len: f64,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    pub tx: Vec<f64>,
    pub tz: Vec<f64>,
    pub bank: Vec<f64>,
}

/// Точка на полотне: место и направление дороги.
#[derive(Clone, Copy, Debug)]
pub struct OnRoad {
    pub pos: [f64; 3],
    pub dir: [f64; 2],
}

impl Road {
    pub fn load_all(assets: &Path) -> io::Result<Vec<Road>> {
        Ok(serde_json::from_slice(&fs::read(assets.join("world/roads.json"))?)?)
    }

    /// `r.at(s, d)` из map.js без стыков с другими дорогами: s метров вдоль, d вправо от середины.
    pub fn at(&self, s: f64, d: f64) -> OnRoad {
        let u = if self.closed { (s / self.ds).rem_euclid(self.n as f64) } else { (s / self.ds).clamp(0.0, self.n as f64 - 1.0001) };
        let i = (u.floor() as usize).min(self.n - 1);
        let j = if self.closed { (i + 1) % self.n } else { (i + 1).min(self.n - 1) };
        let mix = |a: &[f64]| lerp(a[i], a[j], u - i as f64);
        let (tx, tz) = (mix(&self.tx), mix(&self.tz));
        let l = tx.hypot(tz).max(1e-9);
        let (tx, tz) = (tx / l, tz / l);
        let a = d.abs();
        let edge = if a > self.half { (a.min(self.shoulder + 0.6) - self.half) * 0.055 } else { 0.0 };
        let y = mix(&self.y) - mix(&self.bank) * clamp(d, -self.shoulder, self.shoulder) - 0.012 * a.min(self.half) - edge;
        OnRoad { pos: [mix(&self.x) - tz * d, y, mix(&self.z) + tx * d], dir: [tx, tz] }
    }
}
