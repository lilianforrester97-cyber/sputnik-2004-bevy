//! Микшер: источники, шины, эхо, компрессор и ограничитель. Схема в разделе 4 описания.
//!
//! моторный тракт, дорога, удары, гудок -> engine; природа, гром, эхо -> nature; радио -> radio; меню мимо них.
//! Всё вместе: gate -> master -> компрессор -> ограничитель.
use crate::{
    bank::{Bank, Snd},
    cars::{Motors, Ring},
    node::{Biquad, Curve, Echo, Kind, N, Param, Press, SILENCE, Stereo, add, pan, place},
    radio::Radio,
    rules::Mind,
    state::{Msg, State, Ui, Volume},
};
use Kind::{Band, High, Low, Peak};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bus {
    Engine,
    Nature,
    /// Чужая машина.
    Other,
    /// Вход приёмника.
    Radio,
    /// Шум эфира: сразу в динамик приёмника, мимо реверберации.
    Hiss,
    Ui,
}

/// Постоянные петли. Порядок как в `BEDS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bed {
    Asphalt,
    Hum,
    Hiss,
    Gravel,
    Dirt,
    Grass,
    Snow,
    Splash,
    Aero,
    Scrape,
    Squeal,
    Otire,
    Rain,
    Roof,
    River,
    Wind,
    Leaves,
    Howl,
    Howl2,
    Cricket,
    Rhiss,
}

type Eq = (Kind, f64, f64);
/// Звук, шина, фильтры от громкости к источнику, скорость, с какой секунды.
type Row = (Snd, Bus, &'static [Eq], f64, f64);
#[rustfmt::skip]
const BEDS: [Row; 21] = [
    (Snd::Pink, Bus::Engine, &[(Low, 700.0, 0.6), (High, 70.0, 0.6)], 0.8, 0.0),
    (Snd::Low, Bus::Engine, &[(Peak(7.0), 118.0, 1.6), (Low, 330.0, 0.6)], 1.1, 1.3),
    (Snd::White, Bus::Engine, &[(Band, 3400.0, 0.5), (Low, 6800.0, 0.6)], 0.9, 0.7),
    (Snd::Gravel, Bus::Engine, &[(Low, 5200.0, 0.5)], 0.8, 0.0),
    (Snd::Low, Bus::Engine, &[(Low, 420.0, 0.7)], 1.5, 2.2),
    (Snd::Pink, Bus::Engine, &[(Band, 1900.0, 0.5)], 0.9, 2.0),
    (Snd::Stones, Bus::Engine, &[(Low, 850.0, 0.6), (High, 120.0, 0.6)], 0.55, 1.1),
    (Snd::White, Bus::Engine, &[(Band, 900.0, 0.4)], 0.6, 1.9),
    (Snd::Pink, Bus::Engine, &[(Band, 420.0, 0.45), (Low, 1500.0, 0.6)], 0.7, 3.1),
    (Snd::Stones, Bus::Engine, &[(Band, 1100.0, 0.6)], 1.3, 0.4),
    (Snd::Squeal, Bus::Engine, &[(Low, 3000.0, 0.6)], 1.0, 0.0),
    (Snd::Pink, Bus::Other, &[(Low, 1500.0, 0.5), (High, 90.0, 0.6)], 0.9, 2.6),
    (Snd::Rain, Bus::Nature, &[(Low, 7600.0, 0.5)], 1.0, 0.0),
    (Snd::Roof, Bus::Nature, &[(Low, 1700.0, 0.6)], 1.0, 0.0),
    (Snd::River, Bus::Nature, &[(Low, 3200.0, 0.5)], 1.0, 0.0),
    (Snd::Low, Bus::Nature, &[(Low, 420.0, 0.8)], 0.8, 4.0),
    (Snd::Pink, Bus::Nature, &[(Band, 2600.0, 0.45)], 1.0, 1.7),
    (Snd::Pink, Bus::Nature, &[(Band, 520.0, 7.0), (Band, 560.0, 2.0)], 1.0, 3.3),
    (Snd::Pink, Bus::Nature, &[(Band, 760.0, 9.0), (Band, 760.0, 2.0)], 0.9, 0.9),
    (Snd::Cricket, Bus::Nature, &[(Low, 5200.0, 0.5)], 1.0, 0.0),
    (Snd::White, Bus::Hiss, &[(Band, 2600.0, 0.5)], 1.0, 1.1),
];

/// Одна постоянная петля с фильтрами.
pub struct Loop {
    snd: Snd,
    bus: Bus,
    pub ring: Ring,
    /// Первый фильтр стоит последним в цепи.
    pub eq: [Option<Biquad>; 2],
}

impl Loop {
    fn new((snd, bus, eq, rate, at): &Row, bank: &Bank, fs: f64) -> Loop {
        let s = bank.get(*snd);
        let make = |i: usize| eq.get(i).map(|(k, f, q)| Biquad::new(*k, *f, *q, fs));
        Loop { snd: *snd, bus: *bus, ring: Ring::new((at % s.seconds()) * s.rate, *rate, fs), eq: [make(0), make(1)] }
    }
    fn run(&mut self, bank: &Bank, fs: f64, out: &mut Stereo) {
        let s = bank.get(self.snd);
        let r = &mut self.ring;
        let step = r.rate.v * s.rate / fs;
        r.rate.skip(N);
        if r.gain.silent() {
            // не слышно: петля идёт дальше, фильтры ждут с пустой памятью
            for q in self.eq.iter_mut().flatten() {
                q.f.skip(N);
                q.clear();
            }
            return s.pass(&mut r.pos, step, N);
        }
        let mut x = SILENCE;
        s.play(&mut r.pos, step, true, 0, &mut x);
        let used = &mut x[..s.ch.len()];
        for q in self.eq.iter_mut().rev().flatten() {
            q.run(used);
        }
        r.gain.scale(used);
        if !s.wide() {
            x[1] = x[0];
        }
        add(out, &x, 1.0);
    }
}

/// Разовый звук.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub snd: Snd,
    pub bus: Bus,
    pub gain: f64,
    pub rate: f64,
    /// 0: без панорамы и без потери 3 дБ.
    pub pan: f64,
    /// Через сколько секунд.
    pub wait: f64,
    /// Срез ФНЧ, 0 без него.
    pub low: f64,
    pub echo: f64,
}
impl Shot {
    pub fn new(snd: Snd, bus: Bus, gain: f64) -> Shot {
        Shot { snd, bus, gain, rate: 1.0, pan: 0.0, wait: 0.0, low: 0.0, echo: 0.0 }
    }
}

