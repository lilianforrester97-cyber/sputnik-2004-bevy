//! Время суток и погода из `game/src/sky.js`: солнце, палитра, переходы погоды, молнии, редкие явления, облака.
//! Порядок действий и вызовов случайности такой же, как в игре: на нём стоит сверка в tests/sky.rs.
use crate::kit::{Rand, clamp, clamp01, lerp, smooth};
use crate::land::water_y;
use std::f64::consts::PI;
use std::sync::LazyLock;

pub type C3 = [f64; 3];

/// Цвет '#rrggbb' в линейный свет.
pub fn hex(s: &str) -> C3 {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    [16, 8, 0].map(|k| {
        let c = ((v >> k) & 255) as f64 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    })
}

struct Key {
    el: f64,
    /// зенит, горизонт, у солнца, солнце, рассеянный, ореол
    c: [C3; 6],
}

static KEYS: LazyLock<[Key; 8]> = LazyLock::new(|| {
    let k = |el, top, hor, ss, sun, amb, glow| Key { el, c: [hex(top), hex(hor), hex(ss), sun, amb, glow] };
    [
        k(-18.0, "#04060d", "#090d19", "#0a0e1b", [0.0; 3], [0.0075, 0.0100, 0.0200], [0.0; 3]),
        k(-9.0, "#0f1730", "#2a3153", "#453b56", [0.0; 3], [0.021, 0.026, 0.052], [0.02, 0.01, 0.01]),
        k(-3.5, "#43548c", "#9a8394", "#dc9178", [0.0; 3], [0.115, 0.120, 0.200], [0.18, 0.08, 0.03]),
        k(0.5, "#6c86c4", "#d9b3ae", "#ffb27c", [0.62, 0.27, 0.10], [0.215, 0.215, 0.330], [0.50, 0.24, 0.08]),
        k(6.0, "#7597d6", "#ecc7b6", "#ffc892", [1.32, 0.76, 0.32], [0.270, 0.275, 0.390], [0.55, 0.30, 0.12]),
        k(14.0, "#6f9ade", "#e2d3cd", "#ffdfb4", [1.42, 0.98, 0.52], [0.300, 0.315, 0.420], [0.40, 0.26, 0.13]),
        k(28.0, "#5f92dc", "#cfdbe6", "#e9e6da", [1.38, 1.12, 0.78], [0.330, 0.360, 0.450], [0.24, 0.18, 0.11]),
        k(60.0, "#5288d8", "#c6d8e8", "#d9e3e8", [1.34, 1.18, 0.95], [0.350, 0.390, 0.480], [0.18, 0.15, 0.11]),
    ]
});

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Storm,
    Fog,
    Snow,
}

/// Порядок переключения клавишей G.
pub const ORDER: [Weather; 5] = [Weather::Clear, Weather::Rain, Weather::Storm, Weather::Fog, Weather::Snow];

/// Числа погоды; между ними плавный переход.
#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub cloud: f64,
    pub sun: f64,
    pub haze: f64,
    pub fog: f64,
    pub fog_h: f64,
    pub wind: f64,
    pub rain: f64,
    pub snow: f64,
    pub dim: f64,
    pub tint: C3,
}

