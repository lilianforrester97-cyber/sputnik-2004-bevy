//! Как выглядят машины: кузов, стёкла, колёса на подвеске, крен, лампы, дворники. Собираются из GLB и паспорта, как CarView из car.js.
//! Сетки одной модели общие у всех её копий, краска, лампы и грязь лежат в буфере по номеру машины.
use crate::{
    Baked, Mode,
    camera::{Eye, Shoot},
    drive::{Blend, Controls, Player},
    glb::{self, Glb},
    light::{Lamps, Skies, Written, car_lights},
    look::{CarLook, Looks, SignLook},
    props::parallel,
};
use bevy::{
    asset::{AssetHandleProvider, RenderAssetUsages},
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, NoCpuCulling, VisibilityRange},
    },
    light::NotShadowCaster,
    mesh::{MeshTag, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat},
    prelude::*,
    render::storage::ShaderBuffer,
};
use serde::Deserialize;
use serde_json::Value;
use sputnik_core::{
    fleet::{ORDER, Ride},
    kit::{clamp, smooth},
    map::Surface,
    sky::Env,
    vec::{Quat as Q, V3, v3},
    vehicle::Passport,
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
};

/// Нормаль и блеск.
pub const NORMAL: MeshVertexAttribute = MeshVertexAttribute::new("SputnikCarNormal", 770_204_020, VertexFormat::Snorm8x4);
/// Половина линейного цвета (тон бывает больше единицы); вид / 16, у стекла прозрачность.
pub const PAINT: MeshVertexAttribute = MeshVertexAttribute::new("SputnikCarPaint", 770_204_021, VertexFormat::Unorm16x4);

pub struct CarPlugin;
impl Plugin for CarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Soiling>().add_systems(Update, soil.before(shine));
        app.init_resource::<Panel>()
            .init_resource::<Own>()
            .add_systems(Startup, build)
            .add_systems(Update, signals.before(Blend))
            .add_systems(Update, (dress, follow).chain().after(Blend).before(Shoot))
            .add_systems(Update, (shine, send).chain().after(Shoot).before(Written));
    }
}

/// То, что нужно только для вида: физике эти поля не важны.
#[derive(Deserialize)]
struct Views {
    vehicles: HashMap<String, View>,
}
#[derive(Deserialize, Clone)]
struct View {
    paint: Option<u32>,
    #[serde(default)]
    extra: Vec<String>,
    model: Model,
}
#[derive(Deserialize, Clone)]
struct Model {
    #[serde(default)]
    wipe: HashMap<String, Moving>,
    #[serde(default)]
    steer: HashMap<String, Moving>,
    options: Vec<Choice>,
    /// Название и цвет с завода.
    paint: (String, u32),
    /// Номера: вперёд, вверх, куда смотрит, вбок, квадратный ли.
    #[serde(default)]
    plates: Option<Vec<Vec<f32>>>,
}
#[derive(Deserialize, Clone)]
struct Moving {
    pivot: [f32; 3],
    axis: [f32; 3],
    #[serde(default)]
    sweep: f32,
}
#[derive(Deserialize, Clone)]
struct Choice {
    def: usize,
    list: Vec<(String, Vec<String>)>,
}

/* ---------- сетки ---------- */

/// Одна сетка из многих деталей; одинаковые вершины склеиваются.
#[derive(Default)]
struct Pack {
    pos: Vec<[f32; 3]>,
    nor: Vec<[i8; 4]>,
    col: Vec<[u16; 4]>,
    idx: Vec<u32>,
    seen: HashMap<([u32; 3], [i8; 4], [u16; 4]), u32>,
}

/// Блеск, вид и прозрачность детали из её материала в GLB.
struct Skin {
    color: [f32; 4],
    gloss: f32,
    kind: usize,
    glass: bool,
}

const KINDS: [&str; 9] = ["plain", "paint", "head", "bulb", "fog", "red", "amberL", "amberR", "reverse"];

impl Skin {
    fn of(m: &Value) -> Skin {
        let x = &m["extras"];
        let kind = x["kind"].as_str().unwrap_or("plain");
        let c = &m["pbrMetallicRoughness"]["baseColorFactor"];
        Skin { color: std::array::from_fn(|i| c[i].as_f64().unwrap_or(1.0) as f32), gloss: x["gloss"].as_f64().unwrap_or(0.0) as f32, kind: KINDS.iter().position(|k| *k == kind).unwrap_or(0), glass: kind == "glass" }
    }
}

