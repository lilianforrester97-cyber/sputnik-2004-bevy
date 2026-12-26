//! Готовые модели из `assets/models`: что есть, коробки и треугольники по требованию. Новых вариантов игра на ходу не строит.
use crate::edits::Look;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Deserialize, Clone, Debug)]
pub struct Model {
    pub file: String,
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// house, prop, plant, stone, land, animal
    #[serde(default)]
    pub kind: String,
    pub seed: u32,
    #[serde(default)]
    pub over: Value,
    pub cls: String,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub radius: f64,
}

/// Коробка модели в её собственных метрах.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// Имена того, чем отличаются варианты: из описаний моделей браузерной игры.
const LABELS: [(&str, &str); 28] = [
    ("a", "Верхняя доска"),
    ("boards", "Досок"),
    ("broken", "Разбито стёкол"),
    ("cargo", "Груз"),
    ("cloth", "Навес"),
    ("color", "Цвет"),
    ("count", "Стоек"),
    ("dir", "Куда"),
    ("dome", "Главки"),
    ("eye", "Отражатель"),
    ("eyes", "Катафоты"),
    ("fire", "Костёр"),
    ("floors", "Корпусов"),
    ("goods", "Товар"),
    ("height", "Высота"),
    ("km", "Километр"),
    ("last", "Последний столб"),
    ("length", "Длина секции"),
    ("light", "Свет в окнах"),
    ("oars", "Вёсла"),
    ("paint", "Краска"),
    ("reach", "Вынос"),
    ("seat", "Сиденье"),
    ("state", "Состояние"),
    ("style", "Вид"),
    ("text", "Надпись"),
    ("trafo", "Трансформатор"),
    ("veranda", "Веранда"),
];
pub fn label(key: &str) -> &str {
    LABELS.iter().find(|l| l.0 == key).map_or(key, |l| l.1)
}

type Triangle = [[f32; 3]; 3];

#[derive(Default)]
struct Shape {
    /// Коробки ближней и грубой ступени.
    boxes: OnceLock<Option<[Bounds; 2]>>,
    faces: OnceLock<Vec<Triangle>>,
}

pub struct Models {
    dir: PathBuf,
    pub all: Vec<Model>,
    by: HashMap<String, Vec<usize>>,
    files: HashMap<String, usize>,
    shapes: Vec<Shape>,
}

impl Models {
    pub fn load(assets: &Path) -> io::Result<Models> {
        let dir = assets.join("models");
        let all: Vec<Model> = serde_json::from_slice(&fs::read(dir.join("index.json"))?)?;
        let mut by: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, m) in all.iter().enumerate().filter(|(_, m)| m.cls != "animal") {
            by.entry(m.id.clone()).or_default().push(i);
        }
        let files = all.iter().enumerate().map(|(i, m)| (m.file.clone(), i)).collect();
        let shapes = all.iter().map(|_| Shape::default()).collect();
        Ok(Models { dir, all, by, files, shapes })
    }
    /// Готовые варианты модели.
    pub fn of(&self, id: &str) -> impl Iterator<Item = &Model> + Clone {
        self.by.get(id).into_iter().flatten().map(|i| &self.all[*i])
    }
    pub fn by_file(&self, file: &str) -> Option<&Model> {
        self.files.get(file).map(|i| &self.all[*i])
    }
    pub fn find(&self, id: &str, look: &Look) -> Option<&Model> {
        self.of(id).find(|m| look_of(m) == *look)
    }
    /// Нужный вариант, а если его не выгружали, самый похожий: тот же вид с другим зерном, потом любой.
    pub fn closest(&self, id: &str, look: &Look, cls: &str) -> Option<&Model> {
        self.of(id).max_by_key(|m| {
            let l = look_of(m);
            // при равенстве побеждает последний, поэтому зерно ещё и по близости
            (l == *look, m.cls == cls, l.over == look.over, std::cmp::Reverse(l.seed.abs_diff(look.seed)))
        })
    }
    /// Класс модели: им она стоит на карте.
    pub fn class(&self, id: &str) -> &str {
        self.of(id).next().map_or("prop", |m| &m.cls)
    }
    /// Следующий готовый вариант: того же вида, а если он один, то любой.
    pub fn next(&self, id: &str, look: &Look, cls: &str) -> Option<Look> {
        let all: Vec<Look> = self.of(id).filter(|m| m.cls == cls).map(look_of).collect();
        let same: Vec<&Look> = all.iter().filter(|l| l.over == look.over).collect();
        let list = if same.len() > 1 { same } else { all.iter().collect() };
        let i = list.iter().position(|l| *l == look).map_or(0, |i| i + 1) % list.len().max(1);
        list.get(i).filter(|l| **l != look).map(|l| (*l).clone())
    }
    /// Чем отличаются готовые варианты: ключ и его значения. Пусто, если вид один.
    pub fn choices(&self, id: &str, cls: &str) -> Vec<(String, Vec<Value>)> {
        let all: Vec<&Model> = self.of(id).filter(|m| m.cls == cls).collect();
        let mut keys: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
        for (k, _) in all.iter().filter_map(|m| m.over.as_object()).flatten() {
            keys.entry(k).or_default();
        }
        for (k, l) in &mut keys {
            for m in &all {
                // Null: у этого варианта ключа нет, он обычный
                let v = m.over.get(*k).cloned().unwrap_or(Value::Null);
                if !l.contains(&v) {
                    l.push(v);
                }
            }
            l.sort_by(|a, b| a.as_f64().unwrap_or(-1.0).total_cmp(&b.as_f64().unwrap_or(-1.0)).then_with(|| a.to_string().cmp(&b.to_string())));
        }
        keys.into_iter().filter(|k| k.1.len() > 1).map(|(k, l)| (k.into(), l)).collect()
    }
    /// Вариант, у которого `key` равен `v`, а остальное как можно ближе к прежнему.
    pub fn choose(&self, id: &str, look: &Look, cls: &str, key: &str, v: &Value) -> Option<Look> {
        let same = |m: &Model| look.over.as_object().into_iter().flatten().filter(|(k, v)| *k != key && m.over.get(*k) == Some(*v)).count();
        self.of(id).filter(|m| m.cls == cls && m.over.get(key).unwrap_or(&Value::Null) == v).max_by_key(|m| (same(m), std::cmp::Reverse(m.seed.abs_diff(look.seed)))).map(look_of)
    }

    fn shape(&self, m: &Model) -> Option<&Shape> {
        Some(&self.shapes[*self.files.get(&m.file)?])
    }
    fn boxes(&self, m: &Model) -> Option<[Bounds; 2]> {
        *self.shape(m)?.boxes.get_or_init(|| Head::open(&self.dir.join(&m.file)).and_then(|(h, _)| Some([h.bounds(0)?, h.bounds(h.meshes.len() - 1)?])))
    }
    /// Коробка ближней ступени: по ней выбирают мышью.
    pub fn near(&self, m: &Model) -> Option<Bounds> {
        self.boxes(m).map(|b| b[0])
    }
    /// Коробка грубой ступени: по ней привязываются столкновения, как в игре.
    pub fn low(&self, m: &Model) -> Option<Bounds> {
        self.boxes(m).map(|b| b[1])
    }
    /// Треугольники ближней ступени вместе с картинками на вывесках.
    pub fn faces(&self, m: &Model) -> &[Triangle] {
        let Some(s) = self.shape(m) else { return &[] };
        s.faces.get_or_init(|| Head::open(&self.dir.join(&m.file)).and_then(|(h, bin)| h.faces(&fs::read(self.dir.join(&m.file)).ok()?, bin)).unwrap_or_default())
    }
}

