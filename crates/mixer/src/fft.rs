//! Быстрое преобразование Фурье и свёртка со стереоимпульсом для реверберации радио.
use crate::node::{N, Stereo};
use std::f64::consts::TAU;

type C = [f32; 2];

pub struct Fft {
    turn: Vec<C>,
    swap: Vec<u32>,
}

impl Fft {
    /// `n` степень двойки.
    pub fn new(n: usize) -> Fft {
        let bits = n.trailing_zeros();
        Fft {
            turn: (0..n / 2).map(|i| (TAU * i as f64 / n as f64).sin_cos()).map(|(s, c)| [c as f32, -s as f32]).collect(),
            swap: (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
        }
    }
    /// На месте, без нормировки.
    pub fn run(&self, x: &mut [C]) {
        let n = x.len();
        for (i, j) in self.swap.iter().enumerate() {
            if i < *j as usize {
                x.swap(i, *j as usize);
            }
        }
        let mut half = 1;
        while half < n {
            let step = n / 2 / half;
            for part in x.chunks_exact_mut(half * 2) {
                let (a, b) = part.split_at_mut(half);
                for ((a, b), w) in a.iter_mut().zip(b).zip(self.turn.iter().step_by(step)) {
                    let t = [b[0] * w[0] - b[1] * w[1], b[0] * w[1] + b[1] * w[0]];
                    *b = [a[0] - t[0], a[1] - t[1]];
                    *a = [a[0] + t[0], a[1] + t[1]];
                }
            }
            half *= 2;
        }
    }
}

/// Часть импульса в отсчётах: считается напрямую, остальное через БПФ с такой же задержкой, поэтому общей задержки нет.
const PART: usize = 4 * N;
const SIZE: usize = 2 * PART;

/// Свёртка левого канала с левым импульсом и правого с правым.
pub struct Reverb {
    fft: Fft,
    head: [Vec<f32>; 2],
    /// Спектры частей импульса: полусумма и полуразность каналов.
    tail: Vec<[Vec<C>; 2]>,
    /// Спектры прошлых кусков входа, по кругу.
    past: Vec<Vec<C>>,
    at: usize,
    input: Vec<C>,
    near: [Vec<f32>; 2],
    far: Vec<C>,
    over: Vec<C>,
    work: Vec<C>,
    fill: usize,
    /// Сколько кусков подряд на входе тишина.
    quiet: usize,
}

impl Reverb {
    pub fn new(ir: &[Vec<f32>; 2]) -> Reverb {
        let fft = Fft::new(SIZE);
        let zero = vec![[0.0f32; 2]; SIZE];
        let cut = |c: usize, i: usize| ir[c].get(i).copied().unwrap_or(0.0);
        let parts = ir[0].len().div_ceil(PART).max(2) - 1;
        let tail: Vec<[Vec<C>; 2]> = (0..parts)
            .map(|p| {
                let mut z = zero.clone();
                for (i, z) in z.iter_mut().take(PART).enumerate() {
                    let k = PART * (p + 1) + i;
                    *z = [cut(0, k), cut(1, k)];
                }
                fft.run(&mut z);
                // z = L + iR, отсюда спектры каналов; делитель: нормировка обратного преобразования
                let k = 1.0 / SIZE as f32;
                let mut out = [zero.clone(), zero.clone()];
                for i in 0..SIZE {
                    let (a, b) = (z[i], z[(SIZE - i) % SIZE]);
                    let l = [(a[0] + b[0]) * 0.5, (a[1] - b[1]) * 0.5];
                    let r = [(a[1] + b[1]) * 0.5, (b[0] - a[0]) * 0.5];
                    out[0][i] = [(l[0] + r[0]) * 0.5 * k, (l[1] + r[1]) * 0.5 * k];
                    out[1][i] = [(l[0] - r[0]) * 0.5 * k, (l[1] - r[1]) * 0.5 * k];
                }
                out
            })
            .collect();
        Reverb {
            fft,
            head: [0, 1].map(|c| (0..PART).map(|i| cut(c, i)).collect()),
            past: vec![zero.clone(); tail.len()],
            tail,
            at: 0,
            input: zero.clone(),
            near: [vec![0.0; SIZE], vec![0.0; SIZE]],
            far: zero[..PART].to_vec(),
            over: zero[..PART].to_vec(),
            work: zero,
            fill: 0,
            quiet: usize::MAX / 2,
        }
    }

