//! Стол редактора карты: выбранное, движение, история, кисть, новые предметы. Перенос класса `Editor` из `game/src/edit.js` без картинки:
//! что изменилось, лежит в `fresh`, `wiped` и `goods.fresh`, а на экран это переносит game/src/edit.
use crate::{
    data::Layout,
    edits::{Edit, Goods, Karta, Laid, Look, Pose, Shape, Spot, Tag, Tie, WIPE, cm, floor_at, guess, light, pad_of, round, size_of},
    fauna::Herd,
    fleet::Stand,
    kit::{Rand, clamp},
    land::shore,
    map::Map,
    models::{Bounds, Model, Models, look_of},
};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    f64::consts::TAU,
};

/// Шагов в истории.
const STEPS: usize = 300;

/// На чём работает редактор: земля, расстановка и готовые модели.
#[derive(Clone, Copy)]
pub struct Site<'a> {
    pub map: &'a Map,
    pub layout: &'a Layout,
    pub models: &'a Models,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Model,
    /// Стоящая машина.
    Car,
    Herd,
}

/// Всё, что меняют и что помнит история.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub x: f64,
    pub z: f64,
    /// Высота над опорой.
    pub dy: f64,
    pub ry: f64,
    pub s: [f64; 3],
    pub pitch: f64,
    pub del: bool,
    pub look: Look,
    /// Ровная земля под моделью: появляется при следующем запуске.
    pub pad: bool,
    /// Голов в стаде.
    pub n: usize,
}

/// Тронутая вещь.
#[derive(Clone, Debug)]
pub struct Rec {
    pub what: What,
    pub id: String,
    pub name: String,
    pub cls: String,
    pub now: State,
    /// Высота на карте; у машины её ставит тот, кто показывает.
    pub y: f64,
    pub tint: f32,
    /// Предмет: номер в расстановке. Машина: её ключ. Стадо: номер. Пусто: такого на карте ещё нет.
    pub tie: Option<u32>,
    /// Краска и комплект машины.
    pub paint: Option<u32>,
    pub opt: Option<usize>,
    /// Радиус стада и загон.
    pub r: f64,
    pub pen: u8,
    /// Коробка машины.
    pub body: Bounds,
    /// Висит на курсоре.
    pub ghost: bool,
    pub dirty: bool,
    /// Новая, от которой отказались.
    pub dead: bool,
    add: bool,
    at: [f64; 2],
    first: Look,
    item: Option<usize>,
    own: Option<(Pose, Vec<Tie>)>,
    shapes: Option<Vec<Shape>>,
    out: bool,
    /// Ровная земля была ещё у владельца или про неё уже есть слово в файле: отказ тоже надо записать.
    padded: bool,
}
impl Rec {
    pub fn pose(&self) -> Pose {
        Pose { x: self.now.x, y: self.y, z: self.now.z, ry: self.now.ry, s: size_of(self.now.s) }
    }
    pub fn live(&self) -> bool {
        !self.dead && !self.now.del
    }
}

/// Один шаг истории.
#[derive(Default)]
struct Step {
    /// Запись, что было, что стало.
    list: Vec<(usize, State, State)>,
    clear: Vec<[f64; 4]>,
    /// Убранные кистью предметы и их круги.
    wood: Vec<(u32, Option<usize>)>,
}

