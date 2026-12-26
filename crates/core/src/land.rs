//! Вода: река, озеро, берег. Первая часть `game/src/map.js`, перенесена как образец.
//! Дальше по этому же приёму: `base()`, `buildMap()`, `ground()`, `drive()`. Эталон для них уже лежит в tests/golden/map.json.
use crate::kit::{lerp, smooth};
use std::f64::consts::PI;

pub fn river_z(x: f64) -> f64 {
    58.0 * (x / 260.0).sin() + 34.0 * (x / 110.0 + 1.0).sin() + 14.0 * (x / 47.0 + 2.0).sin()
}
pub fn water_y(x: f64) -> f64 {
    5.0 - x * 0.0032
}
/// Половина ширины реки.
pub fn river_w(x: f64) -> f64 {
    11.0 + 3.5 * (x / 83.0 + 1.0).sin() + 2.0 * (x / 31.0).sin()
}
/// Расстояние до середины реки, минус на северном берегу. Вдали изгибы сглаживаются.
pub fn river_d(x: f64, z: f64) -> f64 {
    let g = (river_z(x + 2.0) - river_z(x - 2.0)) / 4.0;
    let zr = river_z(x);
    let f = smooth(60.0, 420.0, (z - zr).abs());
    (z - zr * (1.0 - 0.75 * f)) * lerp(1.0 / (1.0 + g * g).sqrt(), 1.0, f)
}

pub struct Lake {
    pub x: f64,
    pub z: f64,
    pub rx: f64,
    pub rz: f64,
    pub y: f64,
}
pub const LAKE: Lake = Lake { x: 1180.0, z: 470.0, rx: 245.0, rz: 142.0, y: 26.0 };

/// Очертание озера по углу.
pub fn lake_r(a: f64) -> f64 {
    1.0 + 0.10 * (3.0 * a + 1.0).sin() + 0.055 * (5.0 * a + 2.0).sin()
}
/// Примерно метры до берега озера, в воде минус.
pub fn lake_d(x: f64, z: f64) -> f64 {
    let (u, v) = ((x - LAKE.x) / LAKE.rx, (z - LAKE.z) / LAKE.rz);
    let e = u.hypot(v);
    if e > 5.0 {
        return 900.0;
    }
    (e / lake_r(v.atan2(u)) - 1.0) * 180.0
}
/// Уровень ближайшей воды.
pub fn water_at(x: f64, z: f64) -> f64 {
    if lake_d(x, z) < 60.0 { LAKE.y } else { water_y(x) }
}
/// Метры до ближайшего берега, в воде минус.
pub fn shore(x: f64, z: f64) -> f64 {
    lake_d(x, z).min(river_d(x, z).abs() - river_w(x))
}
pub const TAU: f64 = 2.0 * PI;
