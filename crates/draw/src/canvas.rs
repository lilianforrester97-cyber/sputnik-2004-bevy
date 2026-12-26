//! Холст: заливка, обводка, буквы. Краски смешиваются в sRGB, как на холсте браузера.
use crate::font::Face;
use std::sync::OnceLock;
use swash::zeno::{Cap, Command, Fill, Join, Mask, PathBuilder, PathData, Point, Scratch, Stroke, Style, Transform};

pub type Path = Vec<Command>;

/// Цвет sRGB: каналы 0..255, непрозрачность 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink(pub [f32; 3], pub f32);

pub const fn hex(c: u32) -> Ink {
    Ink([(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32], 1.0)
}
pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Ink {
    Ink([r, g, b], a)
}
impl Ink {
    pub fn mix(self, b: Ink, t: f32) -> Ink {
        Ink(std::array::from_fn(|i| self.0[i] + (b.0[i] - self.0[i]) * t), self.1 + (b.1 - self.1) * t)
    }
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Полупрозрачный цвет для Bevy. Браузер смешивает в sRGB, а интерфейс Bevy поверх трёхмерной камеры в линейном цвете,
/// где тёмная подложка вышла бы заметно светлее. Ответ (линейный цвет, непрозрачность) точен на чёрном и на белом фоне.
pub fn glass(c: Ink) -> [f32; 4] {
    let a = c.1.clamp(0.0, 1.0);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let low = c.0.map(|v| linear(v / 255.0 * a));
    let high = c.0.map(|v| linear(v / 255.0 * a + 1.0 - a));
    let k = (1.0 - (0..3).map(|i| high[i] - low[i]).sum::<f32>() / 3.0).clamp(1e-4, 1.0);
    let [r, g, b] = low.map(|v| (v / k).min(1.0));
    [r, g, b, k]
}

/// Таблицы для той же поправки по точкам картинки.
fn tables() -> &'static ([f32; 256], Vec<u8>) {
    static T: OnceLock<([f32; 256], Vec<u8>)> = OnceLock::new();
    T.get_or_init(|| (std::array::from_fn(|i| linear(i as f32 / 255.0)), (0..=16384).map(|i| (srgb(i as f32 / 16384.0) * 255.0).round() as u8).collect()))
}

/// Сначала `a`, потом `b`. Своё: `Transform::then` в zeno 0.3 ошибается со сдвигом при повороте.
pub fn then(a: &Transform, b: &Transform) -> Transform {
    Transform {
        xx: a.xx * b.xx + a.xy * b.yx,
        xy: a.xx * b.xy + a.xy * b.yy,
        yx: a.yx * b.xx + a.yy * b.yx,
        yy: a.yx * b.xy + a.yy * b.yy,
        x: a.x * b.xx + a.y * b.yx + b.x,
        y: a.x * b.xy + a.y * b.yy + b.y,
    }
}

fn part(x: u32) -> u32 {
    let x = x + 128;
    (x + (x >> 8)) >> 8
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Надпись: размер, толщина, наклон, краска, обводка под буквами (толщина, краска).
#[derive(Clone, Copy)]
pub struct Letter {
    pub px: f32,
    pub weight: f32,
    pub slant: bool,
    pub ink: Ink,
    pub halo: Option<(f32, Ink)>,
    pub align: Align,
}

pub struct Canvas {
    pub w: u32,
    pub h: u32,
    /// Цвет уже умножен на непрозрачность.
    pub px: Vec<[u8; 4]>,
    /// Как `setTransform`.
    pub t: Transform,
    scratch: Scratch,
}

impl Clone for Canvas {
    fn clone(&self) -> Self {
        Canvas { w: self.w, h: self.h, px: self.px.clone(), t: self.t, scratch: Scratch::new() }
    }
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        Canvas { w, h, px: vec![[0; 4]; (w * h) as usize], t: Transform::IDENTITY, scratch: Scratch::new() }
    }
    pub fn scaled(w: u32, h: u32, k: f32) -> Self {
        Canvas { t: Transform::scale(k, k), ..Canvas::new(w, h) }
    }
    pub fn clear(&mut self) {
        self.px.fill([0; 4]);
    }
    pub fn flood(&mut self, c: Ink) {
        let v = paint(c);
        self.px.fill([part(v[0] * v[3]) as u8, part(v[1] * v[3]) as u8, part(v[2] * v[3]) as u8, v[3] as u8]);
    }

    pub fn draw<'a>(&mut self, data: impl PathData, style: impl Into<Style<'a>>, c: Ink) {
        self.draw_as(data, style, self.t, c);
    }
    fn draw_as<'a>(&mut self, data: impl PathData, style: impl Into<Style<'a>>, t: Transform, c: Ink) {
        let (mask, at) = Mask::with_scratch(data, &mut self.scratch).style(style).transform(Some(t)).render();
        let v = paint(c);
        let (w, h) = (self.w as i32, self.h as i32);
        let (x0, x1) = (at.left.max(0), (at.left + at.width as i32).min(w));
        if x0 >= x1 {
            return;
        }
        for y in at.top.max(0)..(at.top + at.height as i32).min(h) {
            let from = ((y - at.top) * at.width as i32 + x0 - at.left) as usize;
            let to = (y * w + x0) as usize;
            let n = (x1 - x0) as usize;
            for (m, p) in mask[from..from + n].iter().zip(&mut self.px[to..to + n]) {
                if *m != 0 {
                    let a = part(v[3] * *m as u32);
                    for i in 0..3 {
                        p[i] = (part(v[i] * a) + part(p[i] as u32 * (255 - a))).min(255) as u8;
                    }
                    p[3] = (a + part(p[3] as u32 * (255 - a))).min(255) as u8;
                }
            }
        }
    }

    pub fn fill(&mut self, p: &Path, c: Ink) {
        self.draw(p, Fill::NonZero, c);
    }
    /// Обводка с круглыми стыками и концами.
    pub fn round(&mut self, p: &Path, w: f32, c: Ink) {
        self.draw(p, *Stroke::new(w).join(Join::Round).cap(Cap::Round), c);
    }
    pub fn dashed(&mut self, p: &Path, w: f32, dash: &[f32], cap: Cap, c: Ink) {
        self.draw(p, *Stroke::new(w).join(Join::Round).cap(cap).dash(dash, 0.0), c);
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink) {
        let mut p = Path::new();
        p.add_rect((x, y), w, h);
        self.fill(&p, c);
    }
    pub fn circle(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        let mut p = Path::new();
        p.add_circle((x, y), r);
        self.fill(&p, c);
    }
    pub fn ring(&mut self, x: f32, y: f32, r: f32, w: f32, c: Ink) {
        let mut p = Path::new();
        p.add_circle((x, y), r);
        self.draw(&p, Stroke::new(w), c);
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], w: f32, c: Ink) {
        self.draw(&poly(&[a, b], false), Stroke::new(w), c);
    }

    /// Надпись; `y` это середина строки, как `textBaseline = 'middle'`.
    pub fn text(&mut self, f: &Face, s: &str, x: f32, y: f32, l: Letter) {
        self.text_turned(f, s, x, y, 0.0, l);
    }
    pub fn text_turned(&mut self, f: &Face, s: &str, x: f32, y: f32, angle: f32, l: Letter) {
        let line = f.line(s, l.px, l.weight, l.slant);
        let dx = match l.align {
            Align::Left => 0.0,
            Align::Center => -line.w / 2.0,
            Align::Right => -line.w,
        };
        let turn = Transform::rotation(swash::zeno::Angle::from_radians(angle));
        let t = then(&then(&then(&Transform::translation(dx, line.mid), &turn), &Transform::translation(x, y)), &self.t);
        if let Some((w, c)) = l.halo {
            self.draw_as(&line.path, *Stroke::new(w).join(Join::Round).cap(Cap::Round), t, c);
        }
        self.draw_as(&line.path, Fill::NonZero, t, l.ink);
    }

    /// Точки для текстуры `Rgba8UnormSrgb`: прямая непрозрачность, поправка как у [`glass`].
    pub fn texture(&self) -> Vec<u8> {
        let (lin, back) = tables();
        let mut out = Vec::with_capacity(self.px.len() * 4);
        // соседние точки чаще всего одинаковы
        let mut last = ([0u8; 4], [0u8; 4]);
        for p in &self.px {
            if *p != last.0 {
                let a = p[3];
                last = (*p, if a == 255 { *p } else {
                    let low: [f32; 3] = std::array::from_fn(|i| lin[p[i] as usize]);
                    let high: [f32; 3] = std::array::from_fn(|i| lin[(p[i] as usize + 255 - a as usize).min(255)]);
                    let k = (1.0 - (high[0] - low[0] + high[1] - low[1] + high[2] - low[2]) / 3.0).clamp(1e-4, 1.0);
                    let [r, g, b] = low.map(|v| back[((v / k).min(1.0) * 16384.0) as usize]);
                    [r, g, b, (k * 255.0).round() as u8]
                });
            }
            out.extend_from_slice(&last.1);
        }
        out
    }
}

fn paint(c: Ink) -> [u32; 4] {
    let q = |v: f32| v.clamp(0.0, 255.0).round() as u32;
    [q(c.0[0]), q(c.0[1]), q(c.0[2]), q(c.1 * 255.0)]
}

pub fn poly(p: &[[f32; 2]], closed: bool) -> Path {
    let mut out = Path::with_capacity(p.len() + 1);
    for (i, q) in p.iter().enumerate() {
        let q = Point::new(q[0], q[1]);
        out.push(if i == 0 { Command::MoveTo(q) } else { Command::LineTo(q) });
    }
    if closed {
        out.push(Command::Close);
    }
    out
}

/// Дуга ломаной: углы как на холсте, по часовой от направления вправо.
pub fn arc(x: f32, y: f32, r: f32, a0: f32, a1: f32) -> Path {
    let n = (((a1 - a0).abs() * r.max(1.0) / 2.0).ceil() as usize).clamp(8, 180);
    let p: Vec<[f32; 2]> = (0..=n).map(|i| a0 + (a1 - a0) * i as f32 / n as f32).map(|a| [x + a.cos() * r, y + a.sin() * r]).collect();
    poly(&p, false)
}