struct Fly {
    shot: Shot,
    /// Отсчётов до начала.
    wait: usize,
    pos: f64,
    low: Option<Biquad>,
}

impl Fly {
    /// false: отзвучал.
    fn run(&mut self, bank: &Bank, fs: f64, out: &mut Stereo, echo: &mut Stereo) -> bool {
        if self.wait >= N {
            self.wait -= N;
            return true;
        }
        let from = std::mem::take(&mut self.wait);
        let (s, q) = (bank.get(self.shot.snd), &self.shot);
        let mut x = SILENCE;
        let live = s.play(&mut self.pos, q.rate * s.rate / fs, false, from, &mut x);
        let used = &mut x[..s.ch.len()];
        used.iter_mut().flatten().for_each(|v| *v *= q.gain as f32);
        if let Some(f) = &mut self.low {
            f.run(used);
        }
        if !s.wide() {
            x[1] = x[0];
        }
        let mut wet = SILENCE;
        if q.pan == 0.0 {
            wet = x;
        } else {
            let p = pan(q.pan, s.wide());
            place(&x, p, p, &mut wet);
        }
        add(out, &wet, 1.0);
        if q.echo > 0.0 {
            add(echo, &wet, q.echo as f32);
        }
        live
    }
}

/// Разовых звуков сразу; лишние пропускаются.
const SHOTS: usize = 48;

/// Тракт своей машины: петли -> два ФНЧ от газа -> насыщение -> кузов -> громкость -> панорама.
pub struct Own {
    pub motors: Motors,
    pub f1: Biquad,
    pub f2: Biquad,
    curve: Curve,
    high: Biquad,
    body: Biquad,
    pub out: Param,
    pub pan: Param,
    /// Обычный, легковой и грузовой.
    pub horns: [Ring; 3],
}

/// Чужая машина: мотор, гудок и шины -> громкость -> ФНЧ -> панорама.
pub struct Passing {
    pub motors: Motors,
    pub key: Option<u32>,
    pub out: Param,
    pub low: Biquad,
    pub pan: Param,
    pub horns: [Ring; 3],
}
const HORNS: [Snd; 3] = [Snd::Horn, Snd::Vhorn, Snd::Bhorn];

/// Громкость шины и приглушение по режиму.
pub struct Fader {
    pub vol: Param,
    pub mode: Param,
}

