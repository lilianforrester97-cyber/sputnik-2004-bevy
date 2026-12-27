//! Правки карты из редактора: файл `karta.json` и наложение его на готовую карту. Перенос `game/src/edits.js`.
//!
//! Правки владельца из браузерной игры уже запечены в `assets/world` (tools/export/game.mjs зовёт `applyEdits`),
//! поэтому здесь только новые, поверх них. Формат файла тот же. Ровная земля (`pad`) меняет карту и готовую сетку рельефа: см. relief.rs.
use crate::{
    data::{Kind, Layout, Place},
    fauna::Herd,
    fleet::Stand,
    land::{shore, water_at},
    lawn::Bans,
    map::{Map, Pad},
    models::{Bounds, Model, Models},
    relief::Relief,
    vehicle::Solid,
};
use serde_json::{Map as Object, Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs, io,
    path::Path,
};

/// До скольких метров рисуются ступени каждого класса.
pub const LODS: [(&str, [f32; 3]); 6] = [("tree", [102.0, 276.0, 810.0]), ("bush", [78.0, 210.0, 570.0]), ("rock", [120.0, 360.0, 1260.0]), ("big", [270.0, 720.0, 7800.0]), ("prop", [90.0, 255.0, 900.0]), ("small", [48.0, 135.0, 360.0])];
/// Что убирает кисть: только деревья и кусты или ещё камни с мелочью.
pub const WIPE: [&[&str]; 2] = [&["tree", "bush"], &["tree", "bush", "rock", "small"]];

pub fn lods(cls: &str) -> [f32; 3] {
    LODS.iter().find(|l| l.0 == cls).map_or([90.0, 255.0, 900.0], |l| l.1)
}
/// Округление как в игре: половина всегда вверх.
pub fn round(v: f64, k: f64) -> f64 {
    (v * k + 0.5).floor() / k
}
/// На чём здесь стоят: дорога, земля или вода.
pub fn floor_at(map: &Map, x: f64, z: f64) -> f64 {
    let h = map.drive(x, z).h;
    if shore(x, z) < 0.0 { h.max(water_at(x, z)) } else { h }
}
/// Размер одним числом: у растянутых по осям это высота.
pub fn size_of(s: [f64; 3]) -> f64 {
    s[1].abs()
}

/* ---------- файл ---------- */

/// Вариант модели: зерно и отличия от обычного вида.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub seed: u32,
    pub over: Value,
}
impl Look {
    pub fn new(seed: u32, over: &Value) -> Look {
        Look { seed, over: if over.is_object() { over.clone() } else { json!({}) } }
    }
    pub fn plain(&self) -> bool {
        self.over.as_object().is_none_or(|o| o.is_empty())
    }
}

/// Куда поставлено: `to` в файле. Высота от опоры, углы в радианах.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub z: f64,
    pub dy: f64,
    pub ry: f64,
    pub s: [f64; 3],
    pub pitch: f64,
}

/// Столкновения и огни новой модели в её собственных метрах.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Circle { at: [f64; 2], r: f64, hard: bool },
    Line { a: [f64; 2], b: [f64; 2], hard: bool },
    /// Лампа, дым или костёр.
    Light { tag: Tag, at: [f64; 3], k: f64 },
}

/// Одна запись `items`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Edit {
    pub id: String,
    /// Исходное место. Пусто: модель добавлена.
    pub at: Option<[f64; 2]>,
    /// Новое место. Пусто: модель убрана.
    pub to: Option<Spot>,
    /// Другой вариант передвинутой или вариант добавленной.
    pub look: Option<Look>,
    pub cls: Option<String>,
    /// Ровная земля под моделью. Пусто: какая была; ложь: площадку владельца убрали.
    pub pad: Option<bool>,
    pub col: Option<Vec<Shape>>,
}

/// Файл карты.
#[derive(Clone, Debug, Default)]
pub struct Karta {
    pub items: Vec<Edit>,
    /// x, z, радиус, что убрано: 0 деревья и кусты, 1 ещё камни и мелочь.
    pub clear: Vec<[f64; 4]>,
    /// Вся расстановка машин и стад, если её меняли.
    pub cars: Option<Vec<Stand>>,
    pub herds: Option<Vec<Herd>>,
}

/// Целые числа без «.0», как пишет браузер.
fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 { json!(v as i64) } else { json!(v) }
}
fn nums<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let a = v.as_array().filter(|a| a.len() >= N)?;
    let mut o = [0.0; N];
    for (o, v) in o.iter_mut().zip(a) {
        *o = v.as_f64()?;
    }
    Some(o)
}

impl Shape {
    fn read(v: &Value) -> Option<Shape> {
        let a = v.as_array()?;
        let n = |i: usize| a.get(i).and_then(Value::as_f64);
        let hard = |i: usize| n(i).is_some_and(|v| v != 0.0);
        Some(match a.first()?.as_str()? {
            "c" => Shape::Circle { at: [n(1)?, n(2)?], r: n(3)?, hard: hard(4) },
            "s" => Shape::Line { a: [n(1)?, n(2)?], b: [n(3)?, n(4)?], hard: hard(5) },
            t => Shape::Light { tag: [("l", Tag::Lamp), ("m", Tag::Smoke), ("f", Tag::Fire)].iter().find(|q| q.0 == t)?.1, at: [n(1)?, n(2)?, n(3)?], k: n(4).unwrap_or(1.0) },
        })
    }
    fn write(&self) -> Value {
        let (name, list) = match self {
            Shape::Circle { at, r, hard } => ("c", vec![at[0], at[1], *r, f64::from(u8::from(*hard))]),
            Shape::Line { a, b, hard } => ("s", vec![a[0], a[1], b[0], b[1], f64::from(u8::from(*hard))]),
            Shape::Light { tag, at, k } => (if *tag == Tag::Lamp { "l" } else if *tag == Tag::Smoke { "m" } else { "f" }, vec![at[0], at[1], at[2], *k]),
        };
        std::iter::once(json!(name)).chain(list.into_iter().map(num)).collect()
    }
}

