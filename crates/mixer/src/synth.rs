//! Звуки, которые считаются один раз при запуске: шумы, птицы, удары, гром, инструменты радио.
//! Порядок и случайные числа те же, что в audio.js, поэтому буферы совпадают с игрой до отсчёта.
use crate::bank::{BIRDS, Snd, Sound};
use sputnik_core::kit::{Rand, clamp01, lerp, smooth};
use std::f64::consts::{PI, TAU};

/// Частота рассчитанных звуков.
const S: usize = 32000;
const SR: f64 = S as f64;

#[derive(Clone, Copy)]
pub enum Pass {
    Low,
    High,
    Band,
}

/// Фильтр второго порядка, Q обычный. ring: петля прогоняется дважды, чтобы стык был незаметен.
pub fn filt(x: &mut [f32], kind: Pass, f: f64, q: f64, sr: f64, ring: bool) {
    let w = TAU * f.min(sr * 0.45) / sr;
    let (c, al) = (w.cos(), w.sin() / (2.0 * q));
    let a0 = 1.0 + al;
    let (a1, a2) = (-2.0 * c / a0, (1.0 - al) / a0);
    let (b0, b1, b2) = match kind {
        Pass::Low => ((1.0 - c) / a0 / 2.0, (1.0 - c) / a0, (1.0 - c) / a0 / 2.0),
        Pass::High => ((1.0 + c) / a0 / 2.0, -(1.0 + c) / a0, (1.0 + c) / a0 / 2.0),
        Pass::Band => (al / a0, 0.0, -(al / a0)),
    };
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let mut step = |v: f64| {
        let y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        (x2, x1, y2, y1) = (x1, v, y1, y);
        y
    };
    if ring {
        for v in x.iter() {
            step(*v as f64);
        }
    }
    for v in x {
        *v = step(*v as f64) as f32;
    }
}

fn scale(x: &mut [f32], k: f64) {
    for v in x {
        *v = (*v as f64 * k) as f32;
    }
}
/// Привести среднеквадратичный уровень к `r`.
pub fn level(x: &mut [f32], r: f64) {
    let e = (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len() as f64).sqrt();
    scale(x, r / if e > 0.0 { e } else { 1e-9 });
}
fn peak(x: &mut [f32], p: f64) {
    let m = x.iter().fold(1e-9, |m: f64, v| m.max(v.abs() as f64));
    scale(x, p / m);
}
pub fn noise(n: usize, r: &mut Rand) -> Vec<f32> {
    (0..n).map(|_| (r.next() * 2.0 - 1.0) as f32).collect()
}
fn mix(a: &mut [f32], b: &[f32], k: f64) {
    for (a, b) in a.iter_mut().zip(b) {
        *a = (*a as f64 + *b as f64 * k) as f32;
    }
}
/// Сгладить стык петли: конец плавно переходит в начало.
fn seam(mut x: Vec<f32>, m: usize) -> Vec<f32> {
    let n = x.len();
    let m = m.min(n / 4);
    for i in 0..m {
        let t = i as f64 / m as f64;
        x[i] = (x[i] as f64 * t.sqrt() + x[n - m + i] as f64 * (1.0 - t).sqrt()) as f32;
    }
    x.truncate(n - m);
    x
}
fn pink(n: usize, r: &mut Rand) -> Vec<f32> {
    let mut x = noise(n, r);
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for _ in 0..2 {
        for v in &mut x {
            let w = r.next() * 2.0 - 1.0;
            a = 0.99765 * a + w * 0.0990460;
            b = 0.96300 * b + w * 0.2965164;
            c = 0.57000 * c + w * 1.0526913;
            *v = (a + b + c + w * 0.1848) as f32;
        }
    }
    seam(x, 2000)
}
/// Короткие затухающие звоны: капли, камешки, пузыри. `d` в миллисекундах, `up` подъём тона.
fn grains(n: usize, r: &mut Rand, count: usize, f: [f64; 2], d: [f64; 2], up: f64, pw: f64) -> Vec<f32> {
    let mut x = vec![0.0f32; n];
    for _ in 0..count {
        let at = (r.next() * n as f64) as usize;
        let f = f[0] * (f[1] / f[0]).powf(r.next());
        let d = lerp(d[0], d[1], r.next()) / 1000.0 * SR;
        let a = r.next().powf(pw);
        let len = n.min((d * 6.0) as usize);
        let w = TAU * f / SR;
        let ph = r.next() * TAU;
        let atk = (d * 0.12).max(6.0);
        for i in 0..len {
            let t = i as f64;
            let v = &mut x[(at + i) % n];
            *v = (*v as f64 + a * (-t / d).exp() * (t / atk).min(1.0) * (w * t * (1.0 + up * t / len as f64) + ph).sin()) as f32;
        }
    }
    x
}