impl Pack {
    fn vertex(&mut self, pos: [f32; 3], n: [f32; 3], tone: f32, s: &Skin) {
        let sn = |v: f32| (v * 127.0).round() as i8;
        let un = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
        let nor = [sn(n[0]), sn(n[1]), sn(n[2]), sn(s.gloss)];
        let k = tone * 0.5;
        let col = [un(s.color[0] * k), un(s.color[1] * k), un(s.color[2] * k), un(if s.glass { s.color[3] } else { s.kind as f32 / 16.0 })];
        let next = self.pos.len() as u32;
        let id = *self.seen.entry((pos.map(f32::to_bits), nor, col)).or_insert(next);
        if id == next {
            self.pos.push(pos);
            self.nor.push(nor);
            self.col.push(col);
        }
        self.idx.push(id);
    }
    /// at: сдвиг детали; flip: колёса левой стороны отражены, обход граней тоже; only: какие треугольники брать.
    fn part(&mut self, file: &Glb, q: &glb::Primitive, s: &Skin, at: Vec3, flip: bool, only: impl Fn(&[[f32; 3]; 3]) -> bool) {
        let (Some(p), Some(n)) = (file.floats::<3>(q, "POSITION"), file.floats::<3>(q, "NORMAL")) else { return };
        let tone = file.floats::<4>(q, "COLOR_0");
        let index = file.indices(q).unwrap_or_else(|| (0..p.len() as u32).collect());
        let z = if flip { -1.0 } else { 1.0 };
        for t in index.chunks_exact(3) {
            let t = if flip { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] }.map(|i| i as usize);
            if only(&t.map(|i| p[i])) {
                for i in t {
                    self.vertex([p[i][0] + at.x, p[i][1] + at.y, p[i][2] * z + at.z], [n[i][0], n[i][1], n[i][2] * z], tone.as_ref().map_or(1.0, |t| t[i][0]), s);
                }
            }
        }
    }
    /// Брусок: из таких сделан фаркоп.
    fn block(&mut self, lo: Vec3, hi: Vec3, color: u32, gloss: f32) {
        let s = Skin { color: linear(color), gloss, kind: 0, glass: false };
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let (mut n, mut u, mut v) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
                n[axis] = side;
                u[(axis + 1) % 3] = 1.0;
                v[(axis + 2) % 3] = side;
                let at = |a: f32, b: f32| {
                    let k = (n + u * a + v * b) * 0.5 + 0.5;
                    (lo + (hi - lo) * k).to_array()
                };
                for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    self.vertex(at(a, b), n.to_array(), 1.0, &s);
                }
            }
        }
    }
    fn piece(self, out: &mut Out) -> Option<Piece> {
        if self.idx.is_empty() {
            return None;
        }
        let (n, aabb) = (self.pos.len(), glb::bounds(&self.pos, 0.02));
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        m.insert_attribute(NORMAL, VertexAttributeValues::Snorm8x4(self.nor));
        m.insert_attribute(PAINT, VertexAttributeValues::Unorm16x4(self.col));
        m.insert_indices(glb::short(self.idx, n));
        let mesh: Handle<Mesh> = out.mint.reserve_handle().typed();
        out.done.push((mesh.clone(), m));
        Some(Piece { mesh, aabb })
    }
}

/// Готовые сетки одного потока: номера раздаются сразу, сами сетки уходят в хранилище потом.
struct Out {
    mint: AssetHandleProvider,
    done: Vec<(Handle<Mesh>, Mesh)>,
}

#[derive(Clone)]
struct Piece {
    mesh: Handle<Mesh>,
    aabb: Aabb,
}
/// Непрозрачное и стекло.
type Pair = [Option<Piece>; 2];

/// Дворник или вилка мотоцикла: вертится вокруг своей оси.
struct Swing {
    at: Vec3,
    axis: Vec3,
    /// Размах дворника, у вилки ноль.
    sweep: f32,
    fork: bool,
    look: Pair,
}
struct Wheel {
    name: String,
    at: Vec3,
    front: bool,
    /// Колесо стоит в вилке и поворачивается вместе с ней.
    fork: bool,
    look: Pair,
}

/// Одна модель в одной комплектации.
pub struct Shape {
    pub pass: Arc<Passport>,
    body: Pair,
    /// Вся машина одной сеткой: для стоящих.
    still: Pair,
    /// Опорное колёсико прицепа.
    jockey: Option<Piece>,
    wheels: Vec<Wheel>,
    swings: Vec<Swing>,
    /// Фара и стоп-сигнал правой стороны в осях модели.
    head: V3,
    tail: V3,
    paint: u32,
}

fn wheel_of(w: &[Value]) -> &str {
    w.get(4).and_then(Value::as_str).unwrap_or("wheel")
}

pub fn linear(c: u32) -> [f32; 4] {
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8).to_linear().to_f32_array()
}

/// Треугольник опорного колёсика прицепа.
fn jockey(t: &[[f32; 3]; 3]) -> bool {
    t.iter().all(|p| (1.3..=1.6).contains(&p[0]) && p[1] <= 0.43 && p[2].abs() <= 0.11)
}

