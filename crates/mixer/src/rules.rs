//! Формулы кадра: из состояния игры цели громкостей, скоростей и частот. Перенос `update` и всего, что он зовёт, из audio.js.
//! Порядок обращений к случайным числам тот же, что в игре: на этом стоит сверка.
use crate::{
    bank::{BIRDS, Snd},
    cars::{Motor, Ring, voice_at},
    mixer::{Bed, Bus, Mixer, Shot, horn},
    state::{Mode, State, Surface},
};
use sputnik_core::kit::{Rand, clamp, clamp01, smooth};

/// Скорость звука, м/с.
const SOUND: f64 = 340.0;
/// Один ход щёток туда и обратно, с.
pub const WIPER_PERIOD: [f64; 3] = [0.0, 1.35, 0.85];
const SURFACES: [Surface; 5] = [Surface::Asphalt, Surface::Gravel, Surface::Dirt, Surface::Grass, Surface::Water];

/// Память между кадрами.
pub struct Mind {
    pub r: Rand,
    /// Накопленное время звука.
    t: f64,
    voice: Option<u8>,
    /// Нагрузка мотора, 0..1.
    pub load: f64,
    shift: f64,
    gear: i8,
    started: bool,
    /// Когда мотор подхватит после стартёра.
    catch: f64,
    blink: bool,
    wipe: f64,
    side: bool,
    /// Доли покрытий под колёсами, сглаженные.
    soil: [f64; 5],
    knock: f64,
    hit: f64,
    thunder: f64,
    bird: f64,
    dog: f64,
    gust: f64,
    /// Был хоть один кадр, и это не пауза: радио сочиняет дальше.
    pub(crate) music: bool,
}

impl Mind {
    pub fn new(seed: u32) -> Mind {
        Mind {
            r: Rand { key: String::new(), state: seed },
            t: 0.0,
            voice: None,
            load: 0.0,
            shift: 0.0,
            gear: 0,
            started: false,
            catch: 0.0,
            blink: false,
            wipe: 0.0,
            side: false,
            soil: [1.0, 0.0, 0.0, 0.0, 0.0],
            knock: 0.0,
            hit: 0.0,
            thunder: -9.0,
            bird: 2.0,
            dog: 9.0,
            gust: 0.0,
            music: false,
        }
    }
    /// Для сверки: нагрузка, порыв, доли покрытий.
    pub fn view(&self) -> Vec<f64> {
        [self.load, self.gust].into_iter().chain(self.soil).collect()
    }
}

/// То, что нужно нескольким формулам сразу.
struct Frame<'a> {
    s: &'a State,
    dt: f64,
    now: f64,
    /// Скорость, м/с, и она же в долях от 25 м/с.
    v: f64,
    sp: f64,
    /// Громкость своей машины от расстояния до камеры.
    near: f64,
    hood: f64,
    pan: f64,
    /// Вправо от камеры.
    right: [f64; 2],
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn len(a: [f64; 3]) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}

/// Нужный гудок звучит, остальные молчат.
fn honk(l: &mut [Ring; 3], (snd, tone): (Snd, f64), on: bool, vol: f64, dop: f64) {
    let mine = horn(snd);
    for (i, h) in l.iter_mut().enumerate() {
        h.gain.to(if on && i == mine { vol } else { 0.0 }, if on { 0.012 } else { 0.03 });
    }
    l[mine].rate.to(tone * dop, 0.03);
}

impl Mixer {
    pub(crate) fn rules(&mut self, s: &State) {
        let dt = clamp(s.dt, 0.001, 0.1);
        self.mind.t += dt;
        self.mind.music = s.mode != Mode::Pause;
        let [engine, nature, radio] = match s.mode {
            Mode::Menu => [0.0, 1.0, 1.0],
            Mode::Pause => [0.08, 0.25, 0.6],
            _ => [1.0; 3],
        };
        for (f, (v, tau)) in self.faders.iter_mut().zip([(engine, 0.15), (nature, 0.2), (radio, 0.2)]) {
            f.mode.to(v, tau);
        }
        // слушатель: камера
        let (rx, rz) = (-s.ear.dir[2], s.ear.dir[0]);
        let rl = if rx.hypot(rz) > 0.0 { rx.hypot(rz) } else { 1.0 };
        let e = sub(s.car.pos, s.ear.pos);
        let de = len(e);
        let v = s.car.kmh.abs() / 3.6;
        let f = Frame {
            s,
            dt,
            now: self.now(),
            v,
            sp: v / 25.0,
            near: (1.32 / (1.0 + (de / 15.0).powf(1.4))).min(1.12),
            hood: f64::from(u8::from(s.ear.hood)),
            pan: if de > 1.5 { (e[0] * rx + e[2] * rz) / rl / de * 0.45 } else { 0.0 },
            right: [rx / rl, rz / rl],
        };
        self.engine(&f);
        self.road(&f);
        self.passing(&f);
        self.weather(&f);
        self.life(&f);
        let hiss = if self.radio.on() { 0.012 } else { 0.0 };
        self.bed(Bed::Rhiss).ring.gain.to(hiss, 0.1);
    }