fn mono(x: Vec<f32>) -> Sound {
    Sound::new(vec![x], SR)
}
/// Два независимых канала.
fn two(mut f: impl FnMut() -> Vec<f32>) -> Sound {
    Sound::new(vec![f(), f()], SR)
}
fn samples(seconds: f64) -> usize {
    (seconds * SR).floor() as usize
}

/// Считает всё, чего нет в записях.
pub fn fill(out: &mut [Sound], r: &mut Rand) {
    let mut put = |id: Snd, s: Sound| out[id as usize] = s;
    let leveled = |mut x: Vec<f32>, v: f64| {
        level(&mut x, v);
        x
    };
    // полоса шума, приведённая к единице
    let band = |n: usize, r: &mut Rand, f: f64, q: f64| {
        let mut x = noise(n, r);
        filt(&mut x, Pass::Band, f, q, SR, true);
        x
    };
    put(Snd::White, two(|| leveled(seam(noise(S * 3, r), 2000), 0.2)));
    put(Snd::Pink, two(|| leveled(pink(S * 5, r), 0.2)));
    put(
        Snd::Low,
        two(|| {
            let mut x = pink(S * 6, r);
            filt(&mut x, Pass::Low, 260.0, 0.6, SR, true);
            filt(&mut x, Pass::High, 24.0, 0.7, SR, true);
            leveled(x, 0.2)
        }),
    );
    put(
        Snd::Stones,
        two(|| {
            let mut x = grains(S * 3, r, 3600, [700.0, 4200.0], [0.8, 4.0], 0.0, 4.0);
            mix(&mut x, &grains(S * 3, r, 260, [180.0, 600.0], [4.0, 11.0], 0.0, 2.0), 0.7);
            mix(&mut x, &band(S * 3, r, 1300.0, 0.5), 0.10);
            leveled(x, 0.16)
        }),
    );
    put(Snd::Squeal, squeal(r));
    put(
        Snd::Rain,
        two(|| {
            let mut x = leveled(band(S * 4, r, 3300.0, 0.45), 1.0);
            mix(&mut x, &leveled(grains(S * 4, r, 1500, [1200.0, 4800.0], [0.8, 3.5], 0.25, 3.0), 1.0), 0.75);
            leveled(x, 0.16)
        }),
    );
    put(
        Snd::Roof,
        two(|| {
            let mut x = leveled(grains(S * 4, r, 620, [230.0, 820.0], [5.0, 16.0], -0.15, 2.5), 1.0);
            mix(&mut x, &leveled(band(S * 4, r, 620.0, 0.5), 1.0), 0.35);
            leveled(x, 0.16)
        }),
    );
    put(
        Snd::River,
        two(|| {
            let mut x = leveled(band(S * 5, r, 620.0, 0.42), 1.0);
            mix(&mut x, &leveled(band(S * 5, r, 1900.0, 0.6), 1.0), 0.35);
            mix(&mut x, &leveled(grains(S * 5, r, 420, [330.0, 1100.0], [9.0, 26.0], 0.35, 2.5), 1.0), 0.5);
            leveled(x, 0.16)
        }),
    );
    put(Snd::Cricket, cricket());
    birds(&mut put, r);
    shots(&mut put, r);
    for (v, id) in [Snd::Thunder0, Snd::Thunder1].into_iter().enumerate() {
        let mut ch = 0.0;
        put(
            id,
            two(|| {
                let x = thunder(v == 0, ch, r);
                ch += 1.0;
                x
            }),
        );
    }
    instruments(&mut put, r);
}