/// Луч из камеры.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub o: [f64; 3],
    pub d: [f64; 3],
}
impl Ray {
    fn at(&self, t: f64) -> [f64; 3] {
        std::array::from_fn(|i| self.o[i] + self.d[i] * t)
    }
    /// Где взгляд встречает землю или воду: x, z и расстояние.
    pub fn ground(&self, map: &Map) -> Option<[f64; 3]> {
        let h = |t: f64| {
            let [x, y, z] = self.at(t);
            (y - if shore(x, z) < 0.0 { floor_at(map, x, z) } else { map.mesh(x, z) }, y)
        };
        let (mut t, mut p) = (0.0, 0.0);
        for _ in 0..700 {
            if t >= 4000.0 {
                break;
            }
            let (gap, y) = h(t);
            if gap < 0.0 {
                let (mut a, mut b) = (p, t);
                for _ in 0..14 {
                    let m = (a + b) / 2.0;
                    if h(m).0 < 0.0 { b = m } else { a = m }
                }
                let q = self.at(b);
                return Some([q[0], q[2], b]);
            }
            p = t;
            t += clamp(gap * 0.45, 0.25, 14.0);
            if y > 900.0 && self.d[1] > 0.0 {
                break;
            }
        }
        None
    }
    /// Тот же луч в метрах модели. Длина шага прежняя, поэтому расстояния сравнимы.
    fn local(&self, at: [f64; 3], ry: f64, pitch: f64, s: [f64; 3]) -> Ray {
        let ((sy, cy), (sp, cp)) = (ry.sin_cos(), pitch.sin_cos());
        let turn = |v: [f64; 3]| {
            let (x, z) = (v[0] * cy - v[2] * sy, v[0] * sy + v[2] * cy);
            [(x * cp + v[1] * sp) / s[0], (v[1] * cp - x * sp) / s[1], z / s[2]]
        };
        Ray { o: turn(std::array::from_fn(|i| self.o[i] - at[i])), d: turn(self.d) }
    }
    /// Где луч входит в коробку.
    fn enter(&self, b: &Bounds, more: f64, max: f64) -> Option<f64> {
        let (mut t0, mut t1) = (0.0f64, max);
        for i in 0..3 {
            let (lo, hi) = (b.lo[i] - more, b.hi[i] + more);
            if self.d[i].abs() < 1e-9 {
                if self.o[i] < lo || self.o[i] > hi {
                    return None;
                }
                continue;
            }
            let (u, v) = ((lo - self.o[i]) / self.d[i], (hi - self.o[i]) / self.d[i]);
            (t0, t1) = (t0.max(u.min(v)), t1.min(u.max(v)));
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
    /// Коробка, повёрнутая вокруг вертикали: так выбирают машины.
    pub fn block(&self, at: [f64; 3], yaw: f64, b: &Bounds, max: f64) -> Option<f64> {
        self.local(at, yaw, 0.0, [1.0; 3]).enter(b, 0.03, max)
    }
    /// Шар: так выбирают зверей.
    pub fn ball(&self, c: [f64; 3], r: f64) -> Option<f64> {
        let v: [f64; 3] = std::array::from_fn(|i| c[i] - self.o[i]);
        let w = dot(v, self.d);
        (w > 0.0 && dot(v, v) - w * w < r * r).then_some(w - r)
    }
    /// Ближайший треугольник.
    fn face(&self, faces: &[[[f32; 3]; 3]], max: f64) -> Option<f64> {
        let mut best = max;
        let mut found = false;
        for f in faces {
            let [a, b, c] = f.map(|p| p.map(f64::from));
            let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
            let (e1, e2) = (sub(b, a), sub(c, a));
            let p = cross(self.d, e2);
            let det = dot(e1, p);
            if det.abs() < 1e-10 {
                continue;
            }
            let s = sub(self.o, a);
            let u = dot(s, p) / det;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = dot(self.d, q) / det;
            let t = dot(e2, q) / det;
            if v >= 0.0 && u + v <= 1.0 && t > 0.0 && t < best {
                (best, found) = (t, true);
            }
        }
        found.then_some(best)
    }
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Что под курсором.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Found {
    /// Ещё не тронутый предмет: номер в расстановке.
    Place(u32),
    /// Тронутый: номер записи.
    Rec(usize),
}

pub struct Desk {
    pub goods: Goods,
    pub recs: Vec<Rec>,
    pub sel: Vec<usize>,
    /// Новое висит на курсоре.
    pub ghost: Vec<usize>,
    /// Кисть «убирать лес», её размер, и трогает ли она камни с мелочью.
    pub wipe: bool,
    pub brush: f64,
    pub deep: bool,
    /// Всё записано в файл.
    pub saved: bool,
    /// Записи, которые пора перерисовать.
    pub fresh: BTreeSet<usize>,
    /// Предметы, которые кисть спрятала или история вернула.
    pub wiped: Vec<(u32, bool)>,
    items: Vec<Option<Edit>>,
    from: HashMap<u32, usize>,
    clear: Vec<[f64; 4]>,
    cars: bool,
    herds: bool,
    taken: HashMap<u32, usize>,
    off: HashSet<u32>,
    ties: HashMap<u32, (Pose, Vec<Tie>)>,
    done: Vec<Step>,
    undone: Vec<Step>,
    pre: Option<Vec<(usize, State)>>,
    stroke: Option<Step>,
    looks: HashMap<String, Look>,
    rand: Rand,
}

impl Desk {
    pub fn new(k: Karta, laid: Laid) -> Desk {
        Desk {
            goods: laid.goods,
            recs: Vec::new(),
            sel: Vec::new(),
            ghost: Vec::new(),
            wipe: false,
            brush: 12.0,
            deep: false,
            saved: true,
            fresh: BTreeSet::new(),
            wiped: Vec::new(),
            cars: k.cars.is_some(),
            herds: k.herds.is_some(),
            items: k.items.into_iter().map(Some).collect(),
            from: laid.from,
            clear: k.clear,
            taken: HashMap::new(),
            off: HashSet::new(),
            ties: HashMap::new(),
            done: Vec::new(),
            undone: Vec::new(),
            pre: None,
            stroke: None,
            looks: HashMap::new(),
            rand: Rand::new("редактор"),
        }
    }
    /// Сколько правок в файле.
    pub fn changes(&self) -> usize {
        self.clear.len() + self.items.iter().flatten().count() + self.recs.iter().filter(|r| r.what == What::Model && r.dirty && r.item.is_none() && !(r.add && r.now.del)).count()
    }

    /* ---------- вещи ---------- */

    fn model<'a>(&self, site: Site<'a>, i: usize) -> Option<&'a Model> {
        let r = &self.recs[i];
        site.models.closest(&r.id, &r.now.look, &r.cls)
    }
    /// Коробка вещи в её метрах.
    pub fn bounds(&self, site: Site, i: usize) -> Option<Bounds> {
        match self.recs[i].what {
            What::Model => site.models.near(self.model(site, i)?),
            What::Car => Some(self.recs[i].body),
            What::Herd => None,
        }
    }
    /// Принадлежности нетронутого предмета: ищутся один раз, пока он на своём месте.
    fn ties(&mut self, site: Site, place: u32) -> (Pose, Vec<Tie>) {
        if let Some(t) = self.ties.get(&place) {
            return t.clone();
        }
        let (p, k) = (site.layout.place(place as usize), site.layout.kind(place as usize));
        let pose = Pose { x: p.pos[0] as f64, y: p.pos[1] as f64, z: p.pos[2] as f64, ry: p.yaw as f64, s: (p.scale[1] as f64).abs() };
        let b = if light(&k.cls) { None } else { site.models.by_file(&k.file).and_then(|m| site.models.low(m)) };
        let t = (pose, self.goods.attach(&k.cls, place, &pose, b.as_ref()));
        self.ties.insert(place, t.clone());
        t
    }
    /// Взять предмет карты на стол.
    pub fn lift(&mut self, site: Site, place: u32) -> usize {
        if let Some(i) = self.taken.get(&place) {
            return *i;
        }
        let (p, k) = (site.layout.place(place as usize), site.layout.kind(place as usize));
        let item = self.from.get(&place).copied();
        let q = item.and_then(|i| self.items[i].as_ref());
        let [x, y, z] = p.pos.map(f64::from);
        let look = Look::new(k.seed, &k.over);
        // у правленого числа берутся из файла: в расстановке они короче
        let to = q.and_then(|q| q.to).unwrap_or(Spot { x, z, dy: y - floor_at(site.map, x, z), ry: p.yaw as f64, s: p.scale.map(f64::from), pitch: p.pitch as f64 });
        let now = State { x: to.x, z: to.z, dy: to.dy, ry: to.ry, s: to.s, pitch: to.pitch, del: false, look: look.clone(), pad: false, n: 0 };
        // чего нет в файле, видно по карте: у владельца своя ровная земля
        let here = Pose { x, y, z, ry: 0.0, s: size_of(to.s) };
        let padded = matches!(k.cls.as_str(), "big" | "prop") && site.models.by_file(&k.file).and_then(|m| site.models.low(m)).is_some_and(|b| pad_of(site.map, &b, &here).is_some());
        let now = State { pad: q.and_then(|q| q.pad).unwrap_or(padded), ..now };
        let name = site.models.by_file(&k.file).map_or(&k.id, |m| &m.name).clone();
        let (add, at) = (q.is_some_and(|q| q.at.is_none()), q.and_then(|q| q.at).unwrap_or([cm(x, z).0 as f64 / 100.0, cm(x, z).1 as f64 / 100.0]));
        let q_pad = q.is_some_and(|q| q.pad.is_some() && q.at.is_some());
        let own = Some(self.ties(site, place));
        let i = self.put(Rec { what: What::Model, id: k.id.clone(), name, cls: k.cls.clone(), now, y, tint: p.tint, tie: Some(place), paint: None, opt: None, r: 0.0, pen: 0, body: NOTHING, ghost: false, dirty: false, dead: false, add, at, first: look, item, own, shapes: None, out: false, padded: padded || q_pad });
        self.taken.insert(place, i);
        i
    }
    fn put(&mut self, r: Rec) -> usize {
        self.recs.push(r);
        self.recs.len() - 1
    }
    /// Машина или стадо карты.
    pub fn guest(&mut self, new: Rec) -> usize {
        self.recs.iter().position(|r| r.what == new.what && r.tie == new.tie && !r.dead).unwrap_or_else(|| self.put(new))
    }
    pub fn set(&mut self, site: Site, i: usize, f: impl FnOnce(&mut State)) {
        let r = &mut self.recs[i];
        f(&mut r.now);
        if r.what != What::Car {
            r.y = floor_at(site.map, r.now.x, r.now.z) + r.now.dy;
        }
        self.fresh.insert(i);
    }
    /// Всё выбранное вокруг общей середины: поворот и размер.
    pub fn turn(&mut self, site: Site, a: f64, k: f64) {
        let n = self.sel.len() as f64;
        let (cx, cz) = self.sel.iter().map(|i| &self.recs[*i].now).fold((0.0, 0.0), |c, s| (c.0 + s.x / n, c.1 + s.z / n));
        let (s, c) = a.sin_cos();
        for i in self.sel.clone() {
            let what = self.recs[i].what;
            self.set(site, i, |o| {
                if n > 1.0 {
                    let (dx, dz) = (o.x - cx, o.z - cz);
                    (o.x, o.z) = (cx + dx * c + dz * s, cz - dx * s + dz * c);
                }
                if what != What::Herd {
                    o.ry += a;
                }
                if what == What::Model && k != 1.0 {
                    let was = size_of(o.s).max(1e-6);
                    o.s = o.s.map(|v| v * clamp(was * k, 0.1, 12.0) / was);
                }
            });
        }
    }
    /// Поменять у всех выбранных моделей.
    pub fn each(&mut self, site: Site, f: impl Fn(&mut State)) {
        for i in self.sel.clone() {
            if self.recs[i].what == What::Model {
                self.set(site, i, &f);
            }
        }
    }
    pub fn carry(&mut self, site: Site, dx: f64, dz: f64) {
        for i in self.sel.clone() {
            self.set(site, i, |o| (o.x, o.z) = (o.x + dx, o.z + dz));
        }
    }

    /* ---------- история ---------- */

    /// Сейчас что-то тащат, крутят или новое висит на курсоре.
    pub fn moving(&self) -> bool {
        self.pre.is_some() || !self.ghost.is_empty() || self.stroke.is_some()
    }
    /// Начало движения: всё до `end` станет одним шагом.
    pub fn begin(&mut self) {
        if self.ghost.is_empty() && self.pre.is_none() {
            self.pre = Some(self.sel.iter().map(|i| (*i, self.recs[*i].now.clone())).collect());
        }
    }
    pub fn end(&mut self) {
        let list: Vec<_> = self.pre.take().into_iter().flatten().filter(|(i, a)| self.recs[*i].now != *a).map(|(i, a)| (i, a, self.recs[i].now.clone())).collect();
        if !list.is_empty() {
            self.log(Step { list, ..Step::default() });
        }
    }
    fn log(&mut self, s: Step) {
        self.touch(s.list.iter().map(|q| q.0).collect());
        self.done.push(s);
        if self.done.len() > STEPS {
            self.done.remove(0);
        }
        self.undone.clear();
    }
    fn touch(&mut self, list: Vec<usize>) {
        for i in list {
            self.recs[i].dirty = true;
            match self.recs[i].what {
                What::Model => self.sync(i),
                What::Car => self.cars = true,
                What::Herd => self.herds = true,
            }
        }
        self.saved = false;
    }
    /// Стены, лампы, дым и имя идут за своей моделью.
    fn sync(&mut self, i: usize) {
        let pose = self.recs[i].pose();
        let (a, ties) = match self.recs[i].own.take() {
            Some(o) => o,
            None => {
                let shapes = self.recs[i].shapes.clone().unwrap_or_default();
                (pose, self.goods.solid(&shapes, 1 << 31 | i as u32, &pose))
            }
        };
        let r = &mut self.recs[i];
        if r.now.del {
            self.goods.hide(&ties, true);
            r.out = true;
        } else {
            if std::mem::take(&mut r.out) {
                self.goods.hide(&ties, false);
            }
            self.goods.shift(&ties, &a, &pose);
        }
        r.own = Some((a, ties));
    }
    /// Отменить или вернуть. Ложь: больше нечего.
    pub fn undo(&mut self, site: Site, back: bool) -> bool {
        self.end();
        let Some(s) = (if back { self.done.pop() } else { self.undone.pop() }) else { return false };
        for (i, a, b) in &s.list {
            self.set(site, *i, |o| *o = if back { a.clone() } else { b.clone() });
        }
        self.hide(&s.wood, !back);
        if back {
            self.clear.truncate(self.clear.len() - s.clear.len());
        } else {
            self.clear.extend(&s.clear);
        }
        self.sel.retain(|i| self.recs[*i].live());
        self.touch(s.list.iter().map(|q| q.0).collect());
        if back { self.undone.push(s) } else { self.done.push(s) }
        true
    }

    /* ---------- выбор ---------- */

    pub fn pick(&mut self, list: Vec<usize>) {
        self.end();
        self.sel = list;
    }
    /// Снять со стола то, что так и не меняли.
    pub fn toggle(&mut self, i: usize) {
        self.end();
        match self.sel.iter().position(|q| *q == i) {
            Some(k) => _ = self.sel.remove(k),
            None => self.sel.push(i),
        }
    }
    /// Предмет под лучом и расстояние до него; `max`: докуда смотреть, обычно земля и ещё 1,2 м.
    pub fn hit(&self, site: Site, ray: &Ray, max: f64) -> Option<(Found, f64)> {
        struct Near<'a> {
            t: f64,
            ray: Ray,
            m: &'a Model,
            what: Found,
            cls: &'a str,
            thin: bool,
        }
        let mut all: Vec<Near> = Vec::new();
        let mut test = |m, cls, what, at, ry, pitch, s| {
            let Some(b) = site.models.near(m) else { return };
            let ray = ray.local(at, ry, pitch, s);
            if let Some(t) = ray.enter(&b, if cls == "small" { 0.05 } else { 0.03 }, max) {
                all.push(Near { t, ray, m, what, cls, thin: (b.hi[0] - b.lo[0]).min(b.hi[2] - b.lo[2]) < 0.9 });
            }
        };
        for k in &site.layout.kinds {
            let Some(m) = site.models.by_file(&k.file) else { continue };
            let lim = match k.cls.as_str() {
                "small" => 130.0,
                "big" => 1500.0,
                _ => 700.0,
            };
            let wide = m.radius.hypot(m.height / 2.0) + 0.3;
            for i in k.start..k.start + k.count {
                let p = site.layout.place(i);
                let at = p.pos.map(f64::from);
                let v = [at[0] - ray.o[0], at[1] + m.height * 0.5 - ray.o[1], at[2] - ray.o[2]];
                let (w, r) = (dot(v, ray.d), wide * p.scale.iter().fold(0.0f32, |a, s| a.max(s.abs())) as f64 + 0.2);
                if w < -r || w > lim || w - r > max || dot(v, v) - w * w > r * r || self.taken.contains_key(&(i as u32)) || self.off.contains(&(i as u32)) {
                    continue;
                }
                test(m, k.cls.as_str(), Found::Place(i as u32), at, p.yaw as f64, p.pitch as f64, p.scale.map(f64::from));
            }
        }
        for (i, r) in self.recs.iter().enumerate().filter(|(_, r)| r.what == What::Model && r.live() && !r.ghost) {
            if let Some(m) = self.model(site, i) {
                test(m, &r.cls, Found::Rec(i), [r.now.x, r.y, r.now.z], r.now.ry, r.now.pitch, r.now.s);
            }
        }
        all.sort_by(|a, b| a.t.total_cmp(&b.t));
        let (mut best, mut far) = (None, max);
        for c in all.iter().take(60) {
            if c.t >= far {
                break;
            }
            // тонкое берётся и по коробке: в провод или жердь мышью не попасть
            if let Some(t) = c.ray.face(site.models.faces(c.m), far).or((c.thin && c.t + 0.4 < far).then_some(c.t + 0.4)) {
                (best, far) = (Some(c.what), t);
            }
        }
        best.map(|b| (b, far)).or_else(|| all.iter().find(|c| matches!(c.cls, "prop" | "small") && c.t < max).map(|c| (c.what, c.t + 0.5)))
    }

