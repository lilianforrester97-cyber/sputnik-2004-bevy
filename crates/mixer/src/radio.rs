//! Радио: ноты сочиняются на ходу по таблицам аккордов, три станции. Последовательность идёт по часам звука.
use crate::{
    bank::{Bank, Snd},
    fft::Reverb,
    node::{Biquad, Curve, Kind, N, Param, SILENCE, Stereo, add, pan, place},
    synth::{self, Pass, base, filt, level},
};
use sputnik_core::kit::{Rand, clamp};

pub const STATIONS: [&str; 3] = ["Радио Чуя", "Волна 104", "Ночной перевал"];
/// На сколько секунд вперёд расписаны ноты.
const AHEAD: f64 = 0.35;
/// Нот одновременно; лишние пропускаются.
const MOST: usize = 160;

/// Нота: когда, что, как громко. `dur` и `atk` в секундах, 0 значит без ограничения и без нарастания.
#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub snd: Snd,
    pub midi: f64,
    pub t: f64,
    pub vel: f64,
    pub pan: f64,
    pub dur: f64,
    pub atk: f64,
}

struct Play {
    note: Note,
    station: usize,
    /// Место в записи; None: ещё не началась.
    pos: Option<f64>,
    /// Спад после `dur`: 1 в начале.
    fade: f64,
}

type Chord = [u8; 5];
const fn c3(a: u8, b: u8, c: u8) -> Chord {
    [a, b, c, 0, 0]
}
/// Аккорды по тактам. У первой станции по три ноты, у остальных бас и четыре.
const CHUYA: [[Chord; 4]; 4] = [
    [c3(50, 53, 57), c3(46, 53, 58), c3(53, 57, 60), c3(48, 55, 64)],
    [c3(50, 57, 65), c3(55, 58, 62), c3(50, 57, 62), c3(45, 52, 61)],
    [c3(46, 53, 62), c3(48, 55, 64), c3(50, 57, 65), c3(50, 57, 60)],
    [c3(53, 60, 69), c3(48, 55, 64), c3(55, 62, 70), c3(50, 57, 65)],
];
const VOLNA: [[Chord; 4]; 3] = [
    [[45, 60, 64, 67, 71], [50, 60, 65, 69, 76], [43, 59, 65, 69, 76], [48, 59, 64, 67, 74]],
    [[53, 60, 64, 67, 72], [52, 59, 62, 67, 71], [50, 60, 65, 69, 72], [43, 59, 62, 65, 72]],
    [[50, 60, 65, 69, 76], [43, 59, 65, 69, 74], [48, 59, 64, 67, 71], [45, 60, 64, 67, 72]],
];
const NIGHT: [[Chord; 4]; 2] = [
    [[36, 55, 62, 64, 71], [33, 57, 60, 64, 67], [41, 53, 60, 64, 69], [43, 55, 60, 62, 69]],
    [[38, 57, 62, 65, 69], [34, 58, 62, 65, 69], [41, 57, 60, 65, 72], [36, 55, 60, 64, 67]],
];

/// Короткая фраза из ступеней лада.
type Motif = [Option<i8>; 32];

/// Сочинитель одной станции.
pub struct Seq {
    k: usize,
    r: Rand,
    step: u32,
    pub next: f64,
    prog: [Chord; 4],
    motif: Motif,
}

