//! Какая машина чьим голосом звучит, и сам голос: все петли записи играют сразу, слышны одна или две соседние.
use crate::{
    bank::{Bank, Snd},
    node::{Mono, N, Param, SILENCE},
};
use sputnik_core::kit::{Rand, clamp, clamp01, smooth};
use std::f64::consts::FRAC_PI_2;

pub struct Voice {
    pub id: &'static str,
    /// Номер в `ENGINES`.
    pub bank: usize,
    /// Множитель оборотов.
    pub k: f64,
    pub vol: f64,
    /// Сколько верхов.
    pub open: f64,
    /// Гудок и его скорость.
    pub horn: (Snd, f64),
    /// Запуск и через сколько секунд мотор подхватил.
    pub start: (Snd, f64),
}

const PET: (Snd, f64) = (Snd::Start, 0.95);
const DIE: (Snd, f64) = (Snd::Dstart, 0.85);
const KICK: (Snd, f64) = (Snd::Kick, 0.6);
#[allow(clippy::too_many_arguments)]
const fn v(id: &'static str, bank: usize, k: f64, vol: f64, open: f64, horn: Snd, tone: f64, start: (Snd, f64)) -> Voice {
    Voice { id, bank, k, vol, open, horn: (horn, tone), start }
}
use Snd::{Bhorn as Big, Horn as Pip, Vhorn as Van};
pub static VOICES: [Voice; 18] = [
    v("bmw-e34-touring", 0, 1.0, 1.0, 1.0, Pip, 0.94, PET),
    v("mark2", 1, 1.0, 1.0, 1.1, Pip, 1.06, PET),
    v("vaz-2107", 2, 1.0, 1.0, 1.0, Pip, 1.0, PET),
    v("niva", 2, 0.96, 1.08, 1.0, Pip, 0.97, PET),
    v("vaz2109", 3, 1.15, 1.0, 1.0, Van, 1.0, PET),
    v("mosk2141", 4, 1.2, 1.0, 1.0, Van, 0.95, PET),
    v("oka", 5, 1.1, 0.9, 1.0, Van, 1.12, PET),
    v("uaz469", 6, 1.0, 1.1, 1.0, Van, 0.9, PET),
    v("buhanka", 6, 0.97, 1.15, 0.85, Van, 0.9, PET),
    v("volga", 6, 1.04, 1.0, 0.9, Pip, 0.9, PET),
    v("gazelle", 6, 1.08, 1.1, 1.0, Van, 1.0, PET),
    v("zil130", 7, 1.25, 1.2, 1.0, Big, 1.0, PET),
    v("paz3205", 7, 1.32, 1.15, 0.85, Big, 1.06, PET),
    v("ural4320", 8, 1.0, 1.3, 1.0, Big, 0.92, DIE),
    v("kamaz5410", 8, 1.05, 1.3, 1.0, Big, 0.96, DIE),
    v("mtz82", 9, 1.0, 1.25, 1.0, Big, 1.12, DIE),
    v("uralmoto", 10, 1.15, 1.1, 1.0, Van, 1.25, KICK),
    v("izh", 11, 1.3, 1.0, 1.0, Van, 1.3, KICK),
];

/// Голос по имени машины; незнакомая звучит как «семёрка».
pub fn car_index(id: &str) -> u8 {
    VOICES.iter().position(|v| v.id == id).unwrap_or(2) as u8
}
pub(crate) fn voice_at(i: u8) -> &'static Voice {
    VOICES.get(i as usize).unwrap_or(&VOICES[2])
}

/// Больше всего петель в банке.
const MOST: usize = 9;

/// Петля, которая играет всегда: беззвучная только двигает своё место.
#[derive(Clone, Copy)]
pub struct Ring {
    pub pos: f64,
    pub gain: Param,
    pub rate: Param,
}
impl Ring {
    pub fn new(pos: f64, rate: f64, fs: f64) -> Ring {
        Ring { pos, gain: Param::new(0.0, fs), rate: Param::new(rate, fs) }
    }
    /// Добавить моно-петлю в `out`. Скорость внутри блока постоянная, как в браузере.
    pub fn run(&mut self, s: &crate::bank::Sound, fs: f64, out: &mut Mono) {
        let step = self.rate.v * s.rate / fs;
        self.rate.skip(N);
        if self.gain.silent() {
            return s.pass(&mut self.pos, step, N);
        }
        let mut x = SILENCE;
        s.play(&mut self.pos, step, true, 0, &mut x);
        self.gain.scale(&mut x[..1]);
        out.iter_mut().zip(&x[0]).for_each(|(o, x)| *o += x);
    }
}