impl Spot {
    fn read(v: &Value) -> Option<Spot> {
        let a = v.as_array()?;
        let n = |i: usize| a.get(i).and_then(Value::as_f64);
        let s = a.get(4).and_then(|s| s.as_f64().map(|s| [s; 3]).or_else(|| nums(s)))?;
        Some(Spot { x: n(0)?, z: n(1)?, dy: n(2)?, ry: n(3)?, s, pitch: n(5).unwrap_or(0.0) })
    }
    fn write(&self) -> Value {
        let s = if self.s[0] == self.s[1] && self.s[1] == self.s[2] { num(self.s[0]) } else { self.s.map(num).to_vec().into() };
        json!([num(self.x), num(self.z), num(self.dy), num(self.ry), s, num(self.pitch)])
    }
    /// Три знака, угол в пределах ±π.
    pub fn neat(self) -> Spot {
        let n = |v: f64| round(v, 1000.0);
        Spot { x: n(self.x), z: n(self.z), dy: n(self.dy), ry: n(self.ry.sin().atan2(self.ry.cos())), s: self.s.map(n), pitch: n(self.pitch) }
    }
}

impl Edit {
    fn read(v: &Value) -> Option<Edit> {
        let on = |k: &str| v.get(k).is_some_and(|q| !matches!(q, Value::Null | Value::Bool(false)) && q.as_f64() != Some(0.0));
        let look = |v: &Value| Some(Look::new(v.get("seed")?.as_u64()? as u32, v.get("over").unwrap_or(&Value::Null)));
        let (add, del) = (on("add"), on("del"));
        Some(Edit {
            id: v.get("id")?.as_str()?.into(),
            at: if add { None } else { Some(nums(v.get("at")?)?) },
            to: if del { None } else { Some(Spot::read(v.get("to")?)?) },
            look: if add { look(v) } else { v.get("as").and_then(look) },
            cls: v.get("cls").and_then(Value::as_str).map(String::from),
            pad: v.get("pad").map(|_| on("pad")),
            col: match v.get("col") {
                Some(Value::Array(a)) => Some(a.iter().map(Shape::read).collect::<Option<_>>()?),
                _ => None,
            },
        })
    }
    fn write(&self) -> Value {
        let mut o = Object::new();
        let mut put = |k: &str, v: Value| _ = o.insert(k.into(), v);
        put("id", json!(self.id));
        match self.at {
            Some(at) => put("at", at.map(num).to_vec().into()),
            None => put("add", json!(1)),
        }
        match self.to {
            Some(to) => put("to", to.write()),
            None => put("del", json!(1)),
        }
        if let Some(l) = &self.look {
            if self.at.is_some() {
                put("as", json!({ "seed": l.seed, "over": l.over }));
            } else {
                put("seed", json!(l.seed));
                if !l.plain() {
                    put("over", l.over.clone());
                }
            }
        }
        if let Some(c) = &self.cls {
            put("cls", json!(c));
        }
        if let Some(p) = self.pad {
            put("pad", json!(u8::from(p)));
        }
        if let Some(c) = &self.col {
            put("col", c.iter().map(Shape::write).collect());
        }
        o.into()
    }
}

impl Karta {
    /// Карта и число записей, которые прочитать не удалось.
    pub fn parse(text: &[u8]) -> Result<(Karta, usize), String> {
        let v: Value = serde_json::from_slice(text).map_err(|e| e.to_string())?;
        let items = v.get("items").and_then(Value::as_array).ok_or("нет списка моделей")?;
        let mut k = Karta { items: items.iter().filter_map(Edit::read).collect(), ..Karta::default() };
        let mut bad = items.len() - k.items.len();
        for c in v.get("clear").and_then(Value::as_array).into_iter().flatten() {
            match nums::<3>(c) {
                Some([x, z, r]) => k.clear.push([x, z, r, c.get(3).and_then(Value::as_f64).unwrap_or(0.0)]),
                None => bad += 1,
            }
        }
        fn list<T: serde::de::DeserializeOwned>(v: Option<&Value>, bad: &mut usize) -> Option<Vec<T>> {
            let a = v?.as_array()?;
            let l: Vec<T> = a.iter().filter_map(|q| serde_json::from_value(q.clone()).ok()).collect();
            *bad += a.len() - l.len();
            Some(l)
        }
        (k.cars, k.herds) = (list(v.get("cars"), &mut bad), list(v.get("herds"), &mut bad));
        Ok((k, bad))
    }
    pub fn text(&self) -> String {
        let mut o = json!({ "v": 1, "game": "СПУТНИК 2004", "items": self.items.iter().map(Edit::write).collect::<Vec<_>>(), "clear": self.clear.iter().map(|c| c.map(num).to_vec()).collect::<Vec<_>>() });
        if let Some(l) = &self.cars {
            o["cars"] = l
                .iter()
                .map(|c| {
                    let mut v = json!({ "id": c.id, "x": num(c.x), "z": num(c.z), "yaw": num(c.yaw), "paint": c.paint });
                    if let Some(k) = &c.opt {
                        v["opt"] = json!(k);
                    }
                    v
                })
                .collect();
        }
        if let Some(l) = &self.herds {
            o["herds"] = l
                .iter()
                .map(|h| {
                    let mut v = json!({ "id": h.id, "n": h.n, "x": num(h.x), "z": num(h.z), "r": num(h.r) });
                    if h.pen > 0 {
                        v["pen"] = json!(h.pen);
                    }
                    v
                })
                .collect();
        }
        o.to_string()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.clear.is_empty() && self.cars.is_none() && self.herds.is_none()
    }
    /// Нет файла: правок нет. Испорченный откладывается рядом с именем `karta.bad.json`, чтобы новая запись его не затёрла.
    pub fn load(file: &Path) -> Result<Karta, String> {
        let text = match fs::read(file) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Karta::default()),
            Err(e) => return Err(e.to_string()),
        };
        let spare = file.with_extension("bad.json");
        match Karta::parse(&text) {
            Ok((k, 0)) => Ok(k),
            Ok((k, _)) => {
                let _ = fs::copy(file, &spare);
                Ok(k)
            }
            Err(e) => {
                let _ = fs::rename(file, &spare);
                Err(format!("{e}, файл отложен: {}", spare.display()))
            }
        }
    }
    /// Сначала рядом, потом на место: оборванная запись не портит прежний файл.
    pub fn store(&self, file: &Path) -> io::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let new = file.with_extension("new");
        fs::write(&new, self.text())?;
        fs::rename(&new, file)
    }
}