/// Визг шин: два неровных тона и шорох.
fn squeal(r: &mut Rand) -> Sound {
    let n = S * 2;
    let mut w = noise(n, r);
    filt(&mut w, Pass::Low, 28.0, 0.7, SR, true);
    level(&mut w, 1.0);
    let (mut p1, mut p2) = (0.0f64, 0.0f64);
    let mut x: Vec<f32> = (0..n)
        .map(|i| {
            let w = |k: usize| w[(i + k) % n] as f64;
            p1 += TAU * (905.0 + 26.0 * w(0)) / SR;
            p2 += TAU * (1190.0 + 34.0 * w(9000)) / SR;
            ((p1.sin() + 0.35 * (2.0 * p1 + 0.4).sin() + 0.55 * p2.sin()) * (0.75 + 0.18 * w(20000))) as f32
        })
        .collect();
    let mut hiss = noise(n, r);
    filt(&mut hiss, Pass::Band, 1500.0, 0.8, SR, true);
    level(&mut hiss, 1.0);
    mix(&mut x, &hiss, 0.55);
    let mut x = seam(x, 3000);
    level(&mut x, 0.15);
    mono(x)
}

/// Трое сверчков, каждый в своём ритме.
fn cricket() -> Sound {
    let n = S * 6;
    let mut x = [vec![0.0f32; n], vec![0.0f32; n]];
    let m = samples(0.030);
    for (f, gap, len, pan, a) in [(3900.0, 0.75, 3, 0.2f64, 1.0), (4250.0, 0.6, 4, 0.75, 0.7), (3650.0, 1.0, 2, 0.5, 0.5)] {
        let mut t = 0.0;
        while t < 5.99 {
            for k in 0..len {
                let at = samples(t + k as f64 * 0.042 + 0.01);
                for i in 0..m {
                    let v = a * (PI * i as f64 / m as f64).sin().powi(2) * (TAU * f * i as f64 / SR).sin();
                    for (x, g) in x.iter_mut().zip([(1.0 - pan).sqrt(), pan.sqrt()]) {
                        let x = &mut x[(at + i) % n];
                        *x = (*x as f64 + v * g) as f32;
                    }
                }
            }
            t += gap;
        }
    }
    x.iter_mut().for_each(|x| peak(x, 0.5));
    Sound::new(x.into(), SR)
}

/// Нота птицы: начало, длина, частота от и до, дрожание Гц и глубина, сила.
type Chirp = [f64; 7];
#[rustfmt::skip]
const SONGS: [(f64, &[Chirp]); 4] = [
    (1.5, &[[0.0, 0.11, 4100.0, 3900.0, 0.0, 0.0, 1.0], [0.16, 0.15, 3150.0, 3050.0, 0.0, 0.0, 0.9], [0.42, 0.11, 4100.0, 3900.0, 0.0, 0.0, 1.0], [0.58, 0.15, 3150.0, 3050.0, 0.0, 0.0, 0.9], [0.84, 0.11, 4100.0, 3900.0, 0.0, 0.0, 0.9], [1.0, 0.15, 3150.0, 3050.0, 0.0, 0.0, 0.8]]),
    (1.6, &[[0.0, 0.07, 3300.0, 4300.0, 0.0, 0.0, 0.7], [0.12, 0.07, 4400.0, 3500.0, 0.0, 0.0, 0.8], [0.25, 0.10, 3000.0, 3900.0, 0.0, 0.0, 0.8], [0.42, 0.35, 3700.0, 3300.0, 32.0, 260.0, 1.0], [0.86, 0.09, 4200.0, 2900.0, 0.0, 0.0, 0.8], [1.02, 0.12, 2800.0, 3500.0, 0.0, 0.0, 0.6]]),
    (1.1, &[[0.0, 0.24, 2700.0, 2300.0, 0.0, 0.0, 1.0], [0.40, 0.42, 2250.0, 2050.0, 0.0, 0.0, 0.9]]),
    (1.3, &[[0.0, 0.06, 5000.0, 4300.0, 0.0, 0.0, 0.7], [0.11, 0.06, 5000.0, 4300.0, 0.0, 0.0, 0.8], [0.22, 0.06, 5000.0, 4300.0, 0.0, 0.0, 0.8], [0.33, 0.06, 5000.0, 4300.0, 0.0, 0.0, 0.7], [0.44, 0.5, 3600.0, 3900.0, 24.0, 420.0, 0.8]]),
];