impl Seq {
    pub fn new(k: usize) -> Seq {
        Seq { k, r: Rand { key: String::new(), state: 500 + 77 * k as u32 }, step: 0, next: 0.0, prog: [[0; 5]; 4], motif: [None; 32] }
    }
    fn motif(&mut self, len: usize, dense: f64) {
        self.motif = [None; 32];
        let mut d = (self.r.next() * 5.0).floor();
        for i in 0..len {
            if self.r.next() < dense * if i % 2 == 1 { 0.6 } else { 1.15 } {
                d = clamp(d + ((self.r.next() - 0.5) * 4.2 + 0.5).floor(), -2.0, 7.0);
                self.motif[i] = Some(d as i8);
            }
        }
    }
    /// Сочинить всё, что прозвучит до `now + 0,35`.
    pub fn run(&mut self, now: f64, note: &mut impl FnMut(Note)) {
        if self.next < now {
            self.next = now + 0.06;
        }
        while self.next < now + AHEAD {
            let t = self.next + 0.004 * self.r.next();
            let s = self.step as usize;
            self.step += 1;
            match self.k {
                0 => self.chuya(s, t, note),
                1 => self.volna(s, t, note),
                _ => self.night(s, t, note),
            }
        }
    }
    /// Гитара перебором и флейта, 74 удара, восьмые.
    fn chuya(&mut self, s: usize, t: f64, note: &mut impl FnMut(Note)) {
        let e = 60.0 / 74.0 / 2.0;
        self.next += e;
        let i = s % 8;
        if s.is_multiple_of(32) {
            self.prog = CHUYA[(self.r.next() * 4.0) as usize];
        }
        if s.is_multiple_of(64) {
            self.motif(16, 0.42);
        }
        let c = self.prog[s / 8 % 4];
        let p = [0, 1, 2, 1, 3, 1, 2, 1][i];
        let m = if p == 3 { c[2] + 12 } else { c[p] + if p == 0 && c[0] < 45 { 12 } else { 0 } };
        let vel = if i == 0 { 0.62 } else if i == 4 { 0.48 } else { 0.36 } * (0.85 + 0.3 * self.r.next());
        note(Note { snd: Snd::Gtr, midi: m.into(), t, vel, pan: if p > 0 { 0.18 } else { -0.12 }, dur: 0.0, atk: 0.0 });
        if i == 0 {
            for q in &c[..3] {
                note(Note { snd: Snd::Pad, midi: (q + if *q < 52 { 12 } else { 0 }).into(), t, vel: 0.055, pan: 0.0, dur: e * 7.5, atk: 0.7 });
            }
        }
        if let Some(d) = self.motif[s % 16].filter(|_| s / 64 % 3 != 2 && s % 32 <= 27) {
            note(Note { snd: Snd::Flute, midi: tone([62, 65, 67, 69, 72], d), t, vel: 0.17, pan: 0.05, dur: e * (1.2 + self.r.next()), atk: 0.03 });
        }
    }
    /// Медленный джаз, 82 удара, шестнадцатые с качанием.
    fn volna(&mut self, s: usize, t: f64, note: &mut impl FnMut(Note)) {
        let e = 60.0 / 82.0 / 4.0;
        let i = s % 16;
        self.next += e * if s % 2 == 1 { 0.86 } else { 1.14 };
        if s.is_multiple_of(64) {
            self.prog = VOLNA[(self.r.next() * 3.0) as usize];
        }
        if s.is_multiple_of(128) {
            self.motif(32, 0.30);
        }
        let c = self.prog[s / 16 % 4];
        let mut hit = |snd, midi: f64, t, vel, pan, dur| note(Note { snd, midi, t, vel, pan, dur, atk: 0.0 });
        if i == 0 || (i == 6 && self.r.next() < 0.7) || (i == 11 && self.r.next() < 0.45) {
            for (j, q) in c.iter().enumerate().skip(1) {
                let j = j as f64;
                hit(Snd::Keys, (*q).into(), t + j * 0.006, if i > 0 { 0.10 } else { 0.145 } * (0.85 + 0.3 * self.r.next()), (j - 2.5) * 0.12, e * if i > 0 { 3.0 } else { 5.0 });
            }
        }
        if i == 0 || i == 10 || (i == 7 && self.r.next() < 0.35) {
            let m = c[0] - if c[0] > 47 { 12 } else { 0 } + if i == 7 { 7 } else { 0 };
            hit(Snd::Bass, m.into(), t, if i > 0 { 0.34 } else { 0.46 }, 0.0, e * 4.5);
        }
        if i == 0 || (i == 9 && self.r.next() < 0.6) {
            hit(Snd::Drum, 60.0, t, 0.42, 0.0, 0.0);
        }
        if i == 4 || i == 12 {
            hit(Snd::Rim, 60.0, t, 0.13, 0.1, 0.0);
        }
        if i % 2 == 0 {
            hit(Snd::Hat, if i % 4 == 0 { 62.0 } else { 60.0 }, t, 0.085 + 0.05 * self.r.next(), -0.2, 0.0);
        }
        if i == 4 || i == 12 {
            hit(Snd::Brush, 60.0, t - 0.02, 0.10, 0.2, 0.0);
        }
        if let Some(d) = self.motif[s % 32].filter(|_| (s / 128).is_multiple_of(2)) {
            hit(Snd::Bell, tone([64, 67, 69, 72, 74], d), t, 0.13 * (0.8 + 0.4 * self.r.next()), 0.22, e * 5.0);
        }
    }
    /// Долгие аккорды, редкие колокольчики.
    fn night(&mut self, s: usize, t: f64, note: &mut impl FnMut(Note)) {
        let e = 0.5;
        let i = s % 16;
        self.next += e;
        if s.is_multiple_of(64) {
            self.prog = NIGHT[(self.r.next() * 2.0) as usize];
            self.motif(32, 0.22);
        }
        let c = self.prog[s / 16 % 4];
        let mut hit = |snd, midi: f64, t, vel, pan, dur, atk| note(Note { snd, midi, t, vel, pan, dur, atk });
        if i == 0 {
            for (j, q) in c.iter().enumerate().skip(1) {
                hit(Snd::Pad, (*q).into(), t, 0.12, (j as f64 - 2.5) * 0.25, e * 15.0, 2.4);
            }
            hit(Snd::Bass, (c[0] + 12).into(), t, 0.26, 0.0, e * 10.0, 0.0);
        }
        if let Some(d) = self.motif[s % 32] {
            let m = tone([60, 62, 64, 67, 69], d) + 12.0;
            hit(Snd::Bell, m, t, 0.12, (self.r.next() - 0.5) * 0.8, 0.0, 0.0);
            if self.r.next() < 0.5 {
                hit(Snd::Bell, m, t + e * 1.5, 0.05, self.r.next() - 0.5, 0.0, 0.0);
            }
        }
        if i == 8 && self.r.next() < 0.6 {
            let q = c[1 + (self.r.next() * 4.0) as usize] + 12;
            hit(Snd::Keys, q.into(), t, 0.07, -0.2, 0.0, 0.0);
        }
    }
}