/* ---------- принадлежности: столкновения, лампы, дым, имена, столбы ---------- */

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Tag {
    Circle,
    Seg,
    Lamp,
    Smoke,
    Fire,
    /// Место на карте.
    Place,
    /// Столб проводов.
    Pole,
}
/// Где что лежит в `world.json`.
const LISTS: [(Tag, &str); 7] = [(Tag::Circle, "/circles"), (Tag::Seg, "/segs"), (Tag::Lamp, "/lamps"), (Tag::Smoke, "/smokes"), (Tag::Fire, "/fauna/extra/fires"), (Tag::Place, "/places"), (Tag::Pole, "/poles")];

/// Вещь, которая лежит отдельно от своей модели, но ездит вместе с ней.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thing {
    pub tag: Tag,
    /// x, z; дальше второй конец отрезка или направление дороги у дома.
    pub p: [f64; 4],
    pub y: Option<f64>,
    /// Радиус круга, сила лампы, поворот столба; у отрезка 1, если это отбойник.
    pub r: f64,
    /// Твёрдое; у места: дом у дороги, а не имя; лампа, дым и костёр: горит; столб: бетонный.
    pub hard: bool,
    /// Чьё: номер предмета в расстановке.
    pub own: Option<u32>,
    pub off: bool,
    /// Из какой записи `world.json` взято.
    from: Option<usize>,
}

/// Принадлежность модели: номер вещи и какой она была до движения.
#[derive(Clone, Copy, Debug)]
pub struct Tie {
    pub i: usize,
    was: Thing,
}

/// Где стоит модель.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub ry: f64,
    pub s: f64,
}
impl Pose {
    pub const ZERO: Pose = Pose { x: 0.0, y: 0.0, z: 0.0, ry: 0.0, s: 1.0 };
    fn of(p: &Place) -> Pose {
        Pose { x: p.pos[0] as f64, y: p.pos[1] as f64, z: p.pos[2] as f64, ry: p.yaw as f64, s: (p.scale[1] as f64).abs() }
    }
}

/// Перенос с места a на место q вместе с поворотом и размером.
struct Shift {
    a: Pose,
    q: Pose,
    k: f64,
    turn: [f64; 4],
}
impl Shift {
    fn new(a: &Pose, q: &Pose) -> Shift {
        let ((sa, ca), (sb, cb)) = (a.ry.sin_cos(), q.ry.sin_cos());
        Shift { a: *a, q: *q, k: q.s / if a.s == 0.0 { 1.0 } else { a.s }, turn: [ca, sa, cb, sb] }
    }
    fn y(&self, y: f64) -> f64 {
        self.q.y + (y - self.a.y) * self.k
    }
    fn p(&self, x: f64, z: f64) -> [f64; 2] {
        let ([ca, sa, cb, sb], dx, dz) = (self.turn, x - self.a.x, z - self.a.z);
        let (u, v) = ((dx * ca - dz * sa) * self.k, (dx * sa + dz * ca) * self.k);
        [self.q.x + u * cb + v * sb, self.q.z - u * sb + v * cb]
    }
}

/// Все принадлежности карты. Номера постоянные: убранное остаётся на своём месте с пометкой `off`.
#[derive(Clone, Default)]
pub struct Goods {
    pub all: Vec<Thing>,
    /// Что изменилось с прошлого раза: забирает тот, кто показывает.
    pub fresh: BTreeSet<usize>,
}