    /* ---------- кнопки ---------- */

    /// Удалить выбранное. Сколько удалено.
    pub fn kill(&mut self, site: Site) -> usize {
        if !self.ghost.is_empty() {
            self.stop();
            return 0;
        }
        self.begin();
        let list = self.sel.clone();
        for i in &list {
            self.set(site, *i, |o| o.del = true);
        }
        self.end();
        self.sel.clear();
        list.len()
    }
    /// На землю, без наклона.
    pub fn flat(&mut self, site: Site) {
        self.begin();
        self.each(site, |o| (o.dy, o.pitch) = (0.0, 0.0));
        self.end();
    }
    /// Галочка «Ровная земля»: у всех выбранных становится такой, какой не была у первого.
    pub fn level(&mut self, site: Site) {
        let Some(on) = self.sel.first().map(|i| !self.recs[*i].now.pad) else { return };
        self.begin();
        self.each(site, |o| o.pad = on);
        self.end();
    }
    /// Другой готовый вариант у каждой выбранной модели. Ложь: других нет.
    pub fn other(&mut self, site: Site) -> bool {
        self.begin();
        let mut any = false;
        for i in self.sel.clone() {
            let r = &self.recs[i];
            if r.what == What::Model && let Some(l) = site.models.next(&r.id, &r.now.look, &r.cls) {
                self.set(site, i, |o| o.look = l);
                any = true;
            }
        }
        self.end();
        any
    }
    /// «Вид модели»: другое значение одной черты.
    pub fn choose(&mut self, site: Site, key: &str, v: &Value) {
        let Some(&i) = self.sel.first() else { return };
        let r = &self.recs[i];
        if let Some(l) = site.models.choose(&r.id, &r.now.look, &r.cls, key, v) {
            self.begin();
            self.set(site, i, |o| o.look = l);
            self.end();
        }
    }
    /// Выбрать все дома и предметы в 14 м.
    pub fn around(&mut self, site: Site) {
        const R: f64 = 14.0;
        let Some(c) = self.sel.first().map(|i| [self.recs[*i].now.x, self.recs[*i].now.z]) else { return };
        let near = |x: f64, z: f64| (x - c[0]).hypot(z - c[1]) < R;
        let big = |cls: &str| cls == "big" || cls == "prop";
        let places: Vec<u32> = site.layout.kinds.iter().filter(|k| big(&k.cls)).flat_map(|k| k.start..k.start + k.count).filter(|i| near(site.layout.place(*i).pos[0] as f64, site.layout.place(*i).pos[2] as f64)).map(|i| i as u32).filter(|i| !self.taken.contains_key(i)).collect();
        let mut list = self.sel.clone();
        list.extend((0..self.recs.len()).filter(|i| {
            let r = &self.recs[*i];
            r.what == What::Model && r.live() && big(&r.cls) && near(r.now.x, r.now.z) && !self.sel.contains(i)
        }));
        list.extend(places.into_iter().map(|p| self.lift(site, p)));
        self.pick(list);
    }