impl Weather {
    pub fn id(self) -> &'static str {
        ["clear", "rain", "storm", "fog", "snow"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["Ясно", "Дождь", "Гроза", "Туман", "Снег"][self as usize]
    }
    pub fn by_id(id: &str) -> Option<Self> {
        ORDER.into_iter().find(|w| w.id() == id)
    }
    pub fn next(self) -> Self {
        ORDER[(self as usize + 1) % 5]
    }
    #[rustfmt::skip]
    pub fn mix(self) -> Mix {
        match self {
            Weather::Clear => Mix { cloud: 0.22, sun: 1.0, haze: 0.00010, fog: 0.0010, fog_h: 20.0, wind: 0.22, rain: 0.0, snow: 0.0, tint: [1.0, 1.0, 1.0], dim: 1.0 },
            Weather::Rain => Mix { cloud: 1.0, sun: 0.05, haze: 0.00080, fog: 0.0026, fog_h: 45.0, wind: 0.5, rain: 0.75, snow: 0.0, tint: [0.90, 0.96, 1.05], dim: 0.74 },
            Weather::Storm => Mix { cloud: 1.0, sun: 0.02, haze: 0.00125, fog: 0.0030, fog_h: 60.0, wind: 1.0, rain: 1.0, snow: 0.0, tint: [0.82, 0.90, 1.06], dim: 0.52 },
            Weather::Fog => Mix { cloud: 0.7, sun: 0.30, haze: 0.0011, fog: 0.0150, fog_h: 30.0, wind: 0.1, rain: 0.0, snow: 0.0, tint: [1.0, 1.0, 1.01], dim: 0.95 },
            Weather::Snow => Mix { cloud: 1.0, sun: 0.10, haze: 0.00170, fog: 0.0030, fog_h: 60.0, wind: 0.45, rain: 0.0, snow: 0.8, tint: [0.96, 0.99, 1.06], dim: 0.92 },
        }
    }
    /// Что может прийти следом, с повторами: повтор это больший шанс.
    fn after(self) -> &'static [Weather] {
        use Weather::*;
        match self {
            Clear => &[Rain, Rain, Fog, Snow],
            Rain => &[Storm, Clear, Clear, Clear, Fog],
            Storm => &[Rain, Clear],
            Fog | Snow => &[Clear],
        }
    }
}

/// Положение солнца: высота в радианах и горизонтальные части направления. Полдень в 13:00.
pub fn sun_at(h: f64) -> (f64, f64, f64) {
    let (lat, dec) = (0.895f64, 0.03f64);
    let a = ((h - 13.0) / 12.0) * PI;
    let el = (lat.sin() * dec.sin() + lat.cos() * dec.cos() * a.cos()).asin();
    let north = lat.cos() * dec.sin() - lat.sin() * dec.cos() * a.cos();
    (el, -dec.cos() * a.sin(), -north)
}

fn len(v: C3) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}
fn unit(v: C3) -> C3 {
    let l = len(v);
    v.map(|x| x / l)
}
fn mix3(a: C3, b: C3, t: f64) -> C3 {
    [0, 1, 2].map(|j| lerp(a[j], b[j], t))
}
fn mul(a: C3, b: C3) -> C3 {
    [0, 1, 2].map(|j| a[j] * b[j])
}
/// Множитель, который при силе 0 ничего не меняет.
fn tint(a: C3, b: C3, k: f64) -> C3 {
    [0, 1, 2].map(|j| a[j] * lerp(1.0, b[j], k))
}

/// Всё, что небо отдаёт шейдерам (`U` в glsl.js).
#[derive(Clone, Copy, Debug, Default)]
pub struct Light {
    pub sun_dir: C3,
    pub sun: C3,
    pub amb: C3,
    pub amb_g: C3,
    pub top: C3,
    pub hor: C3,
    pub ss: C3,
    pub glow: C3,
    pub haze_k: f64,
    pub fog_k: f64,
    pub fog_y: f64,
    pub fog_h: f64,
    pub cloud_sh: f64,
    pub cloud_off: [f64; 2],
    pub wind: [f64; 4],
    pub sway: C3,
    pub cover: f64,
    pub sun_on: f64,
    pub moon: C3,
    pub pud: f64,
    /// Свет отбрасывает тени.
    pub casts: bool,
}

/// Состояние неба, которое видит остальная игра (`S`).
#[derive(Clone, Debug)]
pub struct Env {
    /// часы 0..24
    pub time: f64,
    /// секунды с начала игры
    pub t: f64,
    pub weather: Weather,
    /// погода меняется сама
    pub auto: bool,
    pub wind_dir: [f64; 2],
    pub rain: f64,
    pub snow: f64,
    pub wind: f64,
    pub cloud: f64,
    pub fog: f64,
    pub wet: f64,
    pub snow_cover: f64,
    pub pud: f64,
    pub flash: f64,
    /// через сколько секунд гром; больше нуля один кадр
    pub thunder_in: f64,
    pub night: f64,
    /// градусы
    pub sun_el: f64,
    pub mood: Mood,
    pub bow: f64,
}