impl Goods {
    pub fn read(about: &Value) -> Goods {
        let mut all = Vec::new();
        for (tag, path) in LISTS {
            for (i, v) in about.pointer(path).and_then(Value::as_array).into_iter().flatten().enumerate() {
                let gate = v.get("a").filter(|_| tag == Tag::Place);
                let at = gate.unwrap_or(v);
                let n = |k: &str| at.get(k).and_then(Value::as_f64);
                let p = match (tag, v.get("a").and_then(nums::<2>), v.get("b").and_then(nums::<2>)) {
                    (Tag::Seg, Some(a), Some(b)) => [a[0], a[1], b[0], b[1]],
                    _ => [n("x").unwrap_or(0.0), n("z").unwrap_or(0.0), n("tx").unwrap_or(0.0), n("tz").unwrap_or(0.0)],
                };
                let r = match tag {
                    Tag::Circle => n("r").unwrap_or(0.0),
                    Tag::Pole => n("ry").unwrap_or(0.0),
                    Tag::Seg => f64::from(u8::from(v.get("rail").is_some_and(|q| !matches!(q, Value::Null | Value::Bool(false))))),
                    _ => n("k").unwrap_or(1.0),
                };
                let yes = |k: &str, or: bool| v.get(k).and_then(Value::as_bool).unwrap_or(or);
                let hard = match tag {
                    Tag::Place => gate.is_some(),
                    Tag::Lamp | Tag::Smoke | Tag::Fire => yes("on", true),
                    Tag::Pole => yes("conc", false),
                    _ => yes("hard", false),
                };
                all.push(Thing { tag, p, y: v.get("y").and_then(Value::as_f64), r, hard, own: None, off: v.is_null(), from: Some(i) });
            }
        }
        Goods { all, fresh: BTreeSet::new() }
    }
    /// Записать обратно в `world.json`: дальше его читают все остальные.
    pub fn write(&self, about: &mut Value) {
        for (tag, path) in LISTS {
            let Some(list) = about.pointer_mut(path).and_then(Value::as_array_mut) else { continue };
            let old = std::mem::take(list);
            for t in self.all.iter().filter(|t| t.tag == tag) {
                if t.off {
                    // пропуск в ряду столбов: провода здесь обрываются
                    if tag == Tag::Pole {
                        list.push(Value::Null);
                    }
                    continue;
                }
                let mut v = t.from.map_or_else(|| json!({ "hard": t.hard, "on": true, "k": t.r }), |i| old[i].clone());
                if tag == Tag::Seg {
                    (v["a"], v["b"]) = (json!([t.p[0], t.p[1]]), json!([t.p[2], t.p[3]]));
                } else {
                    let gate = tag == Tag::Place && t.hard;
                    let at = if gate { &mut v["a"] } else { &mut v };
                    (at["x"], at["z"]) = (json!(t.p[0]), json!(t.p[1]));
                    if gate {
                        (at["tx"], at["tz"]) = (json!(t.p[2]), json!(t.p[3]));
                    }
                    match tag {
                        Tag::Circle => v["r"] = json!(t.r),
                        Tag::Pole => v["ry"] = json!(t.r),
                        _ => {}
                    }
                    if let Some(y) = t.y {
                        v["y"] = json!(y);
                    }
                }
                list.push(v);
            }
        }
    }
    /// Препятствия в том порядке, в каком их читает `Colliders`: сначала круги, потом отрезки.
    pub fn solids(&self) -> impl Iterator<Item = usize> + '_ {
        [Tag::Circle, Tag::Seg].into_iter().flat_map(move |tag| (0..self.all.len()).filter(move |i| self.all[*i].tag == tag && !self.all[*i].off))
    }
    /// Препятствие для физики; `None`, если вещь убрана или это не препятствие.
    pub fn block(&self, i: usize) -> Option<Solid> {
        let t = self.all[i];
        match t.tag {
            _ if t.off => None,
            Tag::Circle => Some(Solid::Post { x: t.p[0], z: t.p[1], r: t.r, y: t.y }),
            Tag::Seg => Some(Solid::Line { a: [t.p[0], t.p[1]], b: [t.p[2], t.p[3]], rail: (t.r > 0.0).then_some(1.0) }),
            _ => None,
        }
    }
    /// Что горит: место и сила.
    pub fn lights(&self, tag: Tag) -> impl Iterator<Item = [f32; 4]> + '_ {
        self.all.iter().filter(move |t| t.tag == tag && !t.off && t.hard).map(|t| [t.p[0], t.y.unwrap_or(0.0), t.p[1], t.r].map(|v| v as f32))
    }
    /// Провода между соседними столбами: концы отрезков парами. Там, где столба нет или до него дальше 60 м, ряд обрывается.
    pub fn wires(&self) -> Vec<[f32; 3]> {
        // где висят провода на деревянном и на бетонном столбе
        const HOOKS: [[[f64; 3]; 3]; 2] = [[[-0.84, 8.04, 0.235], [0.3, 8.04, 0.235], [0.84, 8.04, 0.235]], [[-0.86, 8.5, 0.0], [0.0, 8.86, 0.0], [0.86, 8.5, 0.0]]];
        const PARTS: u32 = 12;
        let poles: Vec<&Thing> = self.all.iter().filter(|t| t.tag == Tag::Pole).collect();
        let hook = |t: &Thing, i: usize| {
            let ([x, y, z], (s, c)) = (HOOKS[usize::from(t.hard)][i], t.r.sin_cos());
            [t.p[0] + x * c + z * s, t.y.unwrap_or(0.0) + y, t.p[1] - x * s + z * c]
        };
        let mut out = Vec::new();
        for q in poles.windows(2) {
            let (a, b) = (q[0], q[1]);
            let d = (b.p[0] - a.p[0]).hypot(b.p[1] - a.p[1]);
            if a.off || b.off || d > 60.0 {
                continue;
            }
            for i in 0..3 {
                let (a, b) = (hook(a, i), hook(b, i));
                let at = |k: u32| {
                    let t = f64::from(k) / f64::from(PARTS);
                    let sag = 0.022 * d * 4.0 * t * (1.0 - t);
                    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t - sag, a[2] + (b[2] - a[2]) * t].map(|v| v as f32)
                };
                out.extend((0..PARTS).flat_map(|k| [at(k), at(k + 1)]));
            }
        }
        out
    }
    /// Свой круг дерева или предмета стоит ровно в его середине.
    pub fn core(&self, x: f64, z: f64) -> Option<usize> {
        self.all.iter().position(|t| t.tag == Tag::Circle && !t.off && (t.p[0] - x).abs() < 2e-3 && (t.p[1] - z).abs() < 2e-3)
    }
    fn mine(&self, i: usize, me: u32) -> bool {
        !self.all[i].off && self.all[i].own.is_none_or(|o| o == me)
    }
    fn take(&mut self, i: usize, me: u32, out: &mut Vec<Tie>) {
        self.all[i].own = Some(me);
        out.push(Tie { i, was: self.all[i] });
    }

    /// Всё, что принадлежит модели `me`. От длинного забора отрезается кусок по ширине модели.
    pub fn attach(&mut self, cls: &str, me: u32, o: &Pose, b: Option<&Bounds>) -> Vec<Tie> {
        let mut out = Vec::new();
        if let Some(i) = self.core(o.x, o.z).filter(|i| self.mine(*i, me)) {
            self.take(i, me, &mut out);
        }
        let Some(b) = b.filter(|_| !light(cls)) else { return out };
        let (k, (s, c)) = (o.s, o.ry.sin_cos());
        let reach = (-b.lo[0]).max(b.hi[0]).hypot((-b.lo[2]).max(b.hi[2])) * k + 2.6;
        let inside = |x: f64, z: f64, e: f64| {
            let (dx, dz) = (x - o.x, z - o.z);
            if dx.abs() > reach || dz.abs() > reach {
                return false;
            }
            let (u, v) = (dx * c - dz * s, dx * s + dz * c);
            u > b.lo[0] * k - e && u < b.hi[0] * k + e && v > b.lo[2] * k - e && v < b.hi[2] * k + e
        };
        let own: Vec<usize> = out.iter().map(|t| t.i).collect();
        let mut i = 0;
        while i < self.all.len() {
            let t = self.all[i];
            let [x, z, x2, z2] = t.p;
            let near = |lim: f64| (x - o.x).hypot(z - o.z) < lim;
            if !own.contains(&i) && self.mine(i, me) {
                let ours = match t.tag {
                    Tag::Circle => inside(x, z, 0.35),
                    Tag::Seg => (inside(x, z, 0.9) && inside(x2, z2, 0.9)) || self.cut(i, o, b),
                    Tag::Lamp => inside(x, z, 1.6),
                    Tag::Smoke => inside(x, z, 0.6),
                    Tag::Fire => inside(x, z, 0.4),
                    Tag::Place => (cls == "big" || cls == "prop") && near(if t.hard || cls == "big" { 1.5 } else { 0.4 }),
                    Tag::Pole => near(0.05),
                };
                if ours {
                    self.take(i, me, &mut out);
                }
            }
            i += 1;
        }
        out
    }
    /// Кусок длинного забора у модели становится отдельным отрезком.
    fn cut(&mut self, i: usize, o: &Pose, b: &Bounds) -> bool {
        let q = self.all[i];
        let [ax, az, bx, bz] = q.p;
        let (vx, vz) = (bx - ax, bz - az);
        let l = vx.hypot(vz);
        if l < 5.0 || q.hard {
            return false;
        }
        let t = ((o.x - ax) * vx + (o.z - az) * vz) / (l * l);
        let w = (b.hi[0] - b.lo[0]).max(b.hi[2] - b.lo[2]) * o.s / 2.0 / l;
        if !(0.0..=1.0).contains(&t) || (ax + vx * t - o.x).hypot(az + vz * t - o.z) > 0.5 {
            return false;
        }
        let (t0, t1) = ((t - w).max(0.0), (t + w).min(1.0));
        let part = |e: f64, f: f64| Thing { p: [ax + vx * e, az + vz * e, ax + vx * f, az + vz * f], ..q };
        self.all[i] = part(t0, t1);
        self.fresh.insert(i);
        for (e, f) in [(0.0, t0), (t1, 1.0)] {
            if (f - e) * l > 0.3 {
                self.fresh.insert(self.all.len());
                self.all.push(part(e, f));
            }
        }
        true
    }

    /// Модель стояла на `a`, теперь стоит на `q`.
    pub fn shift(&mut self, ties: &[Tie], a: &Pose, q: &Pose) {
        let t = Shift::new(a, q);
        for Tie { i, was: b } in ties {
            let o = &mut self.all[*i];
            [o.p[0], o.p[1]] = t.p(b.p[0], b.p[1]);
            match b.tag {
                Tag::Circle => {
                    o.r = b.r * t.k;
                    o.y = b.y.map(|_| q.y + 0.6);
                }
                Tag::Seg => [o.p[2], o.p[3]] = t.p(b.p[2], b.p[3]),
                Tag::Lamp | Tag::Smoke | Tag::Fire => o.y = b.y.map(|y| t.y(y)),
                Tag::Pole => {
                    o.y = b.y.map(|y| t.y(y));
                    o.r = b.r + q.ry - a.ry;
                }
                Tag::Place if b.hard => {
                    let (s, c) = (q.ry - a.ry).sin_cos();
                    (o.p[2], o.p[3]) = (b.p[2] * c + b.p[3] * s, b.p[3] * c - b.p[2] * s);
                    o.y = b.y.map(|y| t.y(y));
                }
                Tag::Place => {}
            }
            self.fresh.insert(*i);
        }
    }
    /// Убрать вместе с моделью или вернуть.
    pub fn hide(&mut self, ties: &[Tie], off: bool) {
        for t in ties {
            self.all[t.i].off = off;
            self.fresh.insert(t.i);
        }
    }

    /// Форма модели в её собственных метрах: для копии и для файла.
    pub fn outline(&self, ties: &[Tie], a: &Pose) -> Vec<Shape> {
        let (t, f) = (Shift::new(a, &Pose::ZERO), |v: f64| round(v, 100.0));
        let form = |t0: &Tie| {
            let q = &self.all[t0.i];
            let at = t.p(q.p[0], q.p[1]).map(f);
            Some(match q.tag {
                Tag::Circle => Shape::Circle { at, r: f(q.r * t.k), hard: q.hard },
                Tag::Seg => Shape::Line { a: at, b: t.p(q.p[2], q.p[3]).map(f), hard: q.hard },
                Tag::Lamp | Tag::Smoke | Tag::Fire => Shape::Light { tag: q.tag, at: [at[0], f(t.y(q.y?)), at[1]], k: q.r },
                Tag::Place | Tag::Pole => return None,
            })
        };
        ties.iter().filter_map(form).collect()
    }
    /// Та же форма вещами на карте.
    pub fn solid(&mut self, shapes: &[Shape], me: u32, o: &Pose) -> Vec<Tie> {
        let t = Shift::new(&Pose::ZERO, o);
        let new = |tag, p: [f64; 4], y, r, hard| Thing { tag, p, y, r, hard, own: Some(me), off: false, from: None };
        let mut out = Vec::new();
        for q in shapes {
            let thing = match *q {
                Shape::Circle { at, r, hard } => {
                    let [x, z] = t.p(at[0], at[1]);
                    new(Tag::Circle, [x, z, 0.0, 0.0], None, r * t.k, hard)
                }
                Shape::Line { a, b, hard } => {
                    let (a, b) = (t.p(a[0], a[1]), t.p(b[0], b[1]));
                    new(Tag::Seg, [a[0], a[1], b[0], b[1]], None, 0.0, hard)
                }
                Shape::Light { tag, at, k } => {
                    let [x, z] = t.p(at[0], at[2]);
                    new(tag, [x, z, 0.0, 0.0], Some(t.y(at[1])), k, true)
                }
            };
            self.fresh.insert(self.all.len());
            out.push(Tie { i: self.all.len(), was: thing });
            self.all.push(thing);
        }
        out
    }
}