    fn engine(&mut self, f: &Frame) {
        let (c, t, near, hood) = (&f.s.car, self.mind.t, f.near, f.hood);
        let menu = f.s.mode == Mode::Menu;
        if self.mind.voice != Some(c.voice) {
            if self.mind.voice.is_some() {
                self.mind.started = false;
            }
            self.mind.voice = Some(c.voice);
            self.mind.load = 0.0;
            let m = Motor::new(c.voice, &self.bank, &mut self.mind.r, self.fs);
            self.own.motors.change(m, self.fs);
        }
        let Some(x) = self.own.motors.now().map(|m| m.voice) else { return };
        if c.engine && !self.mind.started && !menu {
            self.shot(Shot::new(x.start.0, Bus::Engine, 0.42));
            self.mind.catch = f.now + x.start.1;
        }
        if !c.engine {
            self.mind.catch = f.now + 0.3;
        }
        if !menu {
            self.mind.started = c.engine;
        }
        if c.gear != self.mind.gear {
            if c.gear != 0 && self.mind.gear != 0 && c.kmh.abs() > 4.0 {
                self.mind.shift = 1.0;
                let rate = 0.95 + 0.1 * self.mind.r.next();
                self.shot(Shot { rate, ..Shot::new(Snd::Clunk, Bus::Engine, 0.07) });
            }
            self.mind.gear = c.gear;
        }
        let m = &mut self.mind;
        m.shift *= (-f.dt / 0.11).exp();
        let idle = 1.0 - smooth(850.0, 1250.0, c.rpm);
        let want = clamp01(c.throttle) * (1.0 - 0.8 * m.shift);
        m.load += (want - m.load) * (1.0 - (-f.dt / if want > m.load { 0.07 } else { 0.11 }).exp());
        let load = clamp01(m.load);
        // нагрузка считается от настоящих оборотов и отсечки, петли от оборотов с множителем машины
        let red = if c.red > 600.0 { c.red } else { 6000.0 };
        let hi = clamp01((c.rpm - 600.0) / (red - 600.0));
        let rpm = clamp(c.rpm, 240.0, 7500.0) * x.k + idle * (7.0 * (t * 5.3).sin() + 6.0 * (t * 8.9 + 1.0).sin() + 4.0 * (t * 14.3).sin());
        let loud = 0.20 + 0.80 * hi.powf(0.8);
        let on = (0.10 + 0.90 * load.powf(0.8)) * loud;
        let of = (0.72 * (1.0 - load).powf(0.9) + 0.10) * (0.27 + 0.58 * hi);
        let live = 1.0 + 0.035 * (t * 0.61).sin() + 0.03 * (t * 0.23 + 2.0).sin() + 0.02 * (t * 1.7 + 1.0).sin();
        let cut = live * x.open * (1000.0 + 2600.0 * load.powf(0.7) + 2800.0 * hi * (0.35 + 0.65 * load) + 300.0 * hood);
        let run = c.engine && f.now > m.catch;
        let own = &mut self.own;
        if let Some(m) = own.motors.now() {
            m.turn(&self.bank, rpm);
        }
        own.f1.f.to(cut, 0.05);
        own.f2.f.to(cut * 1.7, 0.05);
        own.out.to(if run { (on + of) * (0.86 + 0.10 * hood) * near * (0.6 + 0.4 * live) } else { 0.0 }, if run { 0.09 } else { 0.07 });
        own.pan.to(f.pan, 0.1);
        honk(&mut own.horns, x.horn, c.horn, 0.85 * near, 1.0);
        if c.blink != self.mind.blink {
            self.mind.blink = c.blink;
            self.shot(Shot::new(if c.blink { Snd::Tick } else { Snd::Tock }, Bus::Engine, 0.10 * near));
        }
        if c.wipers > 0 {
            let half = WIPER_PERIOD[(c.wipers as usize).min(2)] / 2.0;
            self.mind.wipe += f.dt;
            if self.mind.wipe > half {
                self.mind.wipe %= half;
                self.mind.side = !self.mind.side;
                let gain = if f.s.air.wet > 0.1 || f.s.air.rain > 0.05 { 0.10 } else { 0.16 } * near;
                let (rate, pan) = if self.mind.side { (1.04, 0.12) } else { (0.94, -0.12) };
                self.shot(Shot { rate, pan, ..Shot::new(Snd::Wiper, Bus::Engine, gain) });
            }
        } else {
            self.mind.wipe = 9.0;
        }
    }