fn birds(put: &mut impl FnMut(Snd, Sound), r: &mut Rand) {
    let add = |x: &mut [f32], at: f64, y: &[f32], a: f64| mix(&mut x[samples(at)..], y, a);
    for (id, (long, notes)) in BIRDS.into_iter().zip(SONGS) {
        let mut x = vec![0.0f32; samples(long)];
        for [at, len, f0, f1, tr, dp, a] in notes {
            let mut p = 0.0f64;
            let m = samples(*len);
            for (i, x) in x[samples(*at)..].iter_mut().take(m).enumerate() {
                let t = i as f64 / m as f64;
                p += TAU * (lerp(*f0, *f1, t) + (TAU * tr * i as f64 / SR).sin() * dp) / SR;
                *x = (*x as f64 + a * (PI * t).sin().powf(0.8) * (p.sin() + 0.08 * (2.0 * p).sin())) as f32;
            }
        }
        peak(&mut x, 0.5);
        put(id, mono(x));
    }
    // ворон: хриплый, низкий
    let mut x = vec![0.0f32; samples(1.5)];
    for (at, a) in [(0.0, 1.0), (0.5, 0.85), (1.0, 0.7)] {
        let n = samples(0.36);
        let mut p = 0.0;
        let mut y: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                p += 560.0 * (1.0 - 0.16 * t) * (1.0 + 0.05 * (r.next() - 0.5)) / SR;
                let q = p % 1.0;
                ((if q < 0.35 { 1.0 - q / 0.35 } else { -0.25 }) * (PI * (t * 1.15).min(1.0)).sin().powf(0.6)) as f32
            })
            .collect();
        filt(&mut y, Pass::Band, 1250.0, 1.1, SR, false);
        add(&mut x, at, &y, a);
    }
    peak(&mut x, 0.5);
    put(Snd::Raven, mono(x));
    // собака: короткий лай, трижды
    let mut x = vec![0.0f32; samples(1.3)];
    for (at, f, len, a) in [(0.0, 330.0, 0.17, 1.0), (0.34, 345.0, 0.16, 0.9), (0.86, 320.0, 0.2, 0.8)] {
        let m = samples(len);
        let mut p = 0.0;
        let mut y: Vec<f32> = (0..m)
            .map(|i| {
                let t = i as f64 / m as f64;
                p += f * (1.0 + 0.5 * (PI * (t * 1.6).min(1.0)).sin() - 0.25 * t) / SR;
                let q = p % 1.0;
                ((if q < 0.3 { 1.0 } else { -0.4 } + (r.next() - 0.5) * 0.7) * (i as f64 / (0.008 * SR)).min(1.0) * (-t * 3.4).exp()) as f32
            })
            .collect();
        filt(&mut y, Pass::Band, 880.0, 0.9, SR, false);
        filt(&mut y, Pass::Low, 2400.0, 0.7, SR, false);
        add(&mut x, at, &y, a);
    }
    peak(&mut x, 0.6);
    put(Snd::Dog, mono(x));
}

/// Приглушённый шум ударов: память общая на все звуки, как в игре.
struct Hiss<'a> {
    r: &'a mut Rand,
    y: [f64; 2],
}
impl Hiss<'_> {
    fn next(&mut self, i: usize, k: f64) -> f64 {
        self.y[i] += ((self.r.next() * 2.0 - 1.0) - self.y[i]) * k;
        self.y[i]
    }
}

fn hit(t: f64, f: f64, d: f64) -> f64 {
    (TAU * f * t).sin() * (-t / d).exp() * (t * 900.0).min(1.0)
}