/// У дерева, куста и мелочи только свой круг.
pub fn light(cls: &str) -> bool {
    matches!(cls, "tree" | "bush" | "small")
}

/// Форма модели, которой ещё нет на карте: по классу и размеру.
pub fn guess(id: &str, cls: &str, b: &Bounds) -> Vec<Shape> {
    if cls == "small" || cls == "bush" || ["gallery", "gate", "bridge", "arch", "layby", "sign_", "grayling", "eagle"].iter().any(|k| id.contains(k)) {
        return Vec::new();
    }
    let f = |v: f64| round(v, 100.0);
    let circle = |x: f64, z: f64, r: f64| vec![Shape::Circle { at: [f(x), f(z)], r: f(r), hard: true }];
    if cls == "tree" {
        return circle(0.0, 0.0, 0.34);
    }
    let (hx, hz) = ((b.hi[0] - b.lo[0]) / 2.0, (b.hi[2] - b.lo[2]) / 2.0);
    let (cx, cz) = ((b.hi[0] + b.lo[0]) / 2.0, (b.hi[2] + b.lo[2]) / 2.0);
    let (lo, hi) = (hx.min(hz), hx.max(hz));
    let line = |a: [f64; 2], b: [f64; 2]| Shape::Line { a: a.map(f), b: b.map(f), hard: true };
    if hi < 0.16 {
        circle(0.0, 0.0, 0.12)
    } else if cls == "rock" {
        circle(cx, cz, (hx + hz) / 2.0 * 0.85)
    } else if hi / lo > 4.0 {
        vec![if hx > hz { line([cx - hx, cz], [cx + hx, cz]) } else { line([cx, cz - hz], [cx, cz + hz]) }]
    } else if hi < 1.1 {
        circle(cx, cz, (hx + hz) / 2.0 * 0.9)
    } else {
        let p = [[-hx, -hz], [hx, -hz], [hx, hz], [-hx, hz]].map(|[u, v]| [cx + u * 0.94, cz + v * 0.94]);
        (0..4).map(|i| line(p[i], p[(i + 1) % 4])).collect()
    }
}

