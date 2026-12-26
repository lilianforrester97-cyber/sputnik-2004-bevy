//! Узлы микшера: параметр с плавным ходом, фильтр, кривая, панорама, эхо, компрессор. Правила как у Web Audio.
use std::f64::consts::{FRAC_PI_2, TAU};

/// Отсчётов в блоке, как квант Web Audio.
pub const N: usize = 128;
pub type Mono = [f32; N];
pub type Stereo = [Mono; 2];
pub const SILENCE: Stereo = [[0.0; N]; 2];

pub fn add(out: &mut Stereo, x: &Stereo, k: f32) {
    for (o, x) in out.iter_mut().flatten().zip(x.iter().flatten()) {
        *o += x * k;
    }
}

/// Число, которое идёт к цели по экспоненте (`setTargetAtTime`).
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub v: f64,
    pub goal: f64,
    k: f64,
    fs: f64,
}

impl Param {
    pub fn new(v: f64, fs: f64) -> Param {
        Param { v, goal: v, k: 1.0, fs }
    }
    /// Новая цель, `tau` в секундах. Незаметные изменения пропускаются, как в игре.
    pub fn to(&mut self, goal: f64, tau: f64) {
        if goal != self.goal && ((goal - self.goal).abs() > 0.005 * self.goal.abs() + 0.00005 || goal == 0.0) {
            self.set(goal, tau);
        }
    }
    /// Новая цель без порога: для тона моторов, где слышны и доли процента.
    pub fn set(&mut self, goal: f64, tau: f64) {
        if goal.is_finite() {
            self.goal = goal;
            self.k = 1.0 - (-1.0 / (tau * self.fs)).exp();
        }
    }
    /// Пройти сразу `n` отсчётов.
    pub fn skip(&mut self, n: usize) {
        if self.v != self.goal {
            self.v = self.goal + (self.v - self.goal) * (1.0 - self.k).powi(n as i32);
            self.settle();
        }
    }
    /// Почти дошли: дальше постоянное значение.
    fn settle(&mut self) {
        if (self.v - self.goal).abs() < 1e-7 + 1e-9 * self.goal.abs() {
            self.v = self.goal;
        }
    }
    /// Не слышно и не будет, пока цель не сменится.
    pub fn silent(&self) -> bool {
        self.goal == 0.0 && self.v == 0.0
    }
    /// Умножить блок на параметр, отсчёт за отсчётом.
    pub fn scale(&mut self, x: &mut [Mono]) {
        if self.v == self.goal {
            let k = self.v as f32;
            if k != 1.0 {
                x.iter_mut().flatten().for_each(|v| *v *= k);
            }
            return;
        }
        let from = self.v;
        for ch in x {
            self.v = from;
            for x in ch {
                *x *= self.v as f32;
                self.v += (self.goal - self.v) * self.k;
            }
        }
        self.settle();
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Low,
    High,
    Band,
    /// Колокол, усиление в дБ.
    Peak(f64),
}

/// Коэффициенты b0, b1, b2, a1, a2. У ФНЧ и ФВЧ `q` в децибелах, у полосы и колокола обычный.
pub fn coef(kind: Kind, f: f64, q: f64, fs: f64) -> [f64; 5] {
    let w = TAU * f.clamp(1.0, fs * 0.49) / fs;
    let (s, c) = w.sin_cos();
    let al = match kind {
        Kind::Low | Kind::High => s / (2.0 * 10f64.powf(q / 20.0)),
        _ => s / (2.0 * q),
    };
    let (b, a) = match kind {
        Kind::Low => ([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Kind::High => ([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Kind::Band => ([al, 0.0, -al], [1.0 + al, -2.0 * c, 1.0 - al]),
        Kind::Peak(db) => {
            let k = 10f64.powf(db / 40.0);
            ([1.0 + al * k, -2.0 * c, 1.0 - al * k], [1.0 + al / k, -2.0 * c, 1.0 - al / k])
        }
    };
    [b[0] / a[0], b[1] / a[0], b[2] / a[0], a[1] / a[0], a[2] / a[0]]
}

/// Как часто пересчитывать коэффициенты, пока частота идёт к цели.
const STEP: usize = 16;

/// Фильтр второго порядка на один или два канала.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    kind: Kind,
    pub f: Param,
    q: f64,
    at: f64,
    c: [f64; 5],
    s: [[f64; 4]; 2],
}

impl Biquad {
    pub fn new(kind: Kind, f: f64, q: f64, fs: f64) -> Biquad {
        Biquad { kind, f: Param::new(f, fs), q, at: f, c: coef(kind, f, q, fs), s: [[0.0; 4]; 2] }
    }
    pub fn clear(&mut self) {
        self.s = [[0.0; 4]; 2];
    }
    pub fn run(&mut self, x: &mut [Mono]) {
        for part in (0..N).step_by(STEP) {
            if self.f.v != self.at {
                self.at = self.f.v;
                self.c = coef(self.kind, self.at, self.q, self.f.fs);
            }
            self.f.skip(STEP);
            let [b0, b1, b2, a1, a2] = self.c;
            for (x, s) in x.iter_mut().zip(&mut self.s) {
                let [mut x1, mut x2, mut y1, mut y2] = *s;
                for v in &mut x[part..part + STEP] {
                    let i = *v as f64;
                    let y = b0 * i + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
                    (x2, x1, y2, y1) = (x1, i, y1, y);
                    *v = y as f32;
                }
                *s = [x1, x2, y1, y2];
            }
        }
        // затухшая память превращается в ноль, иначе процессор считает крошечные числа в сто раз дольше
        for v in self.s.iter_mut().flatten() {
            if v.abs() < 1e-18 {
                *v = 0.0;
            }
        }
    }
}

/// Кривая искажения: 2049 точек от -1 до 1, между точками линейно, вход обрезается.
pub struct Curve(Vec<f32>);
impl Curve {
    pub fn new(f: impl Fn(f64) -> f64) -> Curve {
        Curve((0..2049).map(|i| f(i as f64 / 2048.0 * 2.0 - 1.0) as f32).collect())
    }
    /// Мягкое насыщение мотора.
    pub fn motor() -> Curve {
        Curve::new(|x| (x * 1.7).tanh() / 1.7 + 0.03 * x * x)
    }
    pub fn radio() -> Curve {
        Curve::new(|x| (1.5 * x).tanh() / 1.5)
    }
    /// Ограничитель на выходе: до 0,55 без изменений, потолок 0,88. Перед ним сигнал делится пополам.
    pub fn limit() -> Curve {
        Curve::new(|x| {
            let a = x.abs() * 2.0;
            x.signum() * if a < 0.55 { a } else { 0.55 + 0.33 * ((a - 0.55) / 0.33).tanh() }
        })
    }
    pub fn at(&self, x: f32) -> f32 {
        let p = (x.clamp(-1.0, 1.0) + 1.0) * 1024.0;
        let i = (p as usize).min(2047);
        self.0[i] + (self.0[i + 1] - self.0[i]) * (p - i as f32)
    }
    pub fn run(&self, x: &mut [Mono]) {
        x.iter_mut().flatten().for_each(|v| *v = self.at(*v));
    }
}

/// Панорама -1..1: доли [L из L, L из R, R из L, R из R]. Моно в центре теряет 3 дБ на канал, стерео нет.
pub fn pan(p: f64, wide: bool) -> [f32; 4] {
    let p = p.clamp(-1.0, 1.0);
    if !wide {
        let (s, c) = ((p + 1.0) / 2.0 * FRAC_PI_2).sin_cos();
        return [c as f32, 0.0, 0.0, s as f32];
    }
    let (s, c) = (if p <= 0.0 { p + 1.0 } else { p } * FRAC_PI_2).sin_cos();
    if p <= 0.0 { [1.0, c as f32, 0.0, s as f32] } else { [c as f32, 0.0, s as f32, 1.0] }
}

/// Добавить блок в шину с панорамой, которая за блок переходит от `a` к `b`. Моно лежит в обоих каналах.
pub fn place(x: &Stereo, a: [f32; 4], b: [f32; 4], out: &mut Stereo) {
    let d: [f32; 4] = std::array::from_fn(|i| (b[i] - a[i]) / N as f32);
    for i in 0..N {
        let g: [f32; 4] = std::array::from_fn(|k| a[k] + d[k] * i as f32);
        out[0][i] += x[0][i] * g[0] + x[1][i] * g[1];
        out[1][i] += x[0][i] * g[2] + x[1][i] * g[3];
    }
}

/// Эхо долины: две задержки и фильтр в кольце.
pub struct Echo {
    line: [Vec<[f32; 2]>; 2],
    at: [usize; 2],
    low: Biquad,
}
impl Echo {
    pub fn new(fs: f64) -> Echo {
        let line = [0.31, 0.47].map(|t: f64| vec![[0.0; 2]; (t * fs).round() as usize]);
        Echo { line, at: [0; 2], low: Biquad::new(Kind::Low, 1500.0, 0.6, fs) }
    }
    pub fn run(&mut self, x: &Stereo, out: &mut Stereo) {
        // задержки длиннее блока, поэтому кольцо можно считать блоками
        let mut wet = SILENCE;
        let mut old = SILENCE;
        for (k, y) in [&mut wet, &mut old].into_iter().enumerate() {
            let n = self.line[k].len();
            for i in 0..N {
                let v = self.line[k][(self.at[k] + i) % n];
                (y[0][i], y[1][i]) = (v[0], v[1]);
            }
        }
        self.low.run(&mut wet);
        let tiny = |v: f32| if v.abs() < 1e-12 { 0.0 } else { v };
        for i in 0..N {
            let n = [self.line[0].len(), self.line[1].len()];
            let at = [(self.at[0] + i) % n[0], (self.at[1] + i) % n[1]];
            for c in 0..2 {
                self.line[0][at[0]][c] = tiny(x[c][i] + old[c][i] * 0.32);
                self.line[1][at[1]][c] = tiny(wet[c][i]);
                out[c][i] += (wet[c][i] + old[c][i]) * 0.28;
            }
        }
        for (at, l) in self.at.iter_mut().zip(&self.line) {
            *at = (*at + N) % l.len();
        }
    }
}

fn db(x: f32) -> f32 {
    20.0 * x.log10()
}
fn lin(x: f32) -> f32 {
    10f32.powf(0.05 * x)
}

/// Компрессор браузера: порог -15 дБ, колено 12 дБ, степень 3,5, атака 8 мс, спад 220 мс, опережение 6 мс и автоусиление.
/// Алгоритм Chromium: спад тем быстрее, чем сильнее сжато.
pub struct Press {
    k: f32,
    from: f32,
    knee: f32,
    knee_db: f32,
    top_db: f32,
    makeup: f32,
    attack: f32,
    release: [f32; 5],
    sat: f32,
    detector: f32,
    gain: f32,
    worst: f32,
    line: Vec<[f32; 2]>,
    at: usize,
}
const RATIO: f32 = 3.5;

impl Press {
    pub fn new(fs: f64) -> Press {
        let fs = fs as f32;
        let (threshold, width) = (-15.0f32, 12.0f32);
        let from = lin(threshold);
        let soft = |x: f32, k: f32| if x < from { x } else { from + (1.0 - (-k * (x - from)).exp()) / k };
        // k подбирается так, чтобы в конце колена наклон в децибелах стал 1 / 3,5
        let knee = lin(threshold + width);
        let (mut lo, mut hi, mut k) = (0.1f32, 10000.0f32, 5.0f32);
        for _ in 0..15 {
            let x2 = knee * 1.001;
            let slope = (db(soft(x2, k)) - db(soft(knee, k))) / (db(x2) - db(knee));
            if slope < 1.0 / RATIO {
                hi = k;
            } else {
                lo = k;
            }
            k = (lo * hi).sqrt();
        }
        // время спада как плавная функция глубины сжатия, через четыре точки
        let y = [0.09f32, 0.16, 0.42, 0.98].map(|z| z * 0.22 * fs);
        let fit = |c: [f32; 4]| c.iter().zip(y).map(|(c, y)| c * y).sum();
        let mut p = Press {
            k,
            from,
            knee,
            knee_db: threshold + width,
            top_db: db(soft(knee, k)),
            makeup: 1.0,
            attack: 0.008 * fs,
            release: [
                fit([1.0, 0.0, 0.0, 0.0]),
                fit([-1.578_832, 2.330_583_7, -0.914_119_4, 0.162_367_75]),
                fit([0.533_414_3, -1.272_736_8, 0.925_885_6, -0.186_563_1]),
                fit([0.087_834_63, -0.169_416_3, 0.085_880_58, -0.004_298_914]),
                fit([-0.042_416_883, 0.111_569_38, -0.097_646_76, 0.028_494_263]),
            ],
            sat: 0.0025 * fs,
            detector: 0.0,
            gain: 1.0,
            worst: -1.0,
            line: vec![[0.0; 2]; (0.006 * fs) as usize],
            at: 0,
        };
        p.makeup = (1.0 / p.shape(1.0)).powf(0.6);
        p
    }
    /// Кривая сжатия без автоусиления.
    pub fn shape(&self, x: f32) -> f32 {
        if x < self.from {
            x
        } else if x < self.knee {
            self.from + (1.0 - (-self.k * (x - self.from)).exp()) / self.k
        } else {
            lin(self.top_db + (db(x) - self.knee_db) / RATIO)
        }
    }
    pub fn run(&mut self, x: &mut Stereo) {
        const PART: usize = 32;
        for part in (0..N).step_by(PART) {
            let want = self.detector.min(1.0).asin() / std::f32::consts::FRAC_PI_2;
            let releasing = want > self.gain;
            let diff = if want == 0.0 { if releasing { -1.0 } else { 1.0 } } else { db(self.gain / want) };
            let rate = if releasing {
                self.worst = -1.0;
                let x = 0.25 * (if diff.is_finite() { diff } else { -1.0 }.clamp(-12.0, 0.0) + 12.0);
                let [a, b, c, d, e] = self.release;
                lin(5.0 / (a + x * (b + x * (c + x * (d + x * e)))))
            } else {
                // атака идёт со скоростью по самой большой разнице с её начала
                self.worst = self.worst.max(if diff.is_finite() { diff } else { 1.0 });
                1.0 - (0.25 / self.worst.max(0.5)).powf(1.0 / self.attack)
            };
            for i in part..part + PART {
                let v = [x[0][i], x[1][i]];
                let top = v[0].abs().max(v[1].abs());
                let cut = if top <= 0.0001 { 1.0 } else { self.shape(top) / top };
                let k = if cut > self.detector { lin((-db(cut)).max(2.0) / self.sat) - 1.0 } else { 1.0 };
                self.detector = (self.detector + (cut - self.detector) * k).min(1.0);
                if !self.detector.is_finite() {
                    self.detector = 1.0;
                }
                self.gain = if rate < 1.0 { self.gain + (want - self.gain) * rate } else { (self.gain * rate).min(1.0) };
                let g = self.makeup * (std::f32::consts::FRAC_PI_2 * self.gain).sin();
                let old = std::mem::replace(&mut self.line[self.at], v);
                self.at = (self.at + 1) % self.line.len();
                (x[0][i], x[1][i]) = (old[0] * g, old[1] * g);
            }
        }
    }
}