fn shots(put: &mut impl FnMut(Snd, Sound), r: &mut Rand) {
    let mut h = Hiss { r, y: [0.0; 2] };
    let mut mk = |id: Snd, long: f64, top: f64, f: &mut dyn FnMut(f64, &mut Hiss) -> f64, h: &mut Hiss| {
        let mut x: Vec<f32> = (0..samples(long)).map(|i| f(i as f64 / SR, h) as f32).collect();
        fade(&mut x, 300);
        peak(&mut x, top);
        put(id, mono(x));
    };
    let after = |t: f64, at: f64, v: f64| if t > at { v } else { 0.0 };
    mk(Snd::Tick, 0.05, 0.5, &mut |t, h| hit(t, 2100.0, 0.004) + 0.6 * hit(t, 980.0, 0.007) + 0.2 * h.next(0, 0.5) * (-t / 0.003).exp(), &mut h);
    mk(Snd::Tock, 0.05, 0.45, &mut |t, _| hit(t, 1500.0, 0.005) + 0.7 * hit(t, 720.0, 0.008), &mut h);
    mk(Snd::Thump, 0.35, 0.8, &mut |t, h| hit(t, 62.0 - 40.0 * t, 0.07) + 0.35 * hit(t, 118.0, 0.035) + 0.5 * h.next(0, 0.06) * (-t / 0.03).exp(), &mut h);
    mk(Snd::Knock, 0.16, 0.6, &mut |t, h| hit(t, 128.0, 0.022) + 0.5 * hit(t, 236.0, 0.013) + 0.4 * h.next(0, 0.12) * (-t / 0.012).exp(), &mut h);
    mk(Snd::Clunk, 0.2, 0.6, &mut |t, _| hit(t, 92.0, 0.03) + 0.45 * hit(t, 410.0, 0.012) + after(t, 0.045, 0.4 * hit(t - 0.045, 270.0, 0.015)), &mut h);
    mk(
        Snd::Crash,
        1.3,
        0.95,
        &mut |t, h| {
            let a = 1.2 * hit(t, 58.0, 0.11) + 1.1 * h.next(0, 0.22) * (-t / 0.09).exp() + 0.35 * hit(t, 327.0, 0.12) + 0.25 * hit(t, 541.0, 0.16) + 0.16 * hit(t, 893.0, 0.11);
            a + if t > 0.14 { 0.5 * h.next(1, 0.35) * (-(t - 0.14) / 0.16).exp() * (0.5 + 0.5 * (t * 90.0).sin()) } else { 0.0 }
        },
        &mut h,
    );
    mk(Snd::Wiper, 0.62, 0.5, &mut |t, h| h.next(0, 0.10 + 0.06 * (PI * t / 0.6).sin()) * (PI * clamp01(t / 0.55)).sin().powf(1.2) + after(t, 0.55, 0.35 * hit(t - 0.55, 105.0, 0.02)), &mut h);
    // здесь в игре считается стартёр, который нигде не звучит; от него нужен только расход случайных чисел
    for _ in 0..S {
        h.next(0, 0.12);
    }
    mk(Snd::Click, 0.06, 0.5, &mut |t, _| hit(t, 820.0, 0.008) + 0.4 * hit(t, 1640.0, 0.004), &mut h);
    mk(Snd::Hover, 0.04, 0.18, &mut |t, _| hit(t, 620.0, 0.007), &mut h);
    mk(Snd::Open, 0.3, 0.4, &mut |t, _| hit(t, 392.0, 0.07) + 0.6 * after(t, 0.07, hit(t - 0.07, 587.0, 0.08)), &mut h);
    mk(
        Snd::Shutter,
        0.24,
        0.6,
        &mut |t, h| {
            let a = h.next(0, 0.6) * (-t / 0.008).exp() + 0.5 * hit(t, 1300.0, 0.006);
            a + if t > 0.085 { 0.9 * h.next(1, 0.5) * (-(t - 0.085) / 0.012).exp() + 0.4 * hit(t - 0.085, 900.0, 0.008) } else { 0.0 }
        },
        &mut h,
    );
    // шорох приёмника
    let mut x = noise(S, h.r);
    filt(&mut x, Pass::Band, 2300.0, 0.6, SR, false);
    let mut p = 0.0f64;
    for (i, x) in x.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let hiss = (*x as f64 * ((0.5 + 0.5 * (TAU * (3.0 + 5.0 * t) * t).sin()) * (t * 40.0).min(1.0) * (1.0 - smooth(0.32, 0.7, t)))) as f32;
        p += TAU * (700.0 + 900.0 * (t * 9.0).sin().powi(2)) / SR;
        *x = (hiss as f64 + 0.05 * p.sin() * (1.0 - smooth(0.2, 0.42, t)) * (t * 30.0).min(1.0)) as f32;
    }
    peak(&mut x, 0.5);
    put(Snd::Tune, mono(x));
}