    /// Громкость петли дороги или погоды.
    fn gain(&mut self, b: Bed, v: f64, tau: f64) {
        self.bed(b).ring.gain.to(v, tau);
    }
    fn rate(&mut self, b: Bed, v: f64, tau: f64) {
        self.bed(b).ring.rate.to(v, tau);
    }
    /// Частота фильтра: 0 ближний к громкости, 1 ближний к источнику.
    fn cut(&mut self, b: Bed, i: usize, v: f64, tau: f64) {
        if let Some(q) = &mut self.bed(b).eq[i] {
            q.f.to(v, tau);
        }
    }

    fn road(&mut self, f: &Frame) {
        let (c, g, v) = (&f.s.car, f.near, f.v);
        let k = 1.0 - (-f.dt / 0.07).exp();
        for (soil, kind) in self.mind.soil.iter_mut().zip(SURFACES) {
            let part = c.wheels.iter().filter(|w| w.ground && w.surface == kind).count() as f64 / 4.0;
            *soil += (part - *soil) * k;
        }
        let down = c.wheels.iter().any(|w| w.ground);
        let slip = if down { c.wheels.iter().filter(|w| w.ground).fold(c.slip.max(0.0), |m, w| m.max(w.slip)) } else { 0.0 };
        let [asphalt, gravel, dirt, grass, water] = self.mind.soil;
        let sc = f.s.air.snow_cover;
        let (dry, wet) = (1.0 - 0.78 * sc, f.s.air.wet * (1.0 - sc));
        let q = f.sp.min(1.5);
        let roll = smooth(0.3, 4.0, v);
        self.gain(Bed::Asphalt, asphalt * 0.25 * q.powf(1.15) * dry * g, 0.05);
        self.cut(Bed::Asphalt, 0, 420.0 + 760.0 * q, 0.1);
        self.rate(Bed::Asphalt, 0.65 + 0.4 * q, 0.1);
        self.gain(Bed::Hum, (asphalt * 0.21 + dirt * 0.3) * q.powf(1.1) * dry * g, 0.05);
        self.rate(Bed::Hum, 0.7 + 0.7 * q, 0.1);
        self.gain(Bed::Hiss, asphalt * wet * 0.21 * q.powf(1.1) * g, 0.06);
        self.gain(Bed::Gravel, (gravel * 0.50 + dirt * 0.15) * roll * (0.22 + 0.9 * q).min(1.0) * dry * g, 0.05);
        self.rate(Bed::Gravel, 0.55 + 0.6 * q, 0.08);
        self.cut(Bed::Gravel, 0, 2600.0 + 2600.0 * q - 1200.0 * wet, 0.1);
        self.gain(Bed::Dirt, (dirt * 0.55 + gravel * 0.26 + grass * 0.36) * q.powf(0.9) * dry * g, 0.05);
        self.gain(Bed::Grass, grass * 0.38 * (q * 1.5).min(1.0) * dry * g, 0.05);
        self.gain(Bed::Snow, sc * roll * (1.0 - water) * 0.55 * (0.25 + q).min(1.0) * f64::from(u8::from(down)) * g, 0.06);
        self.rate(Bed::Snow, 0.42 + 0.4 * q, 0.1);
        self.gain(Bed::Splash, water * 1.1 * (q * 2.0).min(1.0) * g, 0.05);
        self.gain(Bed::Aero, 0.22 * q * q * (1.0 + 0.35 * f.hood), 0.12);
        self.cut(Bed::Aero, 0, 380.0 + 240.0 * q, 0.15);
        self.cut(Bed::Aero, 1, 900.0 + 700.0 * q, 0.15);
        let sl = smooth(0.18, 0.8, slip) * roll;
        self.gain(Bed::Squeal, sl * asphalt * (1.0 - wet) * dry * 0.42 * g, 0.045);
        self.rate(Bed::Squeal, 0.88 + 0.16 * slip + 0.04 * q, 0.06);
        self.gain(Bed::Scrape, sl * (gravel + dirt + 0.7 * grass + 0.5 * sc + 0.45 * wet * asphalt) * 0.75 * g, 0.05);

        // подвеска: удары от приземления, на плохой дороге мелкие стуки
        if c.jolt > 0.55 && v > 1.0 && f.now > self.mind.knock {
            self.mind.knock = f.now + 0.16;
            let rate = 0.92 + 0.16 * self.mind.r.next();
            self.shot(Shot { rate, ..Shot::new(if c.jolt > 1.6 { Snd::Thump } else { Snd::Knock }, Bus::Engine, clamp(c.jolt * 0.13, 0.05, 0.5) * g) });
        }
        let bad = (gravel * 0.8 + dirt * 1.2 + grass * 1.6 + asphalt * 0.08) * q;
        if self.mind.r.next() < bad * f.dt * 3.2 && f.now > self.mind.knock {
            self.mind.knock = f.now + 0.07;
            let r = &mut self.mind.r;
            let gain = (0.05 + 0.11 * r.next()) * g;
            let rate = 0.8 + 0.5 * r.next();
            let pan = (r.next() - 0.5) * 0.7;
            self.shot(Shot { rate, pan, ..Shot::new(Snd::Knock, Bus::Engine, gain) });
        }
        if c.hit > 0.03 && f.now > self.mind.hit {
            self.mind.hit = f.now + 0.18;
            self.shot(Shot { rate: 1.12 - 0.25 * c.hit, ..Shot::new(Snd::Crash, Bus::Engine, clamp01(0.15 + c.hit * 0.85) * g) });
        }
    }