fn shape(file: &Glb, look: &View, pass: &Arc<Passport>, opt: usize, out: &mut Out) -> Shape {
    let (p, m) = (&**pass, &look.model);
    let skins: Vec<Skin> = file.materials().iter().map(Skin::of).collect();
    let point = |v: [f32; 3]| Vec3::new(v[0], v[2], -v[1]);
    let optional: HashSet<&str> = m.options.iter().flat_map(|o| &o.list).flat_map(|l| &l.1).map(String::as_str).chain(["rack"]).collect();
    let chosen: HashSet<&str> = m.options.iter().flat_map(|o| &o.list.get(opt).unwrap_or(&o.list[o.def]).1).chain(&look.extra).map(String::as_str).collect();
    let round: HashSet<&str> = p.model.wheels.values().map(|w| wheel_of(w)).collect();
    let swing = |n: &str| m.wipe.get(n).or(m.steer.get(n));
    // колёса: (имя, место, отражено, группа, в вилке)
    let mut places: Vec<(&String, Vec3, bool, &str, bool)> = p
        .model
        .wheels
        .iter()
        .filter_map(|(name, w)| {
            let num = |i: usize| w.get(i).and_then(Value::as_f64).map(|v| v as f32);
            let r = num(3).filter(|r| *r != 0.0).unwrap_or(p.model.rt as f32);
            Some((name, Vec3::new(num(0)?, r, -num(1)?), num(2)? < 0.0, wheel_of(w), w.get(5).is_some_and(|v| v.is_string())))
        })
        .collect();
    places.sort_by(|a, b| a.0.cmp(b.0));

    let (mut still, mut body, mut leg) = ([Pack::default(), Pack::default()], [Pack::default(), Pack::default()], Pack::default());
    let (mut swings, mut wheels) = (Vec::new(), Vec::new());
    for g in file.meshes().iter().filter(|g| !optional.contains(&*g.name) || chosen.contains(&*g.name)) {
        let parts = || g.primitives.iter().filter_map(|q| Some((q, skins.get(q.material?)?)));
        if round.contains(&*g.name) {
            for (q, s) in parts() {
                for (_, at, flip, ..) in places.iter().filter(|w| w.3 == g.name) {
                    still[usize::from(s.glass)].part(file, q, s, *at, *flip, |_| true);
                }
            }
            continue;
        }
        let turn = swing(&g.name);
        let at = turn.map_or(Vec3::ZERO, |w| point(w.pivot));
        let mut own = [Pack::default(), Pack::default()];
        for (q, s) in parts() {
            still[usize::from(s.glass)].part(file, q, s, at, false, |_| true);
            if turn.is_some() {
                own[usize::from(s.glass)].part(file, q, s, Vec3::ZERO, false, |_| true);
            } else if p.trailer && g.name == "body" {
                body[0].part(file, q, s, Vec3::ZERO, false, |t| !jockey(t));
                leg.part(file, q, s, Vec3::ZERO, false, jockey);
            } else {
                body[usize::from(s.glass)].part(file, q, s, Vec3::ZERO, false, |_| true);
            }
        }
        if let Some(w) = turn {
            swings.push(Swing { at, axis: point(w.axis).normalize_or(Vec3::Y), sweep: w.sweep.to_radians(), fork: m.steer.contains_key(&g.name), look: own.map(|o| o.piece(out)) });
        }
    }
    // фаркоп
    if let Some([x, y]) = p.hitch.map(|h| h.map(|v| v as f32)) {
        for b in [&mut still[0], &mut body[0]] {
            b.block(Vec3::new(x - 0.01, y - 0.055, -0.025), Vec3::new(x + 0.42, y - 0.015, 0.025), 0x29292b, 0.12);
            b.block(Vec3::new(x - 0.024, y - 0.015, -0.024), Vec3::new(x + 0.024, y + 0.028, 0.024), 0xb4b6b7, 0.45);
        }
    }
    // у одинаковых колёс сетка одна, у отражённых своя
    let mut made: HashMap<(&str, bool), Pair> = HashMap::new();
    for (name, at, flip, group, fork) in &places {
        let look = made
            .entry((*group, *flip))
            .or_insert_with(|| {
                let mut own = [Pack::default(), Pack::default()];
                for g in file.meshes().iter().filter(|g| g.name == *group) {
                    for q in &g.primitives {
                        if let Some(s) = q.material.and_then(|i| skins.get(i)) {
                            own[usize::from(s.glass)].part(file, q, s, Vec3::ZERO, *flip, |_| true);
                        }
                    }
                }
                own.map(|o| o.piece(out))
            })
            .clone();
        let pivot = swings.iter().find(|s| s.fork && *fork).map_or(Vec3::ZERO, |s| s.at);
        wheels.push(Wheel { name: (*name).clone(), at: *at - pivot, front: name.starts_with('F') && !fork, fork: *fork, look });
    }
    // откуда светят лампы: середина правой половины фары и красного стекла
    let middle = |kind: usize, or: V3| {
        let mut l: Vec<Vec3> = Vec::new();
        for g in file.meshes().iter().filter(|g| !optional.contains(&*g.name) || chosen.contains(&*g.name)) {
            let at = swing(&g.name).map_or(Vec3::ZERO, |w| point(w.pivot));
            for q in g.primitives.iter().filter(|q| q.material.is_some_and(|i| skins[i].kind == kind)) {
                l.extend(file.floats::<3>(q, "POSITION").unwrap_or_default().into_iter().map(|v| Vec3::from_array(v) + at).filter(|v| v.z >= -0.02));
            }
        }
        if l.is_empty() {
            return or;
        }
        let k = 1.0 / l.len() as f64;
        l.iter().fold(V3::ZERO, |a, v| a + v3(v.x as f64, v.y as f64, v.z as f64) * k)
    };
    let head = middle(2, v3(p.mid + p.length / 2.0, 0.7, p.width * 0.3));
    let tail = middle(5, v3(p.mid - p.length / 2.0, 0.7, p.width * 0.33));
    Shape { pass: pass.clone(), body: body.map(|b| b.piece(out)), still: still.map(|b| b.piece(out)), jockey: leg.piece(out), wheels, swings, head, tail, paint: look.paint.unwrap_or(m.paint.1) }
}

/* ---------- гараж: все модели и буфер машин ---------- */

/// Строка машины в буфере шейдера: краска, семь ламп, грязь, плоскость под колёсами.
type Row = [[f32; 4]; 10];

/// Сетки всех машин и общий буфер: номер 0 у игрока, дальше все остальные.
#[derive(Resource)]
pub struct Garage {
    /// По номеру комплектации.
    shapes: HashMap<String, (usize, Vec<Arc<Shape>>)>,
    solid: Handle<CarLook>,
    glass: Handle<CarLook>,
    cars: Handle<ShaderBuffer>,
    rows: Vec<Row>,
    free: Vec<u32>,
    plates: HashMap<String, Vec<Plate>>,
}

/// Номерной знак: где стоит, сетка и картинка.
type Plate = (Transform, Handle<Mesh>, Handle<SignLook>);

/// Что горит у машины. Поворотники уже с миганием.
#[derive(Clone, Copy, Default)]
pub struct Lights {
    /// 0 выключены, 1 ближний, 2 дальний
    pub on: u8,
    pub brake: bool,
    pub left: bool,
    pub right: bool,
    pub reverse: bool,
}