    /* ---------- новое висит на курсоре до щелчка ---------- */

    /// Вариант, который поставят следующим: в списке они чередуются.
    pub fn next_look(&self, site: Site, id: &str) -> Option<Look> {
        self.looks.get(id).cloned().or_else(|| site.models.of(id).next().map(look_of))
    }
    pub fn start_model(&mut self, site: Site, id: &str, yaw: f64) -> bool {
        self.stop();
        self.wipe = false;
        let Some((look, m)) = self.next_look(site, id).and_then(|l| Some((l.clone(), site.models.find(id, &l)?))) else { return false };
        let (cls, plant) = (m.cls.clone(), m.kind == "plant");
        let shapes = self.like(site, m);
        // дом сразу с ровной землёй, как в игре
        let pad = cls == "big" && m.kind == "house";
        let ry = yaw + if plant { self.rand.f(0.0, 6.0) } else { 0.0 };
        let now = State { x: 0.0, z: 0.0, dy: 0.0, ry, s: [1.0; 3], pitch: 0.0, del: false, look: look.clone(), pad, n: 0 };
        let i = self.put(Rec { what: What::Model, id: id.into(), name: m.name.clone(), cls: cls.clone(), now, y: 0.0, tint: 1.0, tie: None, paint: None, opt: None, r: 0.0, pen: 0, body: NOTHING, ghost: true, dirty: false, dead: false, add: true, at: [0.0; 2], first: look.clone(), item: None, own: None, shapes: Some(shapes), out: false, padded: false });
        if let Some(l) = site.models.next(id, &look, &cls) {
            self.looks.insert(id.into(), l);
        }
        self.hang(vec![i]);
        true
    }
    /// Новая машина или стадо.
    pub fn start_guest(&mut self, r: Rec) {
        self.stop();
        self.wipe = false;
        let i = self.put(Rec { ghost: true, ..r });
        self.fresh.insert(i);
        self.hang(vec![i]);
    }
    fn hang(&mut self, list: Vec<usize>) {
        self.end();
        self.sel = list.clone();
        self.ghost = list;
    }
    /// Стены и лампы, какие у такой же модели на карте, а если её там нет, то по размеру.
    fn like(&mut self, site: Site, m: &Model) -> Vec<Shape> {
        for k in site.layout.kinds.iter().filter(|k| k.id == m.id && k.cls == m.cls) {
            let place = k.start as u32;
            if self.taken.contains_key(&place) || self.off.contains(&place) {
                continue;
            }
            let (pose, ties) = self.ties(site, place);
            let mut l = self.goods.outline(&ties, &pose);
            l.retain(|q| !matches!(q, Shape::Light { tag: Tag::Lamp, .. }) || m.cls == "big" || m.id.contains("camp") || m.id.contains("lamp"));
            if !l.is_empty() {
                return l;
            }
        }
        site.models.low(m).map_or(Vec::new(), |b| guess(&m.id, &m.cls, &b))
    }
    /// Ещё одна такая же, висит на курсоре.
    fn twin(&mut self, i: usize) -> usize {
        let r = &self.recs[i];
        let shapes = match (&r.own, &r.shapes) {
            (Some((_, ties)), _) if !r.out => Some(self.goods.outline(ties, &r.pose())),
            (_, s) => s.clone(),
        };
        let new = Rec { tie: None, ghost: true, dirty: false, dead: false, add: true, first: r.now.look.clone(), item: None, own: None, shapes, out: false, padded: false, ..r.clone() };
        let i = self.put(new);
        self.fresh.insert(i);
        i
    }
    pub fn copy(&mut self) -> bool {
        if !self.ghost.is_empty() || self.sel.is_empty() {
            return false;
        }
        self.end();
        let list = self.sel.clone().into_iter().map(|i| self.twin(i)).collect();
        self.hang(list);
        true
    }
    /// Новое идёт за курсором.
    pub fn follow(&mut self, site: Site, x: f64, z: f64) {
        let Some(a) = self.ghost.first().map(|i| &self.recs[*i].now) else { return };
        let (dx, dz) = (x - a.x, z - a.z);
        if dx != 0.0 || dz != 0.0 {
            for i in self.ghost.clone() {
                self.set(site, i, |o| (o.x, o.z) = (o.x + dx, o.z + dz));
            }
        }
    }
    /// Поставить. more: на курсоре остаётся ещё одно такое же.
    pub fn drop(&mut self, site: Site, more: bool) {
        let list = std::mem::take(&mut self.ghost);
        let step = list.iter().map(|i| {
            self.recs[*i].ghost = false;
            let b = self.recs[*i].now.clone();
            (*i, State { del: true, ..b.clone() }, b)
        });
        let step = step.collect();
        self.pre = None;
        self.log(Step { list: step, ..Step::default() });
        self.sel = list.clone();
        if !more {
            return;
        }
        let new: Vec<usize> = list.iter().map(|i| self.twin(*i)).collect();
        // деревья и камни подряд одинаковыми не бывают
        if let [i] = new[..]
            && matches!(self.recs[i].cls.as_str(), "tree" | "bush" | "rock")
        {
            let r = &self.recs[i];
            let looks: Vec<Look> = site.models.of(&r.id).filter(|m| m.cls == r.cls).map(look_of).filter(|l| l.over == r.now.look.over).collect();
            let (look, ry, s) = (self.rand.pick(&looks).clone(), self.rand.f(0.0, TAU), 0.8 + self.rand.next() * 0.35);
            self.set(site, i, |o| (o.look, o.ry, o.s) = (look, ry, [s; 3]));
        }
        self.hang(new);
    }
    /// Отказаться от нового.
    pub fn stop(&mut self) {
        for i in std::mem::take(&mut self.ghost) {
            let r = &mut self.recs[i];
            (r.dead, r.now.del) = (true, true);
            self.fresh.insert(i);
            self.sel.clear();
            self.pre = None;
        }
    }