    pub fn run(&mut self, x: &Stereo, out: &mut Stereo) {
        let at = self.fill;
        if self.quiet <= self.tail.len() + 1 || x.iter().flatten().any(|v| *v != 0.0) {
            self.quiet = self.quiet.min(self.tail.len() + 1);
        } else {
            return;
        }
        for c in 0..2 {
            for (i, v) in x[c].iter().enumerate() {
                self.input[at + i][c] = *v;
                if *v != 0.0 {
                    for (y, h) in self.near[c][at + i..].iter_mut().zip(&self.head[c]) {
                        *y += v * h;
                    }
                }
            }
            for (i, o) in out[c].iter_mut().enumerate() {
                *o += self.near[c][at + i] + self.far[at + i][c];
            }
        }
        self.fill += N;
        if self.fill == PART {
            self.turn();
        }
    }

    /// Кусок набран: его спектр в круг, по всем частям импульса считается следующий кусок хвоста.
    fn turn(&mut self) {
        self.fill = 0;
        self.quiet = if self.input[..PART].iter().all(|v| *v == [0.0; 2]) { self.quiet + 1 } else { 0 };
        for y in &mut self.near {
            y.copy_within(PART.., 0);
            y[PART..].fill(0.0);
        }
        let n = self.past.len();
        self.at = (self.at + n - 1) % n;
        self.past[self.at].copy_from_slice(&self.input);
        self.fft.run(&mut self.past[self.at]);
        self.work.fill([0.0; 2]);
        for (p, [sum, dif]) in self.tail.iter().enumerate() {
            let z = &self.past[(self.at + p) % n];
            for (i, o) in self.work.iter_mut().enumerate() {
                let (a, b, h, g) = (z[i], z[(SIZE - i) % SIZE], sum[i], dif[i]);
                o[0] += a[0] * h[0] - a[1] * h[1] + b[0] * g[0] + b[1] * g[1];
                o[1] += a[0] * h[1] + a[1] * h[0] + b[0] * g[1] - b[1] * g[0];
            }
        }
        // обратное через прямое: x(-n)
        self.fft.run(&mut self.work);
        for i in 0..PART {
            let (a, b) = (self.work[(SIZE - i) % SIZE], self.work[PART - i]);
            self.far[i] = [a[0] + self.over[i][0], a[1] + self.over[i][1]];
            self.over[i] = b;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Свёртка с импульсом обязана вернуть сам импульс, без задержки, и сумму сдвинутых для двух щелчков.
    #[test]
    fn reverb_is_convolution() {
        let n = 5000;
        let ir = [0, 1].map(|c| (0..n).map(|i| ((i * (7 + c * 4)) % 101) as f32 / 101.0 - 0.5).collect::<Vec<f32>>());
        let mut v = Reverb::new(&ir);
        let hits = [(0, 0, 1.0f32), (1, 700, -0.5), (0, 1301, 0.25)];
        let mut worst = 0.0f32;
        for b in 0..70 {
            let mut x = [[0.0f32; N]; 2];
            for (c, at, g) in hits {
                if at / N == b {
                    x[c][at % N] = g;
                }
            }
            let mut y = [[0.0f32; N]; 2];
            v.run(&x, &mut y);
            for c in 0..2 {
                for i in 0..N {
                    let t = b * N + i;
                    let want: f32 = hits.iter().filter(|h| h.0 == c && t >= h.1).map(|h| h.2 * ir[c].get(t - h.1).unwrap_or(&0.0)).sum();
                    worst = worst.max((y[c][i] - want).abs());
                }
            }
        }
        println!("свёртка: наибольшая ошибка {worst:e}");
        assert!(worst < 2e-6);
    }
}