    fn passing(&mut self, f: &Frame) {
        let Some(o) = &f.s.other else {
            self.other.out.to(0.0, 0.03);
            return;
        };
        let fs = self.fs;
        let same = self.other.key == Some(o.key) && self.other.motors.now().is_some_and(|m| std::ptr::eq(m.voice, voice_at(o.voice)));
        if !same {
            self.other.key = Some(o.key);
            let m = Motor::new(o.voice, &self.bank, &mut self.mind.r, fs);
            self.other.motors.change(m, fs);
        }
        let p = &mut self.other;
        let Some(m) = p.motors.now() else { return };
        let x = m.voice;
        let e = sub(o.pos, f.s.ear.pos);
        let d = len(e).max(0.1);
        // допплер: в меню и фоторежиме слушатель стоит
        let k = if matches!(f.s.mode, Mode::Photo | Mode::Menu) { 0.0 } else { 1.0 };
        let sep = (0..3).map(|i| (o.vel[i] - f.s.car.vel[i] * k) * e[i]).sum::<f64>() / d;
        let dop = SOUND / (SOUND + clamp(sep, -120.0, 120.0));
        let far = 1.0 - smooth(140.0, 230.0, d);
        p.out.to(if d < 230.0 { 5.5 / (5.5 + d) * far * 1.5 } else { 0.0 }, 0.03);
        p.low.f.to(700.0 + 6500.0 * (-d / 42.0).exp(), 0.05);
        p.pan.to(clamp((e[0] * f.right[0] + e[2] * f.right[1]) / (d + 2.0) * 0.9, -0.9, 0.9), 0.04);
        if d > 230.0 {
            return;
        }
        m.turn(&self.bank, clamp(o.rpm, 400.0, 6500.0) * x.k * dop);
        honk(&mut p.horns, x.horn, o.horn, 1.3, dop);
        let q = clamp(o.kmh / 90.0, 0.0, 1.4);
        self.gain(Bed::Otire, 1.25 * q.powf(1.3) * (1.0 + 0.5 * f.s.air.wet), 0.05);
        self.rate(Bed::Otire, 0.9 * dop, 0.04);
    }