/* ---------- наложение на карту ---------- */

/// Готовая карта из `assets/world`, пока её никто не прочитал.
pub struct World {
    pub layout: Layout,
    /// `world.json`
    pub about: Value,
    pub bans: Bans,
    /// Предметы, которые двигал или ставил владелец: у них записана высота над опорой, и за новой землёй они идут сами.
    pub fixed: HashSet<u32>,
}

pub struct Laid {
    pub found: usize,
    /// Правки, которым не нашлось модели.
    pub lost: usize,
    /// Добавленные, которые уже стоят: файл из браузерной игры, его правки запечены.
    pub twice: usize,
    pub goods: Goods,
    /// Номер предмета в расстановке и его запись в `items`.
    pub from: HashMap<u32, usize>,
    /// Что поменялось в сетке рельефа под ровной землёй.
    pub relief: Relief,
}

/// Радиус ровной земли под моделью.
fn pad_size(b: &Bounds, s: f64) -> f64 {
    ((b.hi[0] - b.lo[0]).hypot(b.hi[2] - b.lo[2]) / 2.0 * s * 0.95).min(26.0)
}
/// Ровная земля, которую владелец сделал под этой моделью: номер в `pads`. Площадки самой карты сюда не попадают.
pub fn pad_of(map: &Map, b: &Bounds, a: &Pose) -> Option<usize> {
    let r = pad_size(b, a.s);
    map.pads.iter().position(|p| p.f == Some(4.0) && p.w == 6.0 && (p.x - a.x).abs() < 2e-3 && (p.z - a.z).abs() < 2e-3 && (p.r - r).abs() < 2e-3)
}

/// Место с точностью до сантиметра: по нему правка находит свою модель.
pub fn cm(x: f64, z: f64) -> (i64, i64) {
    ((x * 100.0).round() as i64, (z * 100.0).round() as i64)
}
/// Все сантиметры, в которые место могло попасть: у моделей владельца три знака, и пятёрка в третьем
/// при пересчёте в f32 округляется то вверх, то вниз.
fn cms(x: f64, z: f64) -> impl Iterator<Item = (i64, i64)> {
    [-1e-3, 1e-3].into_iter().flat_map(move |a| [-1e-3, 1e-3].map(|b| cm(x + a, z + b)))
}