impl Default for Env {
    fn default() -> Self {
        Self { time: 7.2, t: 0.0, weather: Weather::Clear, auto: true, wind_dir: [0.84, 0.54], rain: 0.0, snow: 0.0, wind: 0.0, cloud: 0.0, fog: 0.0, wet: 0.0, snow_cover: 0.0, pud: 0.0, flash: 0.0, thunder_in: 0.0, night: 0.0, sun_el: 0.0, mood: Mood::default(), bow: 0.0 }
    }
}

/// Настроение часа для постобработки.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mood {
    pub shade: C3,
    pub light: C3,
    pub contrast: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Meteor {
    t: f64,
    life: f64,
    b: f64,
    a: C3,
    z: C3,
    on: bool,
}

/// Редкие явления: радуга, метеоры, сияние, след самолёта.
#[derive(Clone, Debug)]
pub struct Wonders {
    wet: f64,
    bow: f64,
    hold: f64,
    met: [Meteor; 3],
    next: f64,
    rush: f64,
    night: bool,
    aur: f64,
    aur_t: f64,
    rush_at: f64,
    aur_at: f64,
    jet_t: f64,
    jet: Option<(f64, f64, f64)>,
    /// готовые значения купола
    pub aurora: f64,
    pub ma: [[f64; 4]; 3],
    pub mb: [[f64; 4]; 3],
    pub ja: C3,
    pub jb: [f64; 4],
}

impl Default for Wonders {
    fn default() -> Self {
        let m = Meteor { t: 9.0, life: 1.0, ..Default::default() };
        Self { wet: 0.0, bow: 0.0, hold: 0.0, met: [m; 3], next: 4.0, rush: 0.0, night: false, aur: 0.0, aur_t: 0.0, rush_at: 0.0, aur_at: 0.0, jet_t: 40.0, jet: None, aurora: 0.0, ma: [[0.0, 1.0, 0.0, 0.0]; 3], mb: [[0.0, 1.0, 0.0, 0.0]; 3], ja: [0.0, 1.0, 0.0], jb: [0.0, 1.0, 0.0, 0.0] }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wonder {
    Bow,
    Stars,
    Aurora,
}

/// Облако-модель: `kind` 0..4 это зерно 1..5.
#[derive(Clone, Copy, Debug)]
pub struct Cloud {
    pub kind: usize,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub scale: f64,
    pub ry: f64,
    pub k: f64,
}

/// Облачная шапка над снежной вершиной.
#[derive(Clone, Copy, Debug)]
pub struct Cap {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub k: f64,
    pub f: f64,
    pub ry: f64,
}

pub fn clouds() -> Vec<Cloud> {
    let mut r = Rand::new("clouds");
    let mut o = Vec::with_capacity(75);
    for kind in 0..5 {
        for i in 0..15 {
            let a = r.f(0.0, 6.283);
            let d = if i < 6 { r.f(1500.0, 6200.0) } else { r.f(1900.0, 7200.0) };
            let y = r.f(620.0, 1050.0) + d * 0.05;
            let scale = r.f(0.9, 1.9) * (0.7 + d / 7000.0);
            o.push(Cloud { kind, x: a.cos() * d, y, z: a.sin() * d, scale, ry: r.f(0.0, 6.283), k: r.next() });
        }
    }
    o
}

/// `width`: ширина модели облака с зерном 7 в метрах.
pub fn caps(width: f64) -> Vec<Cap> {
    [[0.0, 5000.0, 1.25, 1050.0, -0.12], [1.62, 5600.0, 1.5, 1100.0, 0.03], [4.0, 5300.0, 1.35, 960.0, 0.10]]
        .into_iter()
        .flat_map(|[a, r, s, h, off]: [f64; 5]| {
            let x = (a + off).sin() * (r - 60.0);
            let z = -(a + off).cos() * (r - 60.0);
            let y = 1.15 * h * s - 60.0;
            [Cap { x, y: 0.90 * y, z, k: 1500.0 / width, f: 0.75, ry: -a }, Cap { x: x * 1.004, y: 0.90 * y + 95.0, z: z * 1.004, k: 950.0 / width, f: 0.6, ry: 0.2 - a }]
        })
        .collect()
}

pub struct Sky {
    pub cur: Mix,
    pub env: Env,
    pub light: Light,
    pub wonders: Wonders,
    pub clouds: Vec<Cloud>,
    /// Один кадр без плавности: погода и мокрота сразу целевые.
    pub fast: bool,
    rnd: Rand,
    next: f64,
    bolt: f64,
    flash: f64,
    f2: f64,
}

/// Что небу нужно знать о камере и месте.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub x: f64,
    /// взгляд
    pub dir: C3,
    /// в меню погода не меняется
    pub menu: bool,
}

impl Sky {
    pub fn new(seed: &str) -> Self {
        Self { cur: Weather::Clear.mix(), env: Env::default(), light: Light::default(), wonders: Wonders::default(), clouds: clouds(), fast: true, rnd: Rand::new(seed), next: 200.0, bolt: 8.0, flash: 0.0, f2: 0.0 }
    }