impl Garage {
    pub fn shape(&self, id: &str, opt: Option<usize>) -> Option<&Arc<Shape>> {
        let (def, list) = self.shapes.get(id)?;
        list.get(opt.unwrap_or(*def)).or(list.first())
    }
    fn take(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            self.rows.push(Row::default());
            self.rows.len() as u32 - 1
        })
    }
    /// Номер снова свободен. Нулевой всегда за игроком.
    pub fn give(&mut self, slot: u32) {
        if slot != 0 {
            self.free.push(slot);
        }
    }
    /// dirt: пыль, грязь, капли, своя ли. up и ground: плоскость, от которой считается высота грязи.
    pub fn paint(&mut self, slot: u32, color: u32, l: Lights, dirt: [f32; 4], up: V3, ground: V3) {
        let c = |r: f32, g: f32, b: f32, k: f32| [r * k, g * k, b * k, 0.0];
        let yes = |b: bool, k: f32| if b { k } else { 0.0 };
        let on = l.on > 0;
        self.rows[slot as usize] = [
            linear(color),
            c(1.0, 0.86, 0.62, yes(on, 1.5 + l.on as f32 * 0.6)),
            c(1.0, 0.9, 0.7, yes(on, 3.0)),
            c(1.0, 0.86, 0.6, yes(l.on == 2, 1.6)),
            c(1.0, 0.05, 0.03, if l.brake { 2.4 } else { yes(on, 0.62) }),
            c(1.0, 0.42, 0.04, yes(l.left, 2.2)),
            c(1.0, 0.42, 0.04, yes(l.right, 2.2)),
            c(1.0, 0.95, 0.85, yes(l.reverse, 1.3)),
            dirt,
            [up.x as f32, up.y as f32, up.z as f32, up.dot(ground) as f32],
        ];
    }

    /// Стоящую машину переставили: плоскость грязи едет вместе с ней.
    pub fn moved(&mut self, slot: u32, up: V3, ground: V3) {
        self.rows[slot as usize][9] = [up.x as f32, up.y as f32, up.z as f32, up.dot(ground) as f32];
    }

    /// far: докуда видно. У своей машины границы нет, она всегда перед камерой.
    fn draw(&self, commands: &mut Commands, to: Entity, slot: u32, look: &Pair, far: Option<[f32; 2]>) {
        for (i, piece) in look.iter().enumerate() {
            if let Some(q) = piece {
                let mut e = commands.spawn((Mesh3d(q.mesh.clone()), MeshMaterial3d(if i == 0 { self.solid.clone() } else { self.glass.clone() }), MeshTag::new(slot), Transform::default(), q.aabb, NoAutoAabb, ChildOf(to)));
                if i == 1 {
                    e.insert(NotShadowCaster);
                }
                if let Some(f) = far {
                    e.insert((VisibilityRange::abrupt(0.0, f[i]), NoCpuCulling));
                }
            }
        }
    }

    fn plate(&self, commands: &mut Commands, to: Entity, id: &str, far: bool) {
        for (at, mesh, look) in self.plates.get(id).into_iter().flatten() {
            let mut e = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(look.clone()), *at, NotShadowCaster, ChildOf(to)));
            if far {
                e.insert((VisibilityRange::abrupt(0.0, WIPERS), NoCpuCulling));
            }
        }
    }

    /// Машина с подвижными частями. far: метров, до которых её видно; без границы это машина игрока.
    pub fn machine(&mut self, commands: &mut Commands, id: &str, opt: Option<usize>, color: Option<u32>, far: Option<f32>, at: Transform) -> Option<Machine> {
        let shape = self.shape(id, opt)?.clone();
        let slot = if far.is_some() { self.take() } else { 0 };
        let p = &shape.pass;
        // стёкла и дворники вдали меньше точки
        let (range, small) = (far.map(|f| [f, GLASS]), far.map(|_| [WIPERS, WIPERS]));
        let root = commands.spawn((Name::new(p.id.clone()), at, Visibility::default())).id();
        let tilt = commands.spawn((Transform::from_xyz(-p.ox as f32, 0.0, -p.oz as f32), Visibility::default(), ChildOf(root))).id();
        let body = commands.spawn((Transform::default(), Visibility::default(), ChildOf(tilt))).id();
        self.draw(commands, body, slot, &shape.body, range);
        self.plate(commands, body, id, far.is_some());
        let jockey = shape.jockey.clone().map(|j| {
            let e = commands.spawn((Transform::default(), Visibility::default(), ChildOf(body))).id();
            self.draw(commands, e, slot, &[Some(j), None], range);
            e
        });
        let swings: Vec<Entity> = shape
            .swings
            .iter()
            .map(|s| {
                let e = commands.spawn((Transform::from_translation(s.at), Visibility::default(), ChildOf(body))).id();
                self.draw(commands, e, slot, &s.look, if s.fork { range } else { small });
                e
            })
            .collect();
        let fork = shape.swings.iter().position(|s| s.fork).map(|i| swings[i]);
        let wheels = shape
            .wheels
            .iter()
            .map(|w| {
                let strut = commands.spawn((Transform::from_translation(w.at), Visibility::default(), ChildOf(fork.filter(|_| w.fork).unwrap_or(tilt)))).id();
                let spin = commands.spawn((Transform::default(), Visibility::default(), ChildOf(strut))).id();
                self.draw(commands, spin, slot, &w.look, range);
                (strut, spin)
            })
            .collect();
        let color = color.unwrap_or(shape.paint);
        Some(Machine { shape, slot, color, root, tilt, body, jockey, down: true, wheels, swings, wipers: Wipers::default() })
    }

    /// Стоящая машина: одна сетка и стекло к ней. p: точка на земле под серединой.
    #[allow(clippy::too_many_arguments)]
    pub fn still(&mut self, commands: &mut Commands, id: &str, opt: Option<usize>, color: Option<u32>, far: f32, p: V3, q: Q, dirt: [f64; 2]) -> Option<(u32, Entity)> {
        let shape = self.shape(id, opt)?.clone();
        let slot = self.take();
        let at = p + q.rot(v3(-shape.pass.ox, 0.0, -shape.pass.oz));
        let root = commands.spawn((Name::new(format!("стоит {id}")), Transform { translation: at.f32().into(), rotation: Quat::from_array(q.f32()), scale: Vec3::ONE }, Visibility::default())).id();
        self.draw(commands, root, slot, &shape.still, Some([far, GLASS]));
        self.plate(commands, root, id, true);
        self.paint(slot, color.unwrap_or(shape.paint), Lights::default(), [dirt[0] as f32, dirt[1] as f32, 0.0, 0.0], q.rot(V3::Y), p);
        Some((slot, root))
    }
}
/// Стёкла чужих машин видны до 150 м, дворники до 75.
const GLASS: f32 = 150.0;
const WIPERS: f32 = 75.0;

