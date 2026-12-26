//! Случайность и шум из `loc1/kit/kit.js`. На них стоит вся карта, поэтому порядок операций и f64 менять нельзя.

/// `hash()`: FNV-1a по кодам UTF-16 с дополнительным перемешиванием.
pub fn hash(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for c in s.encode_utf16() {
        h = (h ^ c as u32).wrapping_mul(16777619);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

/// Генератор случайных чисел (mulberry32), одно зерно даёт один и тот же ряд.
#[derive(Clone, Debug)]
pub struct Rand {
    pub key: String,
    pub state: u32,
}

impl Rand {
    pub fn new(key: impl Into<String>) -> Self {
        let key = key.into();
        let state = hash(&key);
        Self { key, state }
    }
    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6D2B_79F5);
        let s = self.state;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
    /// Дробное от a до b.
    pub fn f(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    /// Целое от a до b включительно.
    pub fn i(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() * (b - a + 1) as f64).floor() as i64
    }
    pub fn near(&mut self, v: f64, s: f64) -> f64 {
        v * (1.0 + self.f(-s, s))
    }
    pub fn gauss(&mut self, s: f64) -> f64 {
        (self.next() + self.next() + self.next() + self.next() - 2.0) * s
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.next() < p
    }
    pub fn sign(&mut self) -> f64 {
        if self.next() < 0.5 { -1.0 } else { 1.0 }
    }
    pub fn pick<'a, T>(&mut self, a: &'a [T]) -> &'a T {
        &a[(self.next() * a.len() as f64).floor() as usize]
    }
    pub fn shuffle<T>(&mut self, a: &mut [T]) {
        for i in (1..a.len()).rev() {
            let j = self.i(0, i as i64) as usize;
            a.swap(i, j);
        }
    }
    /// Отдельная ветка случайности: не сдвигает основной ряд.
    pub fn sub(&self, name: &str) -> Rand {
        Rand::new(format!("{}/{}", self.key, name))
    }
}

fn h3(x: i32, y: i32, z: i32, s: i32) -> f64 {
    let mut h = x.wrapping_mul(374761393)
        ^ y.wrapping_mul(668265263)
        ^ z.wrapping_mul(2147483647)
        ^ s.wrapping_mul(1274126177);
    h = (h ^ ((h as u32 >> 13) as i32)).wrapping_mul(1103515245);
    h ^= (h as u32 >> 16) as i32;
    h = h.wrapping_mul(0x27d4_eb2d);
    ((h ^ ((h as u32 >> 15) as i32)) as u32) as f64 / 4294967296.0
}

/// Плавный шум от -1 до 1.
pub fn noise(x: f64, y: f64, z: f64, s: i32) -> f64 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let q = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let (u, v, w) = (q(x - fx), q(y - fy), q(z - fz));
    let c = |i: i32, j: i32, k: i32| h3(fx as i32 + i, fy as i32 + j, fz as i32 + k, s);
    2.0 * l(
        l(l(c(0, 0, 0), c(1, 0, 0), u), l(c(0, 1, 0), c(1, 1, 0), u), v),
        l(l(c(0, 0, 1), c(1, 0, 1), u), l(c(0, 1, 1), c(1, 1, 1), u), v),
        w,
    ) - 1.0
}

pub fn fbm(x: f64, y: f64, z: f64, s: i32, oct: i32) -> f64 {
    let (mut a, mut r, mut f) = (0.5, 0.0, 1.0);
    for i in 0..oct {
        r += a * noise(x * f, y * f, z * f, s + i * 17);
        a *= 0.5;
        f *= 2.03;
    }
    r
}

/// Как в JS: `min(b, max(a, x))`, поэтому работает и при a > b.
pub fn clamp(x: f64, a: f64, b: f64) -> f64 {
    b.min(a.max(x))
}
pub fn clamp01(x: f64) -> f64 {
    clamp(x, 0.0, 1.0)
}
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
/// Допускает a > b: тогда ступень убывает.
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}