pub struct Mixer {
    pub bank: Arc<Bank>,
    pub fs: f64,
    /// Отсчётов с начала.
    clock: u64,
    pub beds: [Loop; 21],
    pub own: Own,
    pub other: Passing,
    shots: Vec<Fly>,
    echo: Echo,
    pub radio: Radio,
    /// engine, nature, radio
    pub faders: [Fader; 3],
    pub master: Param,
    pub gate: Param,
    press: Press,
    limit: Curve,
    pub mind: Mind,
    pub(crate) off: bool,
    /// Сколько секунд ещё считать звук при `off`.
    awake: f64,
    /// Готовый блок и сколько из него уже отдано.
    block: Stereo,
    used: usize,
    /// Для проверок: сюда пишутся разовые звуки, пока есть место. В игре места нет.
    pub log: Vec<Shot>,
}

impl Mixer {
    pub fn new(bank: Arc<Bank>, fs: f64) -> Mixer {
        let mut mind = Mind::new(bank.seed);
        let v = Volume::default();
        let horns = || HORNS.map(|_| Ring::new(0.0, 1.0, fs));
        let fader = |v: f64| Fader { vol: Param::new(v, fs), mode: Param::new(1.0, fs) };
        Mixer {
            beds: BEDS.each_ref().map(|b| Loop::new(b, &bank, fs)),
            own: Own {
                motors: Motors::default(),
                f1: Biquad::new(Low, 900.0, 0.55, fs),
                f2: Biquad::new(Low, 1400.0, 0.6, fs),
                curve: Curve::motor(),
                high: Biquad::new(High, 28.0, 0.6, fs),
                body: Biquad::new(Peak(3.5), 92.0, 0.9, fs),
                out: Param::new(0.0, fs),
                pan: Param::new(0.0, fs),
                horns: horns(),
            },
            other: Passing { motors: Motors::default(), key: None, out: Param::new(0.0, fs), low: Biquad::new(Low, 2000.0, 0.5, fs), pan: Param::new(0.0, fs), horns: horns() },
            shots: Vec::with_capacity(SHOTS),
            echo: Echo::new(fs),
            radio: Radio::new(fs, &mut mind.r),
            faders: [fader(v.engine), fader(v.nature), fader(v.radio)],
            master: Param::new(v.master, fs),
            gate: Param::new(1.0, fs),
            press: Press::new(fs),
            limit: Curve::limit(),
            mind,
            off: false,
            awake: 0.0,
            block: SILENCE,
            used: N,
            log: Vec::new(),
            clock: 0,
            bank,
            fs,
        }
    }

    /// Секунд звука с начала; стоит, пока микшер выключен.
    pub fn now(&self) -> f64 {
        self.clock as f64 / self.fs
    }
    pub fn bed(&mut self, b: Bed) -> &mut Loop {
        &mut self.beds[b as usize]
    }

    /// Посылка из игры.
    pub fn take(&mut self, m: Msg) {
        match m {
            Msg::State(s) => self.update(&s),
            Msg::Ui(u) => self.ui(u),
        }
    }

    /// Состояние игры раз в кадр. `dt` нужен настоящий, выделений памяти нет.
    pub fn update(&mut self, s: &State) {
        if s.off != self.off {
            self.off = s.off;
            // гаснет за 320 мс, потом микшер стоит
            self.awake = 0.32;
            self.gate.to(if s.off { 0.0 } else { 1.0 }, if s.off { 0.05 } else { 0.12 });
        }
        let v = &s.volume;
        self.master.to(v.master.clamp(0.0, 1.0), 0.04);
        for (f, v) in self.faders.iter_mut().zip([v.engine, v.nature, v.radio]) {
            f.vol.to(v.clamp(0.0, 1.0), 0.04);
        }
        if self.radio.tune(s.radio, self.now()) {
            self.shot(Shot::new(Snd::Tune, Bus::Radio, if s.radio.is_some() { 0.34 } else { 0.12 }));
        }
        if !self.off {
            self.rules(s);
        }
    }

    /// Звук кнопки. Будит остановленный микшер на 0,7 с.
    pub fn ui(&mut self, u: Ui) {
        let snd = match u {
            Ui::Click => Snd::Click,
            Ui::Hover => Snd::Hover,
            Ui::Open => Snd::Open,
            Ui::Shutter => Snd::Shutter,
        };
        if self.off {
            self.awake = 0.7;
        }
        self.shot(Shot::new(snd, Bus::Ui, 1.0));
    }