    /* ---------- кисть убирает лес ---------- */

    fn hide(&mut self, wood: &[(u32, Option<usize>)], on: bool) {
        for (p, c) in wood {
            if on { self.off.insert(*p) } else { self.off.remove(p) };
            self.wiped.push((*p, on));
            if let Some(c) = c {
                self.goods.all[*c].off = on;
                self.goods.fresh.insert(*c);
            }
        }
    }
    /// Кисть прошла по точке. Новый круг, когда она ушла на треть своего размера.
    pub fn sweep(&mut self, site: Site, x: f64, z: f64) {
        let (r, mut s) = (self.brush, self.stroke.take().unwrap_or_default());
        if s.clear.last().is_some_and(|c| (c[0] - x).hypot(c[1] - z) < r * 0.35) {
            self.stroke = Some(s);
            return;
        }
        let f = |v: f64| round(v, 10.0);
        s.clear.push([f(x), f(z), f(r), f64::from(u8::from(self.deep))]);
        let cls = WIPE[usize::from(self.deep)];
        let near = |a: f64, b: f64| (a - x).hypot(b - z) < r;
        let mut wood = Vec::new();
        for k in site.layout.kinds.iter().filter(|k| cls.contains(&k.cls.as_str())) {
            for i in k.start..k.start + k.count {
                let ([a, _, b], i) = (site.layout.place(i).pos.map(f64::from), i as u32);
                // передвинутое раньше кистью не трогается: в файле у него своя запись
                if near(a, b) && !self.off.contains(&i) && !self.taken.contains_key(&i) && !self.from.contains_key(&i) {
                    wood.push((i, self.goods.core(a, b)));
                }
            }
        }
        self.hide(&wood, true);
        s.wood.extend(wood);
        for i in 0..self.recs.len() {
            let o = &self.recs[i];
            if o.what == What::Model && o.live() && !o.ghost && cls.contains(&o.cls.as_str()) && near(o.now.x, o.now.z) {
                let a = o.now.clone();
                self.set(site, i, |o| o.del = true);
                s.list.push((i, a, self.recs[i].now.clone()));
            }
        }
        self.stroke = Some(s);
    }
    /// Кнопку отпустили: мазок становится одним шагом. Сколько убрано.
    pub fn lay(&mut self) -> Option<usize> {
        let s = self.stroke.take().filter(|s| !s.clear.is_empty())?;
        let n = s.wood.len() + s.list.len();
        self.clear.extend(&s.clear);
        self.log(s);
        Some(n)
    }

