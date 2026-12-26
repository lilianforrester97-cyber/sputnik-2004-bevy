//! Векторы и кватернионы в f64 с тем же порядком действий, что в three.js r188.
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub const X: V3 = v3(1.0, 0.0, 0.0);
    pub const Y: V3 = v3(0.0, 1.0, 0.0);
    pub const Z: V3 = v3(0.0, 0.0, 1.0);

    pub fn dot(self, b: V3) -> f64 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }
    pub fn cross(self, b: V3) -> V3 {
        v3(self.y * b.z - self.z * b.y, self.z * b.x - self.x * b.z, self.x * b.y - self.y * b.x)
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    /// Нулевой вектор остаётся нулевым.
    pub fn norm(self) -> V3 {
        let l = self.len();
        self * (1.0 / if l == 0.0 { 1.0 } else { l })
    }
    pub fn dist(self, b: V3) -> f64 {
        (self - b).len()
    }
    pub fn arr(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
    pub fn f32(self) -> [f32; 3] {
        [self.x as f32, self.y as f32, self.z as f32]
    }
}
impl Add for V3 {
    type Output = V3;
    fn add(self, b: V3) -> V3 {
        v3(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, b: V3) -> V3 {
        v3(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}
impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}
impl AddAssign for V3 {
    fn add_assign(&mut self, b: V3) {
        *self = *self + b;
    }
}
impl SubAssign for V3 {
    fn sub_assign(&mut self, b: V3) {
        *self = *self - b;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Quat {
    pub const ONE: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    pub fn axis(a: V3, angle: f64) -> Quat {
        let (h, s) = (angle / 2.0, (angle / 2.0).sin());
        Quat { x: a.x * s, y: a.y * s, z: a.z * s, w: h.cos() }
    }
    /// Поворот из трёх осей: столбцы матрицы.
    pub fn basis(a: V3, b: V3, c: V3) -> Quat {
        let t = a.x + b.y + c.z;
        if t > 0.0 {
            let s = 0.5 / (t + 1.0).sqrt();
            Quat { w: 0.25 / s, x: (b.z - c.y) * s, y: (c.x - a.z) * s, z: (a.y - b.x) * s }
        } else if a.x > b.y && a.x > c.z {
            let s = 2.0 * (1.0 + a.x - b.y - c.z).sqrt();
            Quat { w: (b.z - c.y) / s, x: 0.25 * s, y: (b.x + a.y) / s, z: (c.x + a.z) / s }
        } else if b.y > c.z {
            let s = 2.0 * (1.0 + b.y - a.x - c.z).sqrt();
            Quat { w: (c.x - a.z) / s, x: (b.x + a.y) / s, y: 0.25 * s, z: (c.y + b.z) / s }
        } else {
            let s = 2.0 * (1.0 + c.z - a.x - b.y).sqrt();
            Quat { w: (a.y - b.x) / s, x: (c.x + a.z) / s, y: (c.y + b.z) / s, z: 0.25 * s }
        }
    }
    pub fn rot(self, v: V3) -> V3 {
        let q = self;
        let tx = 2.0 * (q.y * v.z - q.z * v.y);
        let ty = 2.0 * (q.z * v.x - q.x * v.z);
        let tz = 2.0 * (q.x * v.y - q.y * v.x);
        v3(v.x + q.w * tx + q.y * tz - q.z * ty, v.y + q.w * ty + q.z * tx - q.x * tz, v.z + q.w * tz + q.x * ty - q.y * tx)
    }
    /// Сначала b, потом self.
    pub fn times(self, b: Quat) -> Quat {
        let a = self;
        Quat {
            x: a.x * b.w + a.w * b.x + a.y * b.z - a.z * b.y,
            y: a.y * b.w + a.w * b.y + a.z * b.x - a.x * b.z,
            z: a.z * b.w + a.w * b.z + a.x * b.y - a.y * b.x,
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        }
    }
    pub fn norm(self) -> Quat {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l == 0.0 {
            return Quat::ONE;
        }
        let k = 1.0 / l;
        Quat { x: self.x * k, y: self.y * k, z: self.z * k, w: self.w * k }
    }
    pub fn f32(self) -> [f32; 4] {
        [self.x as f32, self.y as f32, self.z as f32, self.w as f32]
    }
}