/// Ровная земля. Площадки ложатся раньше, чем кто-нибудь спросит высоту, а предметы рядом меняют её как в игре:
/// правленые владельцем идут за землёй, расставленные генератором остаются на прежней и только подгоняются к новой сетке.
#[allow(clippy::too_many_arguments)]
fn level(map: &mut Map, models: &Models, w: &World, e: &Karta, jobs: &[Job], obs: &mut [Ob], kinds: &[Kind], goods: &mut Goods) -> Relief {
    let (mut gone, mut new) = (Vec::new(), Vec::new());
    for Job { item, ob } in jobs {
        let q = &e.items[*item];
        let was = ob.as_ref().and_then(|(n, a, _)| Some((models.by_file(&kinds[obs[*n].kind].file)?, a)));
        let own = was.and_then(|(m, a)| pad_of(map, &models.low(m)?, a));
        let want = q.to.filter(|_| q.pad.unwrap_or(own.is_some())).and_then(|to| {
            let m = match (&q.look, was) {
                (None, Some((m, _))) => m,
                (l, _) => models.closest(&q.id, l.as_ref().unwrap_or(&Look::new(1, &Value::Null)), q.cls.as_deref().unwrap_or(""))?,
            };
            Some(Pad { x: to.x, z: to.z, y: 0.0, r: pad_size(&models.low(m)?, size_of(to.s)), w: 6.0, f: Some(4.0) })
        });
        // модель повернули или сменили ей высоту: земля под ней прежняя
        let same = |i: &usize, p: &Pad| (map.pads[*i].x - p.x).abs() < 2e-3 && (map.pads[*i].z - p.z).abs() < 2e-3 && (map.pads[*i].r - p.r).abs() < 2e-3;
        if !own.as_ref().zip(want.as_ref()).is_some_and(|(i, p)| same(i, p)) {
            gone.extend(own);
            new.extend(want);
        }
    }
    if gone.is_empty() && new.is_empty() {
        return Relief::default();
    }
    // клетки мельчают и вокруг площадки: 16, 32 и 64 м
    let zone: Vec<[f64; 3]> = gone.iter().map(|i| &map.pads[*i]).chain(&new).map(|p| [p.x, p.z, p.r + p.w + 192.0]).collect();
    let moved: HashSet<usize> = jobs.iter().filter_map(|j| Some(j.ob.as_ref()?.0)).collect();
    let near = |o: &Ob| zone.iter().any(|z| (o.place.pos[0] as f64 - z[0]).abs() < z[2] && (o.place.pos[2] as f64 - z[1]).abs() < z[2]);
    let heights = |map: &Map, o: &Ob| {
        let [x, _, z] = o.place.pos.map(f64::from);
        [map.ground(x, z), map.mesh(x, z), floor_at(map, x, z)]
    };
    let list: Vec<(usize, [f64; 3])> = obs.iter().enumerate().filter(|(n, o)| !o.gone && !moved.contains(n) && near(o)).map(|(n, o)| (n, heights(map, o))).collect();
    let relief = map.flatten(&gone, new);
    for (n, [g0, m0, f0]) in list {
        let [g1, m1, f1] = heights(map, &obs[n]);
        let [x, y, z] = obs[n].place.pos.map(f64::from);
        if w.fixed.contains(&(n as u32)) {
            if f0 == f1 {
                continue;
            }
            let (a, k) = (Pose::of(&obs[n].place), &kinds[obs[n].kind]);
            let b = models.by_file(&k.file).filter(|_| !light(&k.cls)).and_then(|m| models.low(m));
            let ties = goods.attach(&k.cls, n as u32, &a, b.as_ref());
            goods.shift(&ties, &a, &Pose { y: y + f1 - f0, ..a });
            obs[n].place.pos[1] = (y + f1 - f0) as f32;
        } else if (g0, m0) != (g1, m1) && map.road(x, z, None, None).is_none_or(|q| q.e >= 0.6) {
            // какой высота была до подгонки к прежней сетке
            let raw = Some(y - (m0 - g0)).filter(|r| (r - g0).abs() < 2.6).unwrap_or(y);
            obs[n].place.pos[1] = if (raw - g1).abs() < 2.6 { raw + m1 - g1 } else { raw } as f32;
        }
    }
    relief
}

struct Ob {
    kind: usize,
    place: Place,
    gone: bool,
    item: Option<usize>,
}

/// Одна найденная правка: что двигать и что едет вместе.
struct Job {
    item: usize,
    ob: Option<(usize, Pose, Vec<Tie>)>,
}