    /* ---------- обводка ---------- */

    /// Отрезки вокруг выбранного и под кистью.
    pub fn lines(&self, site: Site, brush: Option<[f64; 2]>) -> Vec<[[f64; 3]; 2]> {
        let mut out = Vec::new();
        let ring = |x: f64, z: f64, r: f64| {
            let p = move |i: usize| {
                let (s, c) = (i as f64 / 40.0 * TAU).sin_cos();
                let (u, v) = (x + c * r, z + s * r);
                [u, floor_at(site.map, u, v) + 0.15, v]
            };
            (0..40).map(move |i| [p(i), p(i + 1)])
        };
        for i in &self.sel {
            let r = &self.recs[*i];
            if r.what == What::Herd {
                out.extend(ring(r.now.x, r.now.z, r.r.max(2.0)));
                continue;
            }
            let Some(b) = self.bounds(site, *i) else { continue };
            let ((sy, cy), (sp, cp)) = (r.now.ry.sin_cos(), r.now.pitch.sin_cos());
            let corner = |k: usize| {
                let v: [f64; 3] = std::array::from_fn(|a| if k >> a & 1 == 1 { b.hi[a] } else { b.lo[a] } * r.now.s[a]);
                let (x, y) = (v[0] * cp - v[1] * sp, v[0] * sp + v[1] * cp);
                [r.now.x + x * cy + v[2] * sy, r.y + y, r.now.z - x * sy + v[2] * cy]
            };
            out.extend((0..8).flat_map(|k| [1, 2, 4].into_iter().filter(move |a| k & a == 0).map(move |a| (k, k | a))).map(|(a, b)| [corner(a), corner(b)]));
        }
        if let Some([x, z]) = brush {
            out.extend(ring(x, z, self.brush));
        }
        out
    }