pub fn look_of(m: &Model) -> Look {
    Look::new(m.seed, &m.over)
}

/* ---------- заголовок GLB: только то, что нужно для коробок и граней ---------- */

#[derive(Deserialize)]
struct Head {
    meshes: Vec<Mesh>,
    accessors: Vec<Accessor>,
    #[serde(rename = "bufferViews")]
    views: Vec<View>,
}
#[derive(Deserialize)]
struct Mesh {
    primitives: Vec<Primitive>,
}
#[derive(Deserialize)]
struct Primitive {
    attributes: HashMap<String, usize>,
    indices: Option<usize>,
}
#[derive(Deserialize)]
struct Accessor {
    #[serde(rename = "bufferView")]
    view: usize,
    #[serde(rename = "componentType")]
    kind: u32,
    min: Option<Vec<f64>>,
    max: Option<Vec<f64>>,
}
#[derive(Deserialize)]
struct View {
    #[serde(rename = "byteOffset", default)]
    at: usize,
    #[serde(rename = "byteLength")]
    len: usize,
}

impl Head {
    /// Заголовок и место, откуда идут данные. Сам файл целиком не читается.
    fn open(path: &Path) -> Option<(Head, usize)> {
        let mut f = File::open(path).ok()?;
        let mut b = [0; 20];
        f.read_exact(&mut b).ok()?;
        let n = u32::from_le_bytes(b[12..16].try_into().ok()?);
        let mut json = Vec::new();
        f.take(n as u64).read_to_end(&mut json).ok()?;
        (&b[..4] == b"glTF").then(|| serde_json::from_slice(&json).ok()).flatten().map(|h| (h, 28 + n as usize))
    }
    fn bounds(&self, mesh: usize) -> Option<Bounds> {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &self.meshes.get(mesh)?.primitives {
            let a = &self.accessors[*p.attributes.get("POSITION")?];
            for i in 0..3 {
                lo[i] = lo[i].min(*a.min.as_ref()?.get(i)?);
                hi[i] = hi[i].max(*a.max.as_ref()?.get(i)?);
            }
        }
        lo[0].is_finite().then_some(Bounds { lo, hi })
    }
    fn faces(&self, file: &[u8], bin: usize) -> Option<Vec<Triangle>> {
        let bytes = |a: usize| {
            let v = &self.views[self.accessors[a].view];
            file.get(bin + v.at..bin + v.at + v.len)
        };
        let mut out = Vec::new();
        for p in &self.meshes.first()?.primitives {
            let points: Vec<[f32; 3]> = bytes(*p.attributes.get("POSITION")?)?.as_chunks::<12>().0.iter().map(|b| std::array::from_fn(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))).collect();
            let index: Vec<usize> = match p.indices {
                None => (0..points.len()).collect(),
                Some(i) if self.accessors[i].kind == 5123 => bytes(i)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) as usize).collect(),
                Some(i) => bytes(i)?.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b) as usize).collect(),
            };
            out.extend(index.as_chunks::<3>().0.iter().filter_map(|t| Some([*points.get(t[0])?, *points.get(t[1])?, *points.get(t[2])?])));
        }
        Some(out)
    }
}