pub fn apply(map: &mut Map, models: &Models, w: &mut World, e: &Karta) -> Laid {
    let mut goods = Goods::read(&w.about);
    let mut laid = Laid { found: 0, lost: 0, twice: 0, goods: Goods::default(), from: HashMap::new(), relief: Relief::default() };
    if e.is_empty() {
        laid.goods = goods;
        return laid;
    }
    let mut kinds = w.layout.kinds.clone();
    let mut obs: Vec<Ob> = kinds.iter().enumerate().flat_map(|(kind, k)| w.layout.places(k).map(move |place| Ob { kind, place, gone: false, item: None })).collect();

    // чьи это правки
    let mut want: HashMap<(&str, (i64, i64)), usize> = HashMap::new();
    let mut adds: HashSet<(&str, (i64, i64))> = HashSet::new();
    for (i, q) in e.items.iter().enumerate() {
        match (q.at, q.to) {
            (Some(at), _) => _ = want.insert((&q.id, cm(at[0], at[1])), i),
            (None, Some(to)) => _ = adds.insert((&q.id, cm(to.x, to.z))),
            _ => {}
        }
    }
    let mut hit: HashMap<usize, usize> = HashMap::new();
    let mut there: HashMap<(String, (i64, i64)), Place> = HashMap::new();
    for (n, o) in obs.iter().enumerate() {
        let id = kinds[o.kind].id.as_str();
        for key in cms(o.place.pos[0] as f64, o.place.pos[2] as f64).map(|c| (id, c)) {
            if let Some(i) = want.get(&key) {
                hit.entry(*i).or_insert(n);
            }
            if adds.contains(&key) {
                there.insert((id.into(), key.1), o.place);
            }
        }
    }

    // вырубка: найденные правкой не трогаются
    let keep: HashSet<usize> = hit.values().copied().collect();
    for (n, o) in obs.iter_mut().enumerate().filter(|_| !e.clear.is_empty()) {
        let (cls, [x, _, z]) = (kinds[o.kind].cls.as_str(), o.place.pos.map(f64::from));
        if !keep.contains(&n) && e.clear.iter().any(|c| WIPE[usize::from(c[3] != 0.0)].contains(&cls) && (x - c[0]).powi(2) + (z - c[1]).powi(2) < c[2] * c[2]) {
            o.gone = true;
            if let Some(i) = goods.core(x, z) {
                goods.all[i].off = true;
            }
        }
    }

    // сначала узнать, что чьё, потом двигать
    let mut jobs = Vec::new();
    for (item, q) in e.items.iter().enumerate() {
        match (q.at, hit.get(&item)) {
            (None, _) => {
                let stands = |p: &Place, to: &Spot| (p.pos[0] as f64 - to.x).abs() < 2e-3 && (p.pos[2] as f64 - to.z).abs() < 2e-3 && ((p.yaw as f64 - to.ry) / 2.0).sin().abs() < 0.01;
                if q.to.is_some_and(|to| there.get(&(q.id.clone(), cm(to.x, to.z))).is_some_and(|p| stands(p, &to))) {
                    laid.twice += 1;
                } else {
                    jobs.push(Job { item, ob: None });
                }
            }
            (Some(_), None) => laid.lost += 1,
            (Some(_), Some(n)) => {
                let (o, k) = (&obs[*n], &kinds[obs[*n].kind]);
                let a = Pose::of(&o.place);
                let b = models.find(&k.id, &Look::new(k.seed, &k.over)).filter(|_| !light(&k.cls)).and_then(|m| models.low(m));
                let ties = goods.attach(&k.cls, *n as u32, &a, b.as_ref());
                jobs.push(Job { item, ob: Some((*n, a, ties)) });
            }
        }
    }
    laid.found = hit.len();
    laid.relief = level(map, models, w, e, &jobs, &mut obs, &kinds, &mut goods);

    let mut kind_of = |id: &str, look: &Look, cls: &str| -> Option<(usize, Model)> {
        let m = models.closest(id, look, cls)?;
        let i = kinds.iter().position(|k| k.file == m.file).unwrap_or_else(|| {
            kinds.push(Kind { file: m.file.clone(), id: id.into(), seed: m.seed, over: m.over.clone(), cls: m.cls.clone(), lod: lods(&m.cls), start: 0, count: 0 });
            kinds.len() - 1
        });
        Some((i, m.clone()))
    };
    for Job { item, ob } in jobs {
        let q = &e.items[item];
        let was = ob.as_ref().map(|(n, ..)| w.layout.kinds[obs[*n].kind].clone());
        if let (Some((_, a, _)), Some(k)) = (&ob, &was)
            && !light(&k.cls)
        {
            w.bans.keep.retain(|k| (k[0] - a.x).hypot(k[1] - a.z) >= 0.6);
            w.bans.floors.retain(|f| (f[0] - a.x).hypot(f[1] - a.z) >= 0.6);
        }
        let Some(to) = q.to else {
            if let Some((n, _, ties)) = &ob {
                obs[*n].gone = true;
                goods.hide(ties, true);
            }
            continue;
        };
        let look = q.look.clone();
        let cls = was.as_ref().map(|k| k.cls.clone()).or(q.cls.clone()).unwrap_or_else(|| models.class(&q.id).into());
        let new = match (&was, &look) {
            (Some(_), None) => None,
            (_, l) => match kind_of(&q.id, l.as_ref().unwrap_or(&Look::new(1, &Value::Null)), &cls) {
                Some(k) => Some(k),
                // такой модели в этой версии нет
                None => {
                    laid.lost += 1;
                    continue;
                }
            },
        };
        let y = floor_at(map, to.x, to.z) + to.dy;
        let place = Place { pos: [to.x as f32, y as f32, to.z as f32], yaw: to.ry as f32, scale: to.s.map(|v| v as f32), pitch: to.pitch as f32, tint: ob.as_ref().map_or(1.0, |(n, ..)| obs[*n].place.tint) };
        let pose = Pose { x: to.x, y, z: to.z, ry: to.ry, s: size_of(to.s) };
        match ob {
            Some((n, a, ties)) => {
                goods.shift(&ties, &a, &pose);
                obs[n].place = place;
                obs[n].item = Some(item);
                if let Some((k, _)) = &new {
                    obs[n].kind = *k;
                }
            }
            None => {
                let (k, m) = new.as_ref().expect("у новой вид известен");
                let shapes = q.col.clone().unwrap_or_else(|| models.low(m).map_or(Vec::new(), |b| guess(&q.id, &cls, &b)));
                goods.solid(&shapes, obs.len() as u32, &pose);
                obs.push(Ob { kind: *k, place, gone: false, item: Some(item) });
            }
        }
        // под новым местом трава не растёт
        if matches!(cls.as_str(), "big" | "prop" | "rock") {
            let m = match (&new, &was) {
                (Some((_, m)), _) => Some(m.clone()),
                (None, Some(k)) => models.find(&k.id, &Look::new(k.seed, &k.over)).cloned(),
                _ => None,
            };
            let Some((m, b)) = m.and_then(|m| models.low(&m).map(|b| (m, b))) else { continue };
            let (hx, hz) = ((b.hi[0] - b.lo[0]) / 2.0 * pose.s, (b.hi[2] - b.lo[2]) / 2.0 * pose.s);
            if m.kind == "house" {
                let c = Shift::new(&Pose::ZERO, &pose).p((b.hi[0] + b.lo[0]) / 2.0, (b.hi[2] + b.lo[2]) / 2.0);
                w.bans.floors.push(vec![c[0], c[1], to.ry.cos(), to.ry.sin(), hx * 0.96, hz * 0.96]);
            }
            w.bans.keep.push([to.x, to.z, hx.min(hz) + 0.4]);
        }
    }

    // собрать расстановку заново: номера предметов меняются
    let mut lists: Vec<(Kind, Vec<Place>)> = kinds.into_iter().map(|k| (k, Vec::new())).collect();
    let mut order: Vec<Vec<usize>> = vec![Vec::new(); lists.len()];
    for (n, o) in obs.iter().enumerate().filter(|o| !o.1.gone) {
        order[o.kind].push(n);
        lists[o.kind].1.push(o.place);
    }
    let mut now: HashMap<u32, u32> = HashMap::new();
    for n in order.into_iter().flatten() {
        let i = now.len() as u32;
        now.insert(n as u32, i);
        if let Some(item) = obs[n].item {
            laid.from.insert(i, item);
        }
    }
    lists.retain(|l| !l.1.is_empty());
    w.layout = Layout::pack(lists);
    for t in &mut goods.all {
        t.own = t.own.and_then(|o| now.get(&o).copied());
    }
    goods.fresh.clear();
    goods.write(&mut w.about);
    if let Some(c) = &e.cars {
        w.about["cars"] = json!(c);
    }
    if let Some(h) = &e.herds {
        w.about["fauna"]["herds"] = json!(h);
    }
    laid.goods = goods;
    laid
}