    /* ---------- файл ---------- */

    /// Файл карты. `cars` и `herds`: что сейчас стоит, попадут в файл, только если их меняли.
    pub fn karta(&mut self, cars: Vec<Stand>, herds: Vec<Herd>) -> Karta {
        self.end();
        for i in 0..self.recs.len() {
            let r = &self.recs[i];
            if r.what != What::Model || !r.dirty || r.ghost || r.dead {
                continue;
            }
            let o = &r.now;
            let to = (!o.del).then(|| Spot { x: o.x, z: o.z, dy: o.dy, ry: o.ry, s: o.s, pitch: o.pitch }.neat());
            let was = r.item.and_then(|i| self.items[i].as_ref());
            let new = if !r.add {
                let look = (to.is_some() && (o.look != r.first || was.is_some_and(|q| q.look.is_some()))).then(|| o.look.clone());
                Some(Edit { id: r.id.clone(), at: Some(r.at), to, look, cls: None, pad: (to.is_some() && (o.pad || r.padded)).then_some(o.pad), col: None })
            } else if to.is_none() {
                None
            } else {
                let col = r.shapes.clone().or_else(|| r.own.as_ref().map(|(_, t)| self.goods.outline(t, &r.pose())));
                Some(Edit { id: r.id.clone(), at: None, to, look: Some(o.look.clone()), cls: Some(r.cls.clone()), pad: o.pad.then_some(true), col })
            };
            match r.item {
                Some(k) => self.items[k] = new,
                None if new.is_some() => {
                    self.items.push(new);
                    self.recs[i].item = Some(self.items.len() - 1);
                }
                None => {}
            }
        }
        Karta { items: self.items.iter().flatten().cloned().collect(), clear: self.clear.clone(), cars: self.cars.then_some(cars), herds: self.herds.then_some(herds) }
    }
}