    fn pick_next(&mut self) -> Weather {
        let night = self.env.night;
        let l: Vec<Weather> = self.env.weather.after().iter().copied().filter(|w| *w != Weather::Snow || night > 0.2 || self.rnd.next() < 0.5).collect();
        l[(self.rnd.next() * l.len() as f64).floor() as usize]
    }

    /// Показать явление сейчас.
    pub fn call(&mut self, k: Wonder) {
        let w = &mut self.wonders;
        match k {
            Wonder::Bow => w.hold = 100.0,
            Wonder::Stars => (w.rush, w.next) = (26.0, 0.0),
            Wonder::Aurora => w.aur_t = 100.0,
        }
    }

    pub fn update(&mut self, dt: f64, look: Look) {
        // погода плавно идёт к цели
        if self.env.auto && !look.menu {
            self.next -= dt;
            if self.next <= 0.0 {
                self.env.weather = self.pick_next();
                self.next = 110.0 + self.rnd.next() * 150.0;
            }
        }
        let w = self.env.weather.mix();
        let k = if self.fast { 1.0 } else { 1.0 - (-dt / 9.0).exp() };
        let c = &mut self.cur;
        for (a, b) in [(&mut c.cloud, w.cloud), (&mut c.sun, w.sun), (&mut c.haze, w.haze), (&mut c.fog, w.fog), (&mut c.fog_h, w.fog_h), (&mut c.wind, w.wind), (&mut c.rain, w.rain), (&mut c.snow, w.snow), (&mut c.dim, w.dim)] {
            *a = lerp(*a, b, k);
        }
        c.tint = mix3(c.tint, w.tint, k);
        let c = self.cur;
        let s = &mut self.env;
        s.rain = c.rain;
        s.snow = c.snow;
        s.wind = c.wind * (0.8 + 0.3 * (s.t * 0.21).sin() + 0.2 * (s.t * 0.67).sin());
        s.cloud = c.cloud;
        let misty = smooth(0.004, 0.012, c.fog);
        s.fog = clamp01(c.fog / 0.015) * misty;
        if self.fast {
            s.wet = if c.rain > 0.1 { 1.0 } else { 0.0 };
            s.snow_cover = if c.snow > 0.1 { 1.0 } else { 0.0 };
        }
        s.wet = clamp01(s.wet + if c.rain > 0.08 { c.rain * dt / 26.0 } else { -dt / if s.night > 0.5 { 150.0 } else { 75.0 } });
        s.snow_cover = clamp01(s.snow_cover + if c.snow > 0.08 { c.snow * dt / 55.0 } else { -dt / if c.rain > 0.1 { 25.0 } else { 90.0 } });
        if s.snow_cover > 0.05 && c.snow < 0.1 {
            s.wet = s.wet.max(0.45);
        }

        // молнии
        s.thunder_in = 0.0;
        if s.weather == Weather::Storm && c.rain > 0.85 {
            self.bolt -= dt;
            if self.bolt <= 0.0 {
                self.bolt = 5.0 + self.rnd.next() * 13.0;
                self.flash = 1.0;
                self.f2 = 0.12 + self.rnd.next() * 0.1;
                s.thunder_in = 0.6 + self.rnd.next() * 4.0;
            }
        }
        self.flash = (self.flash - dt * 3.6).max(0.0);
        if self.f2 > 0.0 {
            self.f2 -= dt;
            if self.f2 <= 0.0 {
                self.flash = 0.8;
            }
        }
        s.flash = self.flash;

        // солнце и палитра
        let (el, sx, sz) = sun_at(s.time);
        let deg = el * 180.0 / PI;
        s.sun_el = deg;
        let mut i = 0;
        while i < KEYS.len() - 2 && deg > KEYS[i + 1].el {
            i += 1;
        }
        let (a, b) = (&KEYS[i], &KEYS[i + 1]);
        let t = clamp01((deg - a.el) / (b.el - a.el));
        let [mut top, mut hor, mut ss, mut sun, mut amb, mut glow] = [0, 1, 2, 3, 4, 5].map(|q| mix3(a.c[q], b.c[q], t));
        let evening = s.time > 13.0;
        if evening {
            let e = smooth(24.0, 2.0, deg) * smooth(-8.0, 0.0, deg);
            hor = tint(hor, [1.06, 0.92, 0.92], e);
            ss = tint(ss, [1.04, 0.86, 0.72], e);
            sun = tint(sun, [1.03, 0.92, 0.82], e);
        }
        let cov = smooth(0.35, 1.0, c.cloud);
        let grey = |q: C3, m: f64| {
            let l = q[0] * 0.3 + q[1] * 0.5 + q[2] * 0.2;
            [0, 1, 2].map(|j| lerp(q[j], l * c.tint[j], cov * m) * lerp(1.0, c.dim, cov))
        };
        let g = grey(top, 0.86);
        top = [0, 1, 2].map(|j| lerp(g[j], hor[j] * 0.62, cov * 0.45));
        hor = grey(hor, 0.72);
        ss = grey(ss, 0.72);
        glow = glow.map(|v| v * (1.0 - cov * 0.86) * (1.0 - s.fog * 0.3));
        amb = grey(amb.map(|v| v * lerp(1.0, 1.30, cov)), 0.55);
        sun = sun.map(|v| v * c.sun);

        // ночью тот же свет становится луной
        s.night = smooth(1.0, -9.0, deg);
        let ma = if s.time < 12.0 { s.time + 24.0 } else { s.time };
        let mh = (ma - 24.5) / 12.0 * PI;
        let moon_dir = unit([mh.sin() * 0.8, mh.cos() * 0.55 + 0.12, 0.62]);
        let moon = smooth(-4.0, -11.0, deg) * (1.0 - cov * 0.85);
        let moon_col = [0.020, 0.029, 0.054].map(|v| v * moon * clamp01(moon_dir[1] * 3.0));
        let day = deg > -3.5;
        let q = &mut self.light;
        q.sun_dir = if day {
            let up = el.max(0.045);
            let h = sx.hypot(sz);
            let h = if h == 0.0 { 1.0 } else { h };
            [sx / h * up.cos(), up.sin(), sz / h * up.cos()]
        } else {
            moon_dir
        };
        let power = (1.0 - s.night) * (1.0 - cov * 0.7);
        sun = tint(sun, [1.14, 1.12, 1.08], power);
        amb = tint(amb, [0.80, 0.84, 0.92], power);
        q.sun = if day { sun } else { moon_col };
        q.casts = q.sun[0] + q.sun[1] + q.sun[2] > 0.02;
        let fl = self.flash;
        amb = [0, 1, 2].map(|j| amb[j] + fl * [0.5, 0.55, 0.75][j]);
        q.amb = amb;
        q.amb_g = mul(amb, mix3([0.80, 0.70, 0.60], [0.98, 0.98, 1.0], s.snow_cover));
        (q.top, q.hor, q.ss, q.glow, q.moon) = (top, hor, ss, glow, moon_dir);
        q.haze_k = lerp(0.000028, c.haze, misty);
        q.fog_k = misty * c.fog * lerp(1.0, 1.7, smooth(16.0, 3.0, deg) * smooth(-10.0, 0.0, deg));
        q.fog_h = c.fog_h;
        q.fog_y = water_y(look.x) + 1.0;
        q.cloud_sh = 1.8 * clamp01(c.cloud * 1.3) * (1.0 - cov) * 0.62 * clamp01(deg / 8.0);
        q.cover = cov;
        q.sun_on = smooth(-1.5, 0.5, deg) * (1.0 - cov) * (1.0 - s.fog * 0.6);
        s.mood = mood(deg, evening, cov);

        // лужи
        s.pud = clamp01(s.pud + if c.rain > 0.15 { c.rain * dt / 30.0 } else { -dt / 420.0 });
        if self.fast {
            s.pud = if c.rain > 0.1 { 1.0 } else { 0.0 };
        }
        q.pud = s.pud * (1.0 - s.snow_cover);

        // ветер: фаза накапливается, иначе при смене силы листва дёргается
        let (wx, wz, wk) = (s.wind_dir[0], s.wind_dir[1], clamp01(s.wind));
        q.cloud_off[0] += dt * wx * (0.006 + s.wind * 0.012);
        q.cloud_off[1] += dt * wz * (0.006 + s.wind * 0.012);
        q.wind = [wx, wz, wk, 0.05 + wk * 0.15];
        let g = dt * (0.16 + 0.26 * wk);
        q.sway[0] = (q.sway[0] + dt * (0.75 + 0.35 * wk)) % (PI * 200.0);
        q.sway[1] += wx * g;
        q.sway[2] += wz * g;

        self.rare(dt, deg, cov, look);

        // облака плывут
        let v = dt * (3.0 + self.env.wind * 9.0);
        for q in &mut self.clouds {
            q.x += wx * v;
            q.z += wz * v;
            if q.x.hypot(q.z) > 6600.0 {
                q.x *= -0.97;
                q.z *= -0.97;
            }
        }
    }