/// Ступень лада в ноту.
fn tone(scale: [u8; 5], d: i8) -> f64 {
    scale[d.rem_euclid(5) as usize] as f64 + 12.0 * d.div_euclid(5) as f64
}

struct Station {
    seq: Seq,
    gain: Param,
    /// Когда включить: шорох настройки сначала.
    wake: Option<f64>,
}

/// Приёмник: ноты, шорох, реверберация, маленький динамик.
pub struct Radio {
    stations: [Station; 3],
    notes: Vec<Play>,
    now: Option<usize>,
    reverb: Reverb,
    high: Biquad,
    curve: Curve,
    mid: Biquad,
    low: Biquad,
}

impl Radio {
    pub fn new(fs: f64, r: &mut Rand) -> Radio {
        Radio {
            stations: [0, 1, 2].map(|k| Station { seq: Seq::new(k), gain: Param::new(if k == 0 { 1.0 } else { 0.0 }, fs), wake: None }),
            notes: Vec::with_capacity(MOST),
            now: Some(0),
            reverb: Reverb::new(&room(fs, r)),
            high: Biquad::new(Kind::High, 130.0, 0.7, fs),
            curve: Curve::radio(),
            mid: Biquad::new(Kind::Peak(1.5), 950.0, 0.8, fs),
            low: Biquad::new(Kind::Low, 5200.0, 0.6, fs),
        }
    }
    pub fn on(&self) -> bool {
        self.now.is_some()
    }
    /// Переключить. true: станция сменилась, нужен шорох настройки.
    pub fn tune(&mut self, to: Option<u8>, now: f64) -> bool {
        let to = to.map(|k| k as usize % STATIONS.len());
        if to == self.now {
            return false;
        }
        self.now = to;
        for (k, s) in self.stations.iter_mut().enumerate() {
            if to == Some(k) {
                s.wake = Some(now + 0.3);
                s.seq.next = s.seq.next.max(now + 0.25);
            } else {
                s.wake = None;
                s.gain.to(0.0, 0.03);
            }
        }
        true
    }
    /// Дописать ноты включённой станции.
    pub fn compose(&mut self, now: f64) {
        let Some(k) = self.now else { return };
        let notes = &mut self.notes;
        self.stations[k].seq.run(now, &mut |note| {
            if notes.len() < MOST {
                notes.push(Play { note, station: k, pos: None, fade: 1.0 });
            }
        });
    }
    pub fn playing(&self) -> usize {
        self.notes.len()
    }