const NOTHING: Bounds = Bounds { lo: [0.0; 3], hi: [0.0; 3] };

impl Rec {
    /// Машина: `key` пуст у новой. body: длина, высота, ширина.
    #[allow(clippy::too_many_arguments)]
    pub fn car(key: Option<u32>, id: &str, name: &str, at: [f64; 3], yaw: f64, [l, t, w]: [f64; 3], paint: Option<u32>, opt: Option<usize>) -> Rec {
        let body = Bounds { lo: [-l / 2.0, 0.0, -w / 2.0], hi: [l / 2.0, t, w / 2.0] };
        Rec { paint, opt, body, ..Rec::guest(What::Car, key, id, name.into(), at, yaw) }
    }
    pub fn herd(index: Option<u32>, h: &Herd, name: &str, y: f64) -> Rec {
        let mut r = Rec { r: h.r, pen: h.pen, ..Rec::guest(What::Herd, index, &h.id, format!("{name}, стадо"), [h.x, y, h.z], 0.0) };
        r.now.n = h.n;
        r
    }
    fn guest(what: What, tie: Option<u32>, id: &str, name: String, [x, y, z]: [f64; 3], ry: f64) -> Rec {
        let look = Look::new(1, &Value::Null);
        let now = State { x, z, dy: 0.0, ry, s: [1.0; 3], pitch: 0.0, del: false, look: look.clone(), pad: false, n: 0 };
        Rec { what, id: id.into(), name, cls: String::new(), now, y, tint: 1.0, tie, paint: None, opt: None, r: 0.0, pen: 0, body: NOTHING, ghost: false, dirty: false, dead: false, add: tie.is_none(), at: [x, z], first: look, item: None, own: None, shapes: None, out: false, padded: false }
    }
}