/// Звучащий мотор одной машины.
pub struct Motor {
    pub voice: &'static Voice,
    pub loops: [Ring; MOST],
    pub n: usize,
    pub out: Param,
    /// Обороты, под которые поставлены скорости.
    last: f64,
    /// Сколько отсчётов осталось гаснущему.
    left: Option<usize>,
}

impl Motor {
    /// Каждая петля начинает со случайного места.
    pub fn new(voice: u8, bank: &Bank, r: &mut Rand, fs: f64) -> Motor {
        let voice = voice_at(voice);
        let takes = &bank.engines[voice.bank];
        let mut m = Motor { voice, loops: [Ring::new(0.0, 1.0, fs); MOST], n: takes.len().min(MOST), out: Param::new(0.0, fs), last: 0.0, left: None };
        for (l, t) in m.loops.iter_mut().zip(takes) {
            l.pos = r.next() * t.sound.len() as f64;
        }
        m.out.to(voice.vol, 0.06);
        m
    }
    /// Погасить, а не оборвать.
    pub fn hush(&mut self, fs: f64) {
        if self.left.is_none() {
            self.out.to(0.0, 0.05);
            self.left = Some((0.4 * fs) as usize);
        }
    }
    pub fn dying(&self) -> bool {
        self.left.is_some()
    }
    /// Скорость и смешивание петель под обороты.
    pub fn turn(&mut self, bank: &Bank, rpm: f64) {
        let takes = &bank.engines[self.voice.bank][..self.n];
        let mut i = 0;
        while i + 2 < self.n && rpm > takes[i + 1].rpm {
            i += 1;
        }
        let w = smooth(0.2, 0.8, clamp01((rpm / takes[i].rpm).ln() / (takes[i + 1].rpm / takes[i].rpm).ln()));
        let moved = self.last == 0.0 || (rpm / self.last - 1.0).abs() > 0.0004;
        if moved {
            self.last = rpm;
        }
        for (k, (l, t)) in self.loops.iter_mut().zip(takes).enumerate() {
            if moved {
                l.rate.set(clamp(rpm / t.rpm, 0.25, 4.0), 0.022);
            }
            l.gain.to(if k == i { (w * FRAC_PI_2).cos() } else if k == i + 1 { (w * FRAC_PI_2).sin() } else { 0.0 }, 0.03);
        }
    }
    /// false: голос отзвучал.
    pub fn run(&mut self, bank: &Bank, fs: f64, out: &mut Mono) -> bool {
        let mut x = [[0.0f32; N]];
        for (l, t) in self.loops.iter_mut().zip(&bank.engines[self.voice.bank]) {
            l.run(&t.sound, fs, &mut x[0]);
        }
        self.out.scale(&mut x);
        out.iter_mut().zip(&x[0]).for_each(|(o, x)| *o += x);
        match &mut self.left {
            Some(n) => {
                *n = n.saturating_sub(N);
                *n > 0
            }
            None => true,
        }
    }
}

/// Мотор и те, что ещё гаснут после смены машины.
#[derive(Default)]
pub struct Motors(pub [Option<Motor>; 3]);
impl Motors {
    pub fn now(&mut self) -> Option<&mut Motor> {
        self.0.iter_mut().flatten().find(|m| !m.dying())
    }
    /// Новый голос; прежний гаснет. Если мест нет, пропадает самый тихий.
    pub fn change(&mut self, m: Motor, fs: f64) {
        self.0.iter_mut().flatten().for_each(|m| m.hush(fs));
        let level = |m: &Option<Motor>| m.as_ref().map_or(-1.0, |m| m.out.v);
        if let Some(slot) = self.0.iter_mut().min_by(|a, b| level(a).total_cmp(&level(b))) {
            *slot = Some(m);
        }
    }
    pub fn run(&mut self, bank: &Bank, fs: f64, out: &mut Mono) {
        for slot in &mut self.0 {
            if slot.as_mut().is_some_and(|m| !m.run(bank, fs, out)) {
                *slot = None;
            }
        }
    }
}