    pub(crate) fn shot(&mut self, q: Shot) {
        if self.log.len() < self.log.capacity() {
            self.log.push(q);
        }
        if self.shots.len() < SHOTS {
            let low = (q.low > 0.0).then(|| Biquad::new(Low, q.low, 0.5, self.fs));
            self.shots.push(Fly { shot: q, wait: (q.wait * self.fs) as usize, pos: 0.0, low });
        }
    }

    /// Стерео вперемежку: L, R, L, R. Любая длина, без выделения памяти.
    pub fn render(&mut self, out: &mut [f32]) {
        for o in out.chunks_mut(2) {
            if self.used == N {
                self.fill();
            }
            for (o, b) in o.iter_mut().zip(&self.block) {
                *o = b[self.used];
            }
            self.used += 1;
        }
    }

    fn fill(&mut self) {
        self.used = 0;
        if self.off {
            if self.awake <= 0.0 {
                self.block = SILENCE;
                return;
            }
            self.awake -= N as f64 / self.fs;
        }
        let now = self.now();
        if self.mind.music {
            self.radio.compose(now);
        }
        let Mixer { bank, fs, beds, own, other, shots, echo, radio, faders, .. } = self;
        let (bank, fs) = (&**bank, *fs);
        let mut bus = [SILENCE; 6];
        let mut far = SILENCE;
        for b in beds {
            b.run(bank, fs, &mut bus[b.bus as usize]);
        }
        let mut i = 0;
        while i < shots.len() {
            let q = &mut shots[i];
            if q.run(bank, fs, &mut bus[q.shot.bus as usize], &mut far) {
                i += 1;
            } else {
                shots.swap_remove(i);
            }
        }
        own.run(bank, fs, &mut bus[Bus::Engine as usize], &mut far);
        let mut o = bus[Bus::Other as usize];
        other.run(bank, fs, &mut o, &mut bus[Bus::Engine as usize]);
        echo.run(&far, &mut bus[Bus::Nature as usize]);
        let hiss = bus[Bus::Hiss as usize];
        radio.run(bank, fs, now, &mut bus[Bus::Radio as usize], &hiss);

        let mut x = SILENCE;
        for (f, b) in faders.iter_mut().zip([Bus::Engine, Bus::Nature, Bus::Radio]) {
            let b = &mut bus[b as usize];
            f.mode.scale(b);
            f.vol.scale(b);
            add(&mut x, b, 1.0);
        }
        self.gate.scale(&mut x);
        add(&mut x, &bus[Bus::Ui as usize], 0.5);
        self.master.scale(&mut x);
        self.press.run(&mut x);
        // ×0,5 перед кривой, в самой кривой ×2
        x.iter_mut().flatten().for_each(|v| *v = self.limit.at(*v * 0.5));
        self.block = x;
        self.clock += N as u64;
    }
}

impl Own {
    fn run(&mut self, bank: &Bank, fs: f64, out: &mut Stereo, far: &mut Stereo) {
        let mut x = SILENCE;
        self.motors.run(bank, fs, &mut x[0]);
        let one = &mut x[..1];
        self.f2.run(one);
        self.f1.run(one);
        self.curve.run(one);
        self.high.run(one);
        self.body.run(one);
        self.out.scale(one);
        let a = pan(self.pan.v, false);
        self.pan.skip(N);
        x[1] = x[0];
        place(&x, a, pan(self.pan.v, false), out);
        // гудок идёт мимо тракта и слышен в эхе долины
        let mut h = SILENCE;
        for (r, s) in self.horns.iter_mut().zip(HORNS) {
            r.run(bank.get(s), fs, &mut h[0]);
        }
        h[1] = h[0];
        add(out, &h, 1.0);
        add(far, &h, 0.25);
    }
}

impl Passing {
    /// `x`: шум её шин.
    fn run(&mut self, bank: &Bank, fs: f64, x: &mut Stereo, out: &mut Stereo) {
        let mut one = SILENCE;
        self.motors.run(bank, fs, &mut one[0]);
        for (r, s) in self.horns.iter_mut().zip(HORNS) {
            r.run(bank.get(s), fs, &mut one[0]);
        }
        let a = pan(self.pan.v, true);
        self.pan.skip(N);
        if self.out.silent() {
            self.low.f.skip(N);
            self.low.clear();
            return;
        }
        one[1] = one[0];
        add(x, &one, 1.0);
        self.out.scale(x);
        self.low.run(x);
        place(x, a, pan(self.pan.v, true), out);
    }
}

/// Номер гудка в `HORNS`.
pub(crate) fn horn(s: Snd) -> usize {
    HORNS.iter().position(|h| *h == s).unwrap_or(0)
}