    /// `x`: шорох настройки, `hiss`: шум эфира, идёт сразу в динамик. Результат остаётся в `x`.
    pub fn run(&mut self, bank: &Bank, fs: f64, now: f64, x: &mut Stereo, hiss: &Stereo) {
        let mut sum = [SILENCE; 3];
        for s in &mut self.stations {
            if s.wake.is_some_and(|t| now >= t) {
                s.wake = None;
                s.gain.to(1.0, 0.12);
            }
        }
        let end = now + N as f64 / fs;
        let mut i = 0;
        while i < self.notes.len() {
            let p = &mut self.notes[i];
            if p.note.t >= end || p.run(bank, fs, now, self.stations[p.station].gain.silent(), &mut sum[p.station]) {
                i += 1;
            } else {
                self.notes.swap_remove(i);
            }
        }
        let mut room = SILENCE;
        for (k, (s, sum)) in self.stations.iter_mut().zip(&mut sum).enumerate() {
            if s.gain.silent() {
                continue;
            }
            s.gain.scale(sum);
            let vol = [0.95, 1.05, 1.5][k];
            add(x, sum, vol);
            add(&mut room, sum, vol * [0.35, 0.22, 0.6][k] * 0.5);
        }
        self.reverb.run(&room, x);
        add(x, hiss, 1.0);
        self.high.run(x);
        self.curve.run(x);
        self.mid.run(x);
        self.low.run(x);
    }
}

impl Play {
    /// Добавить блок ноты. false: кончилась.
    fn run(&mut self, bank: &Bank, fs: f64, now: f64, mute: bool, out: &mut Stereo) -> bool {
        let (n, s) = (self.note, bank.get(self.note.snd));
        let from = ((n.t - now) * fs).ceil().max(0.0) as usize;
        if from >= N {
            return true;
        }
        let tail = if n.atk > 0.0 { (n.atk * 0.6, n.atk * 4.0) } else { (0.08, 0.5) };
        if n.dur > 0.0 && now > n.t + n.dur + tail.1 {
            return false;
        }
        let step = 2f64.powf((n.midi - base(n.snd)) / 12.0) * s.rate / fs;
        let lap = n.snd == Snd::Pad;
        // начало попадает между отсчётами: первый берётся чуть позже начала записи
        let pos = self.pos.get_or_insert((now + from as f64 / fs - n.t).max(0.0) * fs * step);
        if mute {
            // станция выключена: нота идёт дальше молча
            *pos += step * (N - from) as f64;
            if lap {
                *pos %= s.len() as f64;
            }
            return *pos < s.len() as f64;
        }
        let mut x = SILENCE;
        let live = s.play(pos, step, lap, from, &mut x);
        let mut g = [0.0f32; N];
        let k = (-1.0 / (tail.0 * fs)).exp();
        for (i, g) in g.iter_mut().enumerate().skip(from) {
            let t = now + i as f64 / fs - n.t;
            if n.dur > 0.0 && t > n.dur {
                self.fade *= k;
            }
            *g = (n.vel * self.fade * if t < n.atk { t.max(0.0) / n.atk } else { 1.0 }) as f32;
        }
        if !s.wide() {
            x[1] = x[0];
        }
        x.iter_mut().for_each(|x| x.iter_mut().zip(&g).for_each(|(x, g)| *x *= g));
        if n.pan == 0.0 {
            add(out, &x, 1.0);
        } else {
            let p = pan(n.pan, s.wide());
            place(&x, p, p, out);
        }
        live
    }
}

/// Импульс комнаты: шум со спадом 0,55 с. Уровень такой, каким его делает нормировка браузера.
fn room(fs: f64, r: &mut Rand) -> [Vec<f32>; 2] {
    let n = (fs * 2.0) as usize;
    let mut ir = [0, 1].map(|_| {
        let mut x = synth::noise(n, r);
        for (i, x) in x.iter_mut().enumerate() {
            *x = (*x as f64 * (-(i as f64) / fs / 0.55).exp()) as f32;
        }
        filt(&mut x, Pass::Low, 2600.0, 0.6, fs, false);
        x
    });
    ir.iter_mut().for_each(|x| level(x, 0.00125 * 44100.0 / fs));
    ir
}