/// Линейный спад в конце, не больше четверти длины.
fn fade(x: &mut [f32], n: usize) {
    let e = n.min(x.len() / 4);
    for (i, x) in x.iter_mut().rev().take(e).enumerate() {
        *x = (*x as f64 * (i as f64 / e as f64)) as f32;
    }
}

/// Девять раскатов; у ближнего сначала треск.
fn thunder(close: bool, ch: f64, r: &mut Rand) -> Vec<f32> {
    let mut x = noise(S * 9, r);
    filt(&mut x, Pass::Low, 170.0, 0.6, SR, false);
    filt(&mut x, Pass::Low, 260.0, 0.6, SR, false);
    level(&mut x, 1.0);
    let rolls: [[f64; 3]; 9] = std::array::from_fn(|i| {
        let i = i as f64;
        [0.05 + i * (0.45 + 0.35 * r.next()) + r.next() * 0.3, (0.25 + r.next() * 0.75) * (-i * 0.24).exp(), 0.35 + r.next() * 0.8]
    });
    for (i, x) in x.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let a: f64 = rolls.iter().filter(|q| t > q[0]).map(|[at, g, d]| g * ((t - at) * 16.0).min(1.0) * (-(t - at) / d).exp()).sum();
        *x = (*x as f64 * (a * (1.0 - smooth(7.4, 9.0, t)))) as f32;
    }
    if close {
        let mut c = noise(S, r);
        filt(&mut c, Pass::Band, 900.0, 0.4, SR, false);
        level(&mut c, 1.0);
        for (i, (x, c)) in x.iter_mut().zip(c).enumerate() {
            let t = i as f64 / SR;
            *x = (*x as f64 + c as f64 * 0.85 * (-t / 0.11).exp() * (t * 180.0).min(1.0) * (0.6 + 0.4 * (t * 160.0 + ch).sin())) as f32;
        }
    }
    peak(&mut x, 0.95);
    x
}

pub fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
/// Длина струны гитары в отсчётах.
const STRING: usize = 218;
/// Частота, на которой посчитан pad: петля 4 с должна быть целой.
const PAD: f64 = 261.75;

/// Нота, на которой посчитан инструмент.
pub fn base(s: Snd) -> f64 {
    match s {
        Snd::Bass => 40.0,
        Snd::Bell | Snd::Flute => 72.0,
        Snd::Gtr => 69.0 + 12.0 * (SR / (STRING as f64 + 0.5) / 440.0).log2(),
        Snd::Pad => 69.0 + 12.0 * (PAD / 440.0).log2(),
        _ => 60.0,
    }
}