#[allow(clippy::too_many_arguments)]
fn build(mut commands: Commands, world: Res<Baked>, land: Res<crate::drive::Land>, looks: Res<Looks>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<CarLook>>, mut signs: ResMut<Assets<SignLook>>, mut images: ResMut<Assets<Image>>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let start = std::time::Instant::now();
    let all: Views = serde_json::from_slice(&std::fs::read(world.assets.join("vehicles/passports.json")).expect("нет passports.json")).expect("passports.json испорчен");
    let mint = meshes.get_handle_provider();
    let ready = parallel(&ORDER, |id| {
        let mut out = Out { mint: mint.clone(), done: Vec::new() };
        let list = match open(&world.assets, id) {
            Some(file) => {
                let look = &all.vehicles[*id];
                let options = look.model.options.first();
                let shapes = (0..options.map_or(1, |o| o.list.len())).map(|opt| Arc::new(shape(&file, look, &land.cars[*id], opt, &mut out))).collect();
                (options.map_or(0, |o| o.def), shapes)
            }
            None => (0, Vec::new()),
        };
        (list, out.done)
    });
    let (mut shapes, mut count) = (HashMap::new(), 0);
    for (id, (list, done)) in ORDER.iter().zip(ready) {
        count += done.len();
        for (h, m) in done {
            // номер только что выдан этим же хранилищем
            let _ = meshes.insert(&h, m);
        }
        shapes.insert(id.to_string(), list);
    }
    // номера: одна табличка на вид, картинка у каждой машины своя
    let [long, square] = [[0.52, 0.112], [0.245, 0.185]].map(|[w, h]| meshes.add(Rectangle::new(w, h)));
    let mut plates: HashMap<String, Vec<Plate>> = HashMap::new();
    for (id, v) in &all.vehicles {
        let mut looked: HashMap<bool, Handle<SignLook>> = HashMap::new();
        for q in v.model.plates.iter().flatten().filter(|q| q.len() >= 3) {
            let sq = q.get(4).is_some_and(|v| *v > 0.0);
            let look = looked.entry(sq).or_insert_with(|| {
                let file = world.assets.join(format!("textures/plates/{id}{}.png", if sq { "-sq" } else { "" }));
                signs.add(SignLook { world: looks.world.clone(), picture: images.add(crate::look::load(&file, true, false, 8)), tint: Vec4::new(1.0, 1.0, 1.0, 0.1) })
            });
            let at = Transform::from_xyz(q[0] + q[2] * 0.0006, q[1], -q.get(3).copied().unwrap_or(0.0)).with_rotation(Quat::from_rotation_y(q[2] * std::f32::consts::FRAC_PI_2));
            plates.entry(id.clone()).or_default().push((at, if sq { square.clone() } else { long.clone() }, look.clone()));
        }
    }
    let cars = buffers.add(ShaderBuffer::from(vec![[0.0f32; 4]; 10]));
    let [solid, glass] = [false, true].map(|glass| mats.add(CarLook { world: looks.world.clone(), cars: cars.clone(), glass }));
    info!("машин {}, сеток {count}, за {:.2} с", ORDER.len(), start.elapsed().as_secs_f32());
    commands.insert_resource(Garage { shapes, solid, glass, cars, rows: vec![Row::default()], free: Vec::new(), plates });
}

fn open(assets: &Path, id: &str) -> Option<Glb> {
    Glb::open(&assets.join(format!("vehicles/{id}.glb"))).inspect_err(|e| error!("нет модели машины: {e}")).ok()
}

/* ---------- машина на экране ---------- */

/// Ход дворников.
#[derive(Default)]
struct Wipers {
    wa: f32,
    /// 0..1
    wt: f32,
}
impl Wipers {
    /// mode: 0 выключены и доезжают до края, 1 медленно, 2 быстро
    fn run(&mut self, mode: u8, dt: f32) {
        self.wa = if mode > 0 || self.wt > 0.02 { self.wa + dt * if mode == 2 { 7.39 } else { 4.65 } } else { 0.0 };
        self.wt = 0.5 - 0.5 * self.wa.cos();
        if mode == 0 && self.wt < 0.05 {
            self.wa = 0.0;
        }
    }
}