    /// Насколько облако выросло, 0..1; меньше 0.02 значит спрятано.
    pub fn cloud_size(&self, c: &Cloud) -> f64 {
        smooth(c.k - 0.05, c.k + 0.12, 0.25 + self.cur.cloud * 0.9 + 0.42) * (1.0 - smooth(0.55, 0.95, self.light.cover))
    }

    /// Масштаб облачной шапки; меньше 0.05 значит спрятана.
    pub fn cap_size(&self, i: usize) -> f64 {
        (1.0 + 0.10 * (self.env.t * 0.05 + i as f64 * 1.9).sin()) * (1.0 - smooth(0.6, 0.95, self.light.cover))
    }

    fn rare(&mut self, dt: f64, deg: f64, cov: f64, look: Look) {
        let (w, s, rnd) = (&mut self.wonders, &mut self.env, &mut self.rnd);
        // радуга после дождя
        w.wet = if s.rain > 0.3 { 1.0 } else { (w.wet - dt / 110.0).max(0.0) };
        w.hold = (w.hold - dt).max(0.0);
        let sunny = smooth(1.0, 5.0, deg) * (1.0 - smooth(37.0, 43.0, deg));
        let held: f64 = if w.hold > 0.0 { 1.0 } else { 0.0 };
        let goal = held.max(smooth(0.0, 0.35, w.wet) * (1.0 - smooth(0.25, 0.75, cov)) * (1.0 - s.snow)) * sunny;
        w.bow += (goal - w.bow) * (dt * 0.35).min(1.0);
        if self.fast {
            w.bow = goal;
        }
        s.bow = w.bow;

        // что будет этой ночью
        let dark = s.night > 0.75 && cov < 0.4;
        if dark && !w.night {
            w.night = true;
            if rnd.next() < 0.4 {
                w.rush_at = 8.0 + rnd.next() * 60.0;
            }
            if rnd.next() < 0.3 {
                w.aur_at = 5.0 + rnd.next() * 50.0;
            }
        }
        if s.night < 0.3 {
            w.night = false;
        }
        if w.rush_at > 0.0 {
            w.rush_at -= dt;
            if w.rush_at <= 0.0 {
                w.rush = 26.0;
            }
        }
        if w.aur_at > 0.0 {
            w.aur_at -= dt;
            if w.aur_at <= 0.0 {
                w.aur_t = 100.0;
            }
        }
        w.rush = (w.rush - dt).max(0.0);
        w.aur_t = (w.aur_t - dt).max(0.0);
        w.aur += (if dark && w.aur_t > 0.0 { 1.0 } else { 0.0 } - w.aur) * (dt * 0.25).min(1.0);
        w.aurora = w.aur;

        // метеоры
        w.next -= dt;
        if dark && w.next <= 0.0 {
            if let Some(m) = w.met.iter_mut().find(|q| q.t >= q.life) {
                m.t = 0.0;
                m.life = 0.55 + rnd.next() * 0.7;
                m.b = 0.5 + rnd.next() * 0.9;
                let a = look.dir[2].atan2(look.dir[0]) + (rnd.next() - 0.5) * 1.7;
                let h = 0.30 + rnd.next() * 0.55;
                let d = if rnd.next() < 0.5 { -1.0 } else { 1.0 } * (0.18 + rnd.next() * 0.30);
                let f = h - 0.10 - rnd.next() * 0.18;
                m.a = [a.cos() * h.cos(), h.sin(), a.sin() * h.cos()];
                m.z = [(a + d).cos() * f.cos(), f.sin(), (a + d).sin() * f.cos()];
                m.on = true;
            }
            w.next = if w.rush > 0.0 { 0.25 + rnd.next() * 0.7 } else { 5.0 + rnd.next() * 11.0 };
        }

        // след самолёта
        w.jet_t += dt;
        if w.jet_t > 150.0 {
            w.jet_t = 0.0;
            let a = rnd.next() * 6.283;
            let d = if rnd.next() < 0.5 { -1.0 } else { 1.0 } * (1.5 + rnd.next() * 0.8);
            w.jet = Some((a, d, 0.34 + rnd.next() * 0.3));
        }
        if let Some((ja, jd, jh)) = w.jet {
            let run = clamp01(w.jet_t / 95.0);
            let dir = |q: f64| {
                let a = ja + jd * q;
                let h = 0.12 + jh * (PI * clamp01(q * 0.9 + 0.08)).sin();
                [a.cos() * h.cos(), h.sin(), a.sin() * h.cos()]
            };
            w.ja = dir((run - 0.42).max(0.0));
            let q = dir(run);
            w.jb = [q[0], q[1], q[2], smooth(0.0, 6.0, w.jet_t) * (1.0 - smooth(105.0, 145.0, w.jet_t))];
        }
        for (i, m) in w.met.iter_mut().enumerate() {
            m.t += dt;
            if m.on && m.t < m.life {
                w.ma[i] = [m.a[0], m.a[1], m.a[2], m.t / m.life];
                w.mb[i] = [m.z[0], m.z[1], m.z[2], m.b * s.night];
            } else {
                w.mb[i][3] = 0.0;
            }
        }
    }
}

fn mood(deg: f64, evening: bool, cov: f64) -> Mood {
    let e = |a: C3, b: C3| if evening { b } else { a };
    let t: [(f64, C3, C3, f64); 6] = [
        (-18.0, [0.90, 0.98, 1.16], [0.96, 1.0, 1.06], 0.04),
        (-7.0, [0.90, 0.95, 1.16], [1.02, 0.98, 1.02], 0.03),
        (0.0, e([0.95, 0.96, 1.10], [0.92, 0.95, 1.14]), e([1.07, 0.98, 0.95], [1.10, 0.98, 0.88]), 0.05),
        (9.0, e([0.95, 1.0, 1.08], [0.93, 0.98, 1.10]), e([1.05, 1.01, 0.94], [1.09, 1.01, 0.87]), 0.06),
        (26.0, [0.97, 1.0, 1.04], [1.02, 1.01, 0.97], 0.03),
        (60.0, [0.98, 1.0, 1.02], [1.0, 1.0, 1.0], 0.02),
    ];
    let mut k = 0;
    while k < t.len() - 2 && deg > t[k + 1].0 {
        k += 1;
    }
    let (a, b) = (t[k], t[k + 1]);
    let p = clamp((deg - a.0) / (b.0 - a.0), 0.0, 1.0);
    let w = 1.0 - 0.75 * cov;
    let mx = |a: C3, b: C3| mix3(a, b, p).map(|v| 1.0 + (v - 1.0) * w);
    Mood { shade: mx(a.1, b.1), light: mx(a.2, b.2), contrast: lerp(a.3, b.3, p) * w }
}
