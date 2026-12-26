//! Приборы: тахометр и спидометр. Перенос `drawFace` и `drawDash` из ui.js, размеры в единицах интерфейса.
use crate::{
    Face,
    canvas::{Align, Canvas, Ink, Letter, arc, hex, poly, rgba},
};
use std::f32::consts::PI;
use swash::zeno::{Cap, Command, Stroke};

pub const W: f32 = 452.0;
pub const H: f32 = 226.0;
pub const AMBER: Ink = hex(0xffb04a);
pub const RED: Ink = hex(0xe8431f);
const TACH: [f32; 2] = [113.0, 113.0];
const SPD: [f32; 2] = [339.0, 113.0];
const A0: f32 = PI * 0.75;
const A1: f32 = PI * 2.25;
const VMAX: f32 = 240.0;
const RMAX: f32 = 7.0;
const GREEN: Ink = hex(0x57d272);

/// Что показывают приборы. Стрелки уже сглажены.
#[derive(Clone, Copy, Debug, Default)]
pub struct Dash {
    /// км/ч
    pub speed: f64,
    pub rpm: f64,
    pub fuel: f64,
    pub night: f64,
    pub km: f64,
    /// 0 задняя, дальше номер передачи
    pub gear: usize,
    pub auto: bool,
    /// 1 ближний, 2 дальний
    pub lights: u8,
    pub hand: bool,
    pub left: bool,
    pub right: bool,
}

impl Dash {
    /// Пока ключ тот же, картинка не изменится заметно.
    pub fn key(&self) -> [i32; 11] {
        let r = |v: f64| v.round() as i32;
        [step(self.night), r(self.speed * 4.0), r(self.rpm / 12.0), r(self.fuel * 300.0), self.km.floor() as i32, self.gear as i32, self.auto.into(), self.lights.into(), self.hand.into(), self.left.into(), self.right.into()]
    }
}

/// Подсветка меняется 25 ступенями.
fn step(night: f64) -> i32 {
    (night.clamp(0.0, 1.0) * 24.0).round() as i32
}
fn ink(n: f32) -> Ink {
    hex(0xf7f4ee).mix(hex(0xff9e3e), n)
}
fn polar(c: [f32; 2], a: f32, r: f32) -> [f32; 2] {
    [c[0] + a.cos() * r, c[1] + a.sin() * r]
}
fn arm(c: &mut Canvas, d: [f32; 2], a: f32, r0: f32, r1: f32, w: f32, col: Ink) {
    c.line(polar(d, a, r0), polar(d, a, r1), w, col);
}
fn word(c: &mut Canvas, f: &Face, s: &str, x: f32, y: f32, px: f32, ink: Ink) {
    c.text(f, s, x, y, Letter { px, weight: 400.0, slant: false, ink, halo: None, align: Align::Center });
}

pub struct Panel {
    scale: f32,
    /// Неподвижная часть и её ступень подсветки.
    face: Canvas,
    lit: i32,
}

impl Panel {
    /// `scale`: точек экрана в единице интерфейса.
    pub fn new(w: u32, h: u32, scale: f32) -> Panel {
        Panel { scale, face: Canvas::new(w, h), lit: -1 }
    }
    pub fn size(&self) -> [u32; 2] {
        [self.face.w, self.face.h]
    }

    fn face(&mut self, f: &Face, n: f32) {
        let mut c = Canvas::scaled(self.face.w, self.face.h, self.scale);
        let (ink, red) = (ink(n), RED.mix(hex(0xff5222), n));
        for d in [TACH, SPD] {
            c.circle(d[0], d[1], 106.0, rgba(16.0, 15.0, 18.0, 0.90));
            c.ring(d[0], d[1], 105.0, 1.5, rgba(122.0, 118.0, 116.0, 0.55));
        }
        let an = |t: f32| A0 + (A1 - A0) * t;
        for i in 0..=24 {
            let (v, a) = (i * 10, an(i as f32 / 24.0));
            let big = i % 2 == 0;
            arm(&mut c, SPD, a, if big { 84.0 } else { 89.0 }, 98.0, if big { 3.0 } else { 1.7 }, ink);
            if big && i > 0 {
                let p = polar(SPD, a, if v >= 100 { 69.0 } else { 70.0 });
                word(&mut c, f, &v.to_string(), p[0], p[1], 14.5, ink);
            }
        }
        word(&mut c, f, "км/ч", SPD[0], SPD[1] - 32.0, 13.5, ink);
        for i in 0..=28 {
            let a = an(i as f32 / 28.0);
            let (big, col) = (i % 4 == 0, if i >= 26 { red } else { ink });
            arm(&mut c, TACH, a, if big { 84.0 } else if i % 2 == 0 { 89.0 } else { 92.0 }, 98.0, if big { 3.0 } else { 1.7 }, col);
            if big {
                let p = polar(TACH, a, 68.0);
                word(&mut c, f, &(i / 4).to_string(), p[0], p[1], 20.0, col);
            }
        }
        c.draw(&arc(TACH[0], TACH[1], 95.5, an(6.4 / 7.0), an(1.0)), Stroke::new(5.0), red);
        word(&mut c, f, "×1000", TACH[0], TACH[1] - 32.0, 13.5, ink);
        // топливо: малая шкала внизу тахометра
        c.draw(&arc(TACH[0], TACH[1], 90.0, PI * 0.64, PI * 0.36), Stroke::new(1.7), ink);
        for i in 0..5 {
            let odd = i % 2 == 1;
            arm(&mut c, TACH, PI * (0.64 - 0.07 * i as f32), 90.0, if odd { 95.0 } else { 98.0 }, if odd { 1.5 } else { 2.4 }, if i == 0 { red } else { ink });
        }
        // колонка
        let (x, y) = (TACH[0] - 5.5, TACH[1] + 66.0);
        c.rect(x, y, 7.0, 11.0, ink);
        c.rect(x - 1.2, y + 10.0, 9.4, 1.8, ink);
        c.rect(x + 1.4, y + 1.6, 4.2, 3.2, rgba(16.0, 15.0, 18.0, 1.0));
        c.draw(&poly(&[[7.0, 5.0], [9.6, 5.4], [9.6, 9.0], [11.4, 9.0], [11.4, 3.0], [9.4, 1.0]].map(|p| [x + p[0], y + p[1]]), false), Stroke::new(1.2), ink);
        self.face = c;
    }