/// Машина с подвижными частями: где её части и какой у неё номер в буфере.
pub struct Machine {
    pub shape: Arc<Shape>,
    pub slot: u32,
    pub color: u32,
    root: Entity,
    tilt: Entity,
    body: Entity,
    jockey: Option<Entity>,
    /// Колёсико опущено.
    down: bool,
    /// (подвеска и поворот руля, качение)
    wheels: Vec<(Entity, Entity)>,
    swings: Vec<Entity>,
    wipers: Wipers,
}

/// Как машина стоит в этом кадре. p: точка на земле под центром масс.
pub struct Stance {
    pub p: V3,
    pub q: Q,
    pub steer: f64,
    /// Наклон мотоцикла в повороте.
    pub lean: f64,
    /// Крен и клевок кузова над колёсами.
    pub roll: f64,
    pub pitch: f64,
}

impl Machine {
    /// wheel: ход подвески и угол качения колеса по имени.
    pub fn place<F: bevy::ecs::query::QueryFilter>(&self, s: &Stance, wheel: impl Fn(&str) -> Option<(f64, f64)>, places: &mut Query<&mut Transform, F>) {
        let mut set = |e: Entity, f: &mut dyn FnMut(&mut Transform)| {
            if let Ok(mut t) = places.get_mut(e) {
                f(&mut t);
            }
        };
        set(self.root, &mut |t| (t.translation, t.rotation) = (s.p.f32().into(), Quat::from_array(s.q.f32())));
        set(self.tilt, &mut |t| t.rotation = Quat::from_rotation_x(s.lean as f32));
        set(self.body, &mut |t| t.rotation = Quat::from_rotation_x(-s.roll as f32) * Quat::from_rotation_z(-s.pitch as f32));
        let steer = Quat::from_rotation_y(-s.steer as f32);
        for (e, w) in self.swings.iter().zip(&self.shape.swings) {
            set(*e, &mut |t| t.rotation = Quat::from_axis_angle(w.axis, if w.fork { -s.steer as f32 } else { w.sweep * self.wipers.wt }));
        }
        for ((strut, spin), w) in self.wheels.iter().zip(&self.shape.wheels) {
            let Some((dy, roll)) = wheel(&w.name) else { continue };
            set(*strut, &mut |t| {
                t.translation.y = w.at.y + dy as f32;
                t.rotation = if w.front { steer } else { Quat::IDENTITY };
            });
            set(*spin, &mut |t| t.rotation = Quat::from_rotation_z(-(roll % std::f64::consts::TAU) as f32));
        }
    }
    pub fn wipe(&mut self, mode: u8, dt: f32) {
        self.wipers.run(mode, dt);
    }
    /// Опорное колёсико убрано, пока прицеп на шаре.
    pub fn leg(&mut self, down: bool, commands: &mut Commands) {
        if let Some(j) = self.jockey.filter(|_| self.down != down) {
            self.down = down;
            commands.entity(j).insert(if down { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
    /// Свет фар на дороге. ground: точка на земле под центром масс.
    pub fn beam(&self, slot: &mut ([f32; 4], [f32; 4]), ground: V3, q: Q, lights: u8, night: f64) {
        let h = self.shape.head;
        car_lights(slot, ground, q, v3(h.x - 0.1 - self.shape.pass.ox, h.y, 0.0), lights, night);
    }
    /// Блики ламп: видны, если смотреть навстречу.
    pub fn glare(&self, lamps: &mut Lamps, ground: V3, q: Q, l: Lights, eye: Vec3, e: &Env) {
        let (pass, lit) = (&self.shape.pass, l.on > 0);
        if !lit && !l.brake {
            return;
        }
        let to = eye - Vec3::from_array(ground.f32());
        let (far, facing) = (to.length(), to.normalize_or_zero().dot(Vec3::from_array(q.rot(V3::X).f32())));
        let big = 1.0 + (far * 0.018).min(4.0);
        let front = if lit && !pass.trailer { facing.max(0.0).powi(3) * (0.35 + 0.65 * e.night + 0.3 * e.rain) as f32 * if l.on == 2 { 1.3 } else { 0.9 } } else { 0.0 };
        let back = (-facing).max(0.0).powf(1.5) * if l.brake { 0.7 } else { 0.20 * (0.3 + e.night as f32) };
        let list = [(self.shape.head, 0.12, 1.5 * big, [1.0, 0.760, 0.456, front]), (self.shape.tail, -0.08, 0.9 * (1.0 + (big - 1.0) * 0.5), [1.0, 0.0144, 0.0052, back])];
        for (lamp, x, size, color) in list {
            if color[3] <= 0.01 {
                continue;
            }
            // у мотоцикла фара и стоп-сигнал одни
            let side = lamp.z.abs();
            for z in if side < 0.12 { &[0.0][..] } else { &[-1.0, 1.0][..] } {
                let p = q.rot(v3(lamp.x + x - pass.ox, lamp.y, side * z - pass.oz)) + ground;
                let [x, y, z] = p.f32();
                lamps.glow.push([[x, y, z, size], color]);
            }
        }
    }
    pub fn free(self, commands: &mut Commands, garage: &mut Garage) {
        commands.entity(self.root).despawn();
        garage.give(self.slot);
    }
}

/// Мягкое тёмное пятно под машиной. Дальше 150 м его не видно, как в игре.
pub fn blob(lamps: &mut Lamps, pass: &Passport, ground: V3, q: Q, eye: Vec3) {
    if (ground.x as f32 - eye.x).abs() > 150.0 || (ground.z as f32 - eye.z).abs() > 150.0 {
        return;
    }
    let (f, up) = (q.rot(V3::X), q.rot(V3::Y));
    let ahead = pass.mid - pass.ox - if pass.trailer { 0.35 } else { 0.0 };
    // у «Урала» коляска справа
    let side = if pass.id == "uralmoto" { 0.15 } else { 0.0 };
    let p = q.rot(v3(ahead, 0.035, side)) + ground;
    let row = |v: V3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
    lamps.blobs.push([row(p, pass.length * 0.5825), row(f, pass.width * 0.67), row(up, 0.0)]);
}

/* ---------- машина игрока ---------- */

/// Рычаги и лампы своей машины.
#[derive(Resource)]
pub struct Panel {
    /// 0 выключены, 1 ближний, 2 дальний
    pub lights: u8,
    pub auto_lights: bool,
    pub left: bool,
    pub right: bool,
    hazard: bool,
    clock: f32,
    /// 0 выключены, 1, 2 быстрые
    pub wipers: u8,
    auto_wipers: bool,
}
impl Default for Panel {
    fn default() -> Self {
        Panel { lights: 0, auto_lights: true, left: false, right: false, hazard: false, clock: 0.0, wipers: 0, auto_wipers: true }
    }
}
impl Panel {
    /// Горит ли сейчас лампа поворотника.
    pub fn blink(&self) -> bool {
        (self.left || self.right || self.hazard) && self.clock % 0.72 < 0.38
    }
    /// Горят ли сейчас левые и правые поворотники.
    pub fn turns(&self) -> (bool, bool) {
        (self.blink() && (self.left || self.hazard), self.blink() && (self.right || self.hazard))
    }
    /// Что горит сейчас. Прицеп повторяет.
    pub fn shown(&self, player: &Player) -> Lights {
        let (left, right) = self.turns();
        Lights { on: self.lights, brake: player.car.brake > 0.05, left, right, reverse: player.car.gear == 0 }
    }
}

/// Картинка своей машины и то, с чего она собрана.
#[derive(Resource, Default)]
pub struct Own(Option<(Ride, Machine)>);

/// Пересели в другую машину: собрать её вид.
fn dress(mut commands: Commands, player: Res<Player>, garage: Option<ResMut<Garage>>, mut own: ResMut<Own>) {
    let Some(mut garage) = garage else { return };
    let r = &player.ride;
    if own.0.as_ref().is_some_and(|(o, _)| (&o.id, o.paint, o.opt) == (&r.id, r.paint, r.opt)) {
        return;
    }
    if let Some((_, old)) = own.0.take() {
        old.free(&mut commands, &mut garage);
    }
    let pose = &player.pose;
    let at = Transform { translation: pose.ground(&player.car.pass).f32().into(), rotation: Quat::from_array(pose.q.f32()), scale: Vec3::ONE };
    own.0 = garage.machine(&mut commands, &r.id, r.opt, r.paint, None, at).map(|m| (r.clone(), m));
}

/// L фары, Q и E поворотники, X аварийка, F дворники. Пока их не трогали, фары и дворники включаются сами.
fn signals(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mode: Res<Mode>, skies: Res<Skies>, controls: Res<Controls>, mut p: ResMut<Panel>, mut own: ResMut<Own>) {
    let p = &mut *p;
    let e = &skies.sky.env;
    if *mode == Mode::Drive {
        if keys.just_pressed(KeyCode::KeyL) {
            (p.lights, p.auto_lights) = ((p.lights + 1) % 3, false);
        }
        if keys.just_pressed(KeyCode::KeyQ) {
            (p.left, p.right) = (!p.left, false);
        }
        if keys.just_pressed(KeyCode::KeyE) {
            (p.left, p.right) = (false, !p.right);
        }
        if keys.just_pressed(KeyCode::KeyX) {
            p.hazard = !p.hazard;
        }
        if keys.just_pressed(KeyCode::KeyF) {
            (p.wipers, p.auto_wipers) = ((p.wipers + 1) % 3, false);
        }
    }
    if (p.left && controls.input.steer > 0.9) || (p.right && controls.input.steer < -0.9) {
        (p.left, p.right) = (false, false);
    }
    let dark = e.night > 0.12 || e.rain > 0.25 || e.fog > 0.45 || e.snow > 0.25 || e.sun_el < 3.0;
    if p.auto_lights {
        p.lights = u8::from(dark);
    }
    if p.auto_wipers {
        p.wipers = if e.rain > 0.7 { 2 } else { u8::from(e.rain > 0.12 || e.snow > 0.35) };
    }
    p.clock += time.delta_secs();
    if let Some((_, m)) = &mut own.0 {
        m.wipe(p.wipers, time.delta_secs());
    }
}

/// Плавное положение физики переносится на экран.
fn follow(player: Res<Player>, own: Res<Own>, mut places: Query<&mut Transform>) {
    let Some((_, m)) = &own.0 else { return };
    let (pose, pass) = (&player.pose, &player.car.pass);
    let wheel = |name: &str| {
        // у мотоцикла на колесо по две точки опоры: ход средний, качение от первой
        let (mut dy, mut n, mut roll) = (0.0, 0.0, None);
        for (_, (d, s)) in pass.contacts.iter().zip(&pose.wheels).filter(|(c, _)| c.3.as_deref() == Some(name)) {
            dy += clamp(*d, -0.09, 0.12);
            n += 1.0;
            roll = roll.or(Some(*s));
        }
        roll.map(|r| (dy / n, r))
    };
    m.place(&Stance { p: pose.ground(pass), q: pose.q, steer: pose.steer, lean: pose.lean, roll: 0.0, pitch: 0.0 }, wheel, &mut places);
}

/// Пыль и грязь на своей машине: копятся от дороги, смываются дождём и водой. Показ догоняет настоящее плавно.
#[derive(Resource, Default)]
pub struct Soiling {
    shown: [f64; 2],
    drops: f64,
    /// 1 сразу после воды, сохнет 16 с
    dip: f64,
}

fn soil(time: Res<Time>, real: Res<Time<Real>>, mode: Res<Mode>, skies: Res<Skies>, mut player: ResMut<Player>, mut s: ResMut<Soiling>) {
    let e = &skies.sky.env;
    // машина пачкается и сохнет только в езде, а мойку видно и на паузе
    let dt = if *mode == Mode::Drive { time.delta_secs_f64().min(0.05) } else { 0.0 };
    let sp = player.car.speed();
    let ground = player.car.wheels.iter().find(|w| w.ground).map(|w| w.surface);
    let k = smooth(1.5, 16.0, sp) * dt;
    let dry = 1.0 - smooth(0.1, 0.45, e.wet);
    let water = ground == Some(Surface::Water);
    let loose = match ground {
        Some(Surface::Gravel) => 1.0,
        Some(Surface::Dirt) => 1.25,
        Some(Surface::Grass) => 0.35,
        Some(Surface::Asphalt) => 0.03,
        _ => 0.0,
    };
    let [dust, mud] = &mut player.ride.dirt;
    let wash = |a: f64| if water { dt * a * smooth(0.0, 4.0, sp) } else { 0.0 };
    *dust = clamp(*dust + loose * dry * k * 0.013 * (1.0 - 0.75 * *dust) - e.rain * dt * 0.030 - wash(0.10), 0.0, 1.0);
    *mud = clamp(*mud + if loose > 0.3 { loose } else { 0.0 } * (1.0 - dry) * k * 0.022 * (1.0 - 0.75 * *mud) - e.rain * dt * 0.007 - wash(0.05), 0.0, 1.0);
    if water {
        s.dip = 1.0;
    } else if s.dip > 0.0 {
        if matches!(ground, Some(Surface::Dirt | Surface::Gravel)) && sp > 1.0 {
            *mud = clamp(*mud + k * 0.045 * (1.0 - 0.6 * *mud), 0.0, 1.0);
        }
        s.dip = (s.dip - dt / 16.0).max(0.0);
    }
    let raining = e.rain > 0.08;
    let want = if raining { 0.35 + 0.65 * e.rain } else { 0.0 }.max(s.dip);
    s.drops += (want - s.drops) * (dt * if raining { 0.35 } else { 0.06 }).min(1.0);
    if skies.still {
        s.drops = want;
    }
    let to = [*dust, *mud];
    for i in 0..2 {
        s.shown[i] += (to[i] - s.shown[i]) * (1.0 - (-2.5 * real.delta_secs_f64().min(0.05)).exp());
    }
}

#[allow(clippy::too_many_arguments)]
pub fn shine(time: Res<Time>, soiling: Res<Soiling>, eye: Single<&Transform, With<Eye>>, player: Res<Player>, panel: Res<Panel>, skies: Res<Skies>, garage: Option<ResMut<Garage>>, own: Res<Own>, mut lamps: ResMut<Lamps>, mut last: Local<[f64; 2]>) {
    // остальные машины допишут свои блики и пятна следом
    lamps.glow.clear();
    lamps.blobs.clear();
    let (Some(mut garage), Some((_, m))) = (garage, &own.0) else { return };
    let (pose, pass) = (&player.pose, &player.car.pass);
    let night = skies.sky.env.night;
    let ground = pose.ground(pass);
    let l = panel.shown(&player);
    m.beam(&mut lamps.heads[0], ground, pose.q, l.on, night);
    let at = pose.q.rot(v3(m.shape.tail.x - 0.25 - pass.ox, 0.7, 0.0)) + ground;
    let k = if l.brake { 0.9 } else if l.on > 0 { 0.16 } else { 0.0 } * (0.25 + 0.75 * night);
    lamps.brake = [at.x as f32, at.y as f32, at.z as f32, k as f32];
    m.glare(&mut lamps, ground, pose.q, l, eye.translation, &skies.sky.env);
    blob(&mut lamps, pass, ground, pose.q, eye.translation);
    // трава лежит под машиной и на последних метрах пути, поднимается за девять секунд
    let (p, f, down) = (pose.p, pose.q.rot(V3::X), player.car.wheels.iter().any(|w| w.ground));
    let point = |k: f64, z: f32| [(p.x + f.x * k) as f32, (p.z + f.z * k) as f32, if down { z } else { 0.0 }, 0.0];
    lamps.press.resize(16, [1e6, 1e6, 0.0, 0.0]);
    let dt = time.delta_secs();
    lamps.press[1..].iter_mut().for_each(|q| q[2] = (q[2] - dt / 9.0).max(0.0));
    lamps.press[0] = point(1.2, 1.0);
    if (p.x - last[0]).hypot(p.z - last[1]) > 1.15 {
        lamps.press[1..].rotate_right(1);
        lamps.press[1] = point(-0.6, 0.95);
        *last = [p.x, p.z];
    }
    garage.paint(m.slot, m.color, l, [soiling.shown[0] as f32, soiling.shown[1] as f32, soiling.drops as f32, 1.0], pose.q.rot(V3::Y), ground);
}

/// Все машины одним буфером на видеокарту.
pub fn send(garage: Option<Res<Garage>>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let Some(garage) = garage else { return };
    if let Some(mut b) = buffers.get_mut(&garage.cars) {
        b.clear();
        b.extend(garage.rows.iter().flatten().copied());
    }
}