    fn weather(&mut self, f: &Frame) {
        let (a, t) = (&f.s.air, self.mind.t);
        let (w, rain) = (a.wind.max(0.0), a.rain.max(0.0));
        let q = f.sp.min(1.4);
        let to = 0.55 + 0.30 * (t * 0.41).sin() + 0.20 * (t * 0.97 + 2.0).sin() + 0.12 * (t * 2.3 + 1.0).sin();
        self.mind.gust += (to - self.mind.gust) * (1.0 - (-f.dt / 0.3).exp());
        let gust = clamp(self.mind.gust, 0.1, 1.2);
        self.gain(Bed::Rain, 0.40 * rain.powf(0.8) * (1.0 + 0.15 * q), 0.25);
        self.cut(Bed::Rain, 0, 5200.0 + 2400.0 * rain, 0.3);
        self.gain(Bed::Roof, (0.42 + 0.20 * f.hood) * rain.powf(0.9) * (1.0 + 0.35 * q), 0.25);
        self.gain(Bed::Wind, 0.55 * w.powf(1.3) * gust, 0.3);
        self.cut(Bed::Wind, 0, 170.0 + 330.0 * w * gust, 0.3);
        self.gain(Bed::Leaves, (0.05 + 0.34 * w * gust) * f.s.near.forest * (1.0 - 0.6 * a.snow_cover), 0.3);
        let h = smooth(0.35, 1.0, w) * (0.25 + 0.75 * a.snow) * gust;
        self.gain(Bed::Howl, 0.75 * h, 0.3);
        self.gain(Bed::Howl2, 0.42 * h * gust, 0.35);
        for i in 0..2 {
            self.cut(Bed::Howl, i, 430.0 + 210.0 * gust, 0.4);
            self.cut(Bed::Howl2, i, 620.0 + 330.0 * gust, 0.5);
        }
        let s = a.thunder_in;
        if s > 0.0 && f.now - self.mind.thunder > 0.4 {
            self.mind.thunder = f.now;
            let r = &mut self.mind.r;
            let rate = 0.86 + 0.22 * r.next();
            let pan = (r.next() - 0.5) * 0.7;
            let snd = if s < 2.6 { Snd::Thunder0 } else { Snd::Thunder1 };
            self.shot(Shot { rate, pan, wait: s, low: clamp(5200.0 / (0.5 + s), 260.0, 6000.0), ..Shot::new(snd, Bus::Nature, 0.95 * clamp(1.25 - s / 11.0, 0.22, 1.0)) });
        }
    }

    fn life(&mut self, f: &Frame) {
        let (a, n) = (&f.s.air, &f.s.near);
        let sp = clamp01(f.sp);
        let dull = clamp01(a.rain * 2.5 + a.snow * 2.5);
        let mask = 1.0 - 0.55 * sp;
        self.gain(Bed::River, 0.6 * n.river.max(0.0).powf(1.4) * (1.0 - 0.35 * sp), 0.2);
        self.cut(Bed::River, 0, 1300.0 + 2200.0 * n.river, 0.3);
        self.gain(Bed::Cricket, 0.085 * smooth(0.45, 1.0, a.night) * (1.0 - dull) * (1.0 - a.snow_cover) * mask * (1.0 - 0.5 * n.river), 0.8);
        let day = (1.0 - a.night) * (1.0 - dull) * (1.0 - 0.8 * a.snow_cover);
        let dawn = smooth(4.5, 6.0, a.time) * (1.0 - 0.72 * smooth(9.5, 12.5, a.time));
        let act = day * dawn * (0.35 + 0.65 * n.forest);
        self.mind.bird -= f.dt * (0.15 + act);
        if self.mind.bird < 0.0 {
            let r = &mut self.mind.r;
            self.mind.bird = 0.5 + 3.4 * r.next();
            if act > 0.06 {
                let crow = r.next() < 0.12;
                let pan = (r.next() - 0.5) * 1.7;
                let far = 0.35 + 0.65 * r.next();
                let snd = if crow { Snd::Raven } else { BIRDS[(r.next() * 4.0) as usize] };
                let rate = 0.9 + 0.16 * r.next();
                let gain = if crow { 0.12 } else { 0.15 } * far * mask * (0.4 + 0.6 * act);
                self.shot(Shot { rate, pan, low: 2200.0 + 4200.0 * far, echo: 0.5, ..Shot::new(snd, Bus::Nature, gain) });
            }
        }
        self.mind.dog -= f.dt * n.village;
        if self.mind.dog < 0.0 {
            let r = &mut self.mind.r;
            self.mind.dog = 7.0 + 16.0 * r.next();
            let rate = 0.85 + 0.3 * r.next();
            let pan = (r.next() - 0.5) * 1.5;
            self.shot(Shot { rate, pan, low: 1800.0, echo: 0.6, ..Shot::new(Snd::Dog, Bus::Nature, 0.16 * n.village * mask) });
        }
    }
}
