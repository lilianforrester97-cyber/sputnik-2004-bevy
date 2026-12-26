//! Время суток в меню: дуга солнца, точку на ней тащат. Перенос `sky` и `place` из ui.js.
use crate::{
    Face, Ink,
    canvas::{Align, Canvas, Letter, hex, poly},
    dash::AMBER,
};
use swash::zeno::Stroke;

pub const W: f32 = 760.0;
pub const H: f32 = 118.0;
/// Запас по бокам: у краёв точка с кольцом выходит за поле.
pub const PAD: f32 = 20.0;
const DAY: [f32; 2] = [6.5, 18.5];

/// Высота точки над часами `t`.
pub fn height(t: f32) -> f32 {
    62.0 - ((t - 6.5) / 12.0 * std::f32::consts::PI).sin() * 34.0
}
/// Часы под курсором: `x` от 0 до 1 вдоль поля без запаса, шаг четверть часа.
pub fn hour(x: f32) -> f64 {
    let t = (x.clamp(0.0, 1.0) as f64 * 24.0 * 4.0).round() / 4.0;
    if t >= 24.0 { 23.99 } else { t }
}
/// Соседняя четверть часа, для стрелок и геймпада.
pub fn nudge(t: f64, d: f64) -> f64 {
    let t = ((t * 4.0).round() + d).clamp(0.0, 96.0) / 4.0;
    if t >= 24.0 { 23.99 } else { t }
}
/// «07:12»
pub fn clock(h: f64) -> String {
    let m = (h.rem_euclid(24.0) * 60.0 + 1e-6).floor() as i32 % 1440;
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn draw(w: u32, h: u32, scale: f32, time: f32, ring: bool, face: &Face) -> Canvas {
    let ink = |a: f32| Ink(hex(0xf6efe6).0, a);
    let mut c = Canvas::scaled(w, h, scale);
    c.t = c.t.pre_translate(PAD, 0.0);
    let x = |t: f32| t / 24.0 * W;
    let way = |a: f32, b: f32| poly(&(0..=((b - a) * 4.0) as i32).map(|i| a + i as f32 * 0.25).map(|t| [x(t), height(t)]).collect::<Vec<_>>(), false);
    c.line([0.0, 62.0], [W, 62.0], 1.5, ink(0.34));
    for (a, b, k) in [(0.0, DAY[0], 0.40), (DAY[1], 24.0, 0.40), (DAY[0], DAY[1], 1.0)] {
        c.draw(&way(a, b), Stroke::new(2.5), ink(k));
    }
    for (t, align) in [(0, Align::Left), (6, Align::Center), (12, Align::Center), (18, Align::Center), (24, Align::Right)] {
        c.text(face, &t.to_string(), x(t as f32), 111.0, Letter { px: 15.0, weight: 400.0, slant: false, ink: ink(0.78), halo: None, align });
    }
    let (px, py) = (x(time), height(time));
    if ring {
        c.ring(px, py, 17.0, 2.0, ink(1.0));
    }
    c.circle(px, py, 9.0, if time > DAY[0] && time < DAY[1] { AMBER } else { hex(0x211d27) });
    c.ring(px, py, 9.0, 3.0, AMBER);
    c
}