fn instruments(put: &mut impl FnMut(Snd, Sound), r: &mut Rand) {
    let mut mk = |id: Snd, long: f64, top: f64, f: &mut dyn FnMut(f64, f64) -> f64| {
        let tone = hz(base(id));
        let mut x: Vec<f32> = (0..samples(long)).map(|i| f(i as f64 / SR, tone) as f32).collect();
        let e = samples(0.08);
        for (i, x) in x.iter_mut().rev().take(e).enumerate() {
            *x = (*x as f64 * (i as f64 / e as f64)) as f32;
        }
        peak(&mut x, top);
        put(id, mono(x));
    };
    mk(Snd::Keys, 3.2, 0.5, &mut |t, f| {
        (t * 260.0).min(1.0) * ((-t / 1.1).exp() * (TAU * f * t + 1.25 * (-t / 0.42).exp() * (TAU * f * t).sin()).sin() + 0.07 * (-t / 0.10).exp() * (TAU * f * 5.0 * t).sin())
    });
    mk(Snd::Bass, 1.6, 0.5, &mut |t, f| {
        (t * 130.0).min(1.0) * (-t / 0.65).exp() * ((TAU * f * t).sin() + 0.42 * (TAU * 2.0 * f * t).sin() * (-t / 0.28).exp() + 0.12 * (TAU * 3.0 * f * t).sin() * (-t / 0.12).exp())
    });
    mk(Snd::Bell, 3.6, 0.42, &mut |t, f| {
        (t * 160.0).min(1.0) * ((-t / 1.4).exp() * (TAU * f * t).sin() + 0.25 * (-t / 0.6).exp() * (TAU * 2.005 * f * t).sin() + 0.10 * (-t / 0.22).exp() * (TAU * 3.01 * f * t).sin())
    });
    mk(Snd::Flute, 2.6, 0.4, &mut |t, f| {
        let v = 0.0035 * smooth(0.35, 1.0, t) * (TAU * 4.8 * t).sin();
        let u = t + v / 4.8;
        (t * 14.0).min(1.0) * (1.0 - smooth(1.9, 2.6, t)) * ((TAU * f * u).sin() + 0.16 * (TAU * 2.0 * f * u).sin() + 0.05 * (TAU * 3.0 * f * t).sin() + 0.05 * (r.next() - 0.5))
    });
    // гитара: струна Карплуса
    let mut string = [0.0f32; STRING];
    let mut a = 0.0;
    for d in &mut string {
        a += ((r.next() * 2.0 - 1.0) - a) * 0.42;
        *d = a as f32;
    }
    let n = samples(3.4);
    let mut x: Vec<f32> = (0..n)
        .map(|i| {
            let j = i % STRING;
            let y = string[j];
            string[j] = (0.4985 * (y as f64 + string[(j + 1) % STRING] as f64)) as f32;
            y
        })
        .collect();
    let mut m = x.clone();
    filt(&mut m, Pass::Band, 210.0, 1.1, SR, false);
    mix(&mut x, &m, 0.8);
    filt(&mut x, Pass::Low, 3400.0, 0.6, SR, false);
    for (i, x) in x.iter_mut().take(40).enumerate() {
        *x = (*x as f64 * (i as f64 / 40.0)) as f32;
    }
    fade(&mut x, 3000);
    peak(&mut x, 0.5);
    let gtr = mono(x);
    // подклад: три расстроенных голоса по шесть гармоник
    let mut c = 0;
    let pad = two(|| {
        let mut x = vec![0.0f32; S * 4];
        let voices: [(f64, f64); 3] = if c == 0 { [(0.0, 1.0), (-0.75, 0.8), (1.5, 0.5)] } else { [(0.0, 1.0), (0.75, 0.8), (-1.25, 0.5)] };
        c += 1;
        for (d, g) in voices {
            for h in 1..7 {
                let h = h as f64;
                let w = TAU * ((PAD + d) * h * 4.0 + 0.5).floor() / 4.0 / SR;
                let (a, p) = (g / h.powf(2.1), r.next() * TAU);
                for (i, x) in x.iter_mut().enumerate() {
                    *x = (*x as f64 + a * (w * i as f64 + p).sin()) as f32;
                }
            }
        }
        peak(&mut x, 0.4);
        x
    });
    mk(Snd::Drum, 0.35, 0.6, &mut |t, _| (TAU * (48.0 * t + 3.2 * (1.0 - (-t / 0.03).exp()))).sin() * (-t / 0.11).exp() * (t * 700.0).min(1.0));
    mk(Snd::Rim, 0.12, 0.4, &mut |t, _| ((TAU * 1700.0 * t).sin() * 0.6 + (TAU * 620.0 * t).sin()) * (-t / 0.014).exp() * (t * 1500.0).min(1.0));
    let mut a = 0.0;
    mk(Snd::Hat, 0.12, 0.22, &mut |t, _| {
        let w = r.next() * 2.0 - 1.0;
        let y = w - a;
        a = w;
        y * (-t / 0.022).exp() * (t * 900.0).min(1.0)
    });
    mk(Snd::Brush, 0.3, 0.3, &mut |t, _| {
        a += ((r.next() * 2.0 - 1.0) - a) * 0.5;
        a * (PI * clamp01(t / 0.28)).sin().powi(2)
    });
    put(Snd::Gtr, gtr);
    put(Snd::Pad, pad);
}