    pub fn draw(&mut self, f: &Face, d: &Dash) -> Canvas {
        let k = step(d.night);
        let n = k as f32 / 24.0;
        if self.lit != k {
            self.lit = k;
            self.face(f, n);
        }
        let mut c = self.face.clone();
        let (ink, red) = (ink(n), if d.night > 0.5 { hex(0xff5222) } else { RED });

        // пробег и передача
        word(&mut c, f, &format!("{}", d.km.floor()), SPD[0], SPD[1] + 78.0, 17.0, ink);
        let own = if d.gear == 0 { "R".to_string() } else { d.gear.to_string() };
        if d.auto && d.gear > 0 {
            word(&mut c, f, "D", TACH[0] - 6.0, TACH[1] + 38.0, 29.0, ink);
            word(&mut c, f, &own, TACH[0] + 15.0, TACH[1] + 42.0, 18.0, ink);
        } else {
            word(&mut c, f, &own, TACH[0], TACH[1] + 38.0, 29.0, ink);
        }

        // лампы
        let off = rgba(255.0, 255.0, 255.0, 0.10 - 0.05 * n);
        for (on, s) in [(d.left, -1.0), (d.right, 1.0)] {
            let (x, y) = (SPD[0] + 24.0 * s, SPD[1] + 38.0);
            let p = [[11.0, 0.0], [0.0, -9.0], [0.0, -4.0], [-9.0, -4.0], [-9.0, 4.0], [0.0, 4.0], [0.0, 9.0]].map(|p: [f32; 2]| [x + p[0] * s, y + p[1]]);
            c.fill(&poly(&p, true), if on { GREEN } else { off });
        }
        if d.lights > 0 {
            let far = d.lights == 2;
            beam(&mut c, SPD[0] - if d.hand { 17.0 } else { 0.0 }, SPD[1] + 57.0, if far { hex(0x6db1ff) } else { GREEN }, far);
        }
        if d.hand {
            let red = hex(0xff4a35);
            c.ring(SPD[0] + 17.0, SPD[1] + 57.0, 9.0, 2.0, red);
            c.text(f, "P", SPD[0] + 17.3, SPD[1] + 57.8, Letter { px: 13.0, weight: 600.0, slant: false, ink: red, halo: None, align: Align::Center });
        }
        arm(&mut c, TACH, PI * (0.64 - 0.28 * d.fuel.clamp(0.0, 1.0) as f32), 82.0, 99.0, 3.4, red);
        if d.fuel < 0.12 {
            c.circle(TACH[0] + 14.0, TACH[1] + 72.0, 4.0, AMBER);
        }
        for (at, t) in [(SPD, d.speed as f32 / VMAX), (TACH, d.rpm as f32 / 1000.0 / RMAX)] {
            needle(&mut c, at, A0 + (A1 - A0) * t.clamp(0.0, 1.01), red);
        }
        c
    }
}

fn needle(c: &mut Canvas, d: [f32; 2], a: f32, col: Ink) {
    let (x, y, len) = (a.cos(), a.sin(), 88.0);
    let p = [[-y * 2.5 - x * 20.0, x * 2.5 - y * 20.0], [x * len - y * 0.9, y * len + x * 0.9], [x * len + y * 0.9, y * len - x * 0.9], [y * 2.5 - x * 20.0, -x * 2.5 - y * 20.0]];
    c.fill(&poly(&p.map(|p| [d[0] + p[0], d[1] + p[1]]), true), col);
    c.circle(d[0], d[1], 13.0, hex(0x1d1b1f));
    c.ring(d[0], d[1], 13.0, 1.0, rgba(140.0, 135.0, 132.0, 0.5));
}

fn beam(c: &mut Canvas, x: f32, y: f32, col: Ink, far: bool) {
    let p = |a: f32, b: f32| (x + a, y + b).into();
    c.fill(&vec![Command::MoveTo(p(1.0, -7.0)), Command::CurveTo(p(11.0, -7.0), p(11.0, 7.0), p(1.0, 7.0)), Command::Close], col);
    for i in [-1.0, 0.0, 1.0] {
        let y = y + i * 4.6;
        c.draw(&poly(&[[x - 2.0, y], [x - 11.0, y + if far { 0.0 } else { 3.0 }]], false), *Stroke::new(1.8).cap(Cap::Butt), col);
    }
}
