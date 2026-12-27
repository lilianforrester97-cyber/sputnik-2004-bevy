//! Рельеф, дороги, вода, даль и 60 тысяч предметов. Сетки читаются на всех ядрах при запуске. Предметы стоят только вокруг камеры, их ставит stream; что из них видно, решает видеокарта.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    drive::Land,
    glb::{self, AE, AF, AN, AR, AS, ATX, ATY, AU, AX, COLOR8, Glb, split, squeeze},
    light::{CARD, MID},
    look::{DecalLook, Form, GroundLook, Looks, RoadLook, SignLook, Water, WaterLook, load},
    ui::Settings,
};
use bevy::{
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, NoCpuCulling, VisibilityRange},
    },
    ecs::system::SystemParam,
    light::NotShadowCaster,
    mesh::{MeshTag, MeshVertexAttribute, VertexAttributeValues as V},
    prelude::*,
};
use serde::Deserialize;
use sputnik_core::{
    data::Place,
    edits::lods as lods_of,
    map::Map,
    relief::{Relief, Tile},
    save::Trees,
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub struct PropsPlugin;
impl Plugin for PropsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Veil>().add_systems(Startup, (land, props)).add_systems(Update, (regrow.run_if(resource_changed::<Settings>), stream).chain().after(Shoot));
    }
}

#[derive(Deserialize)]
struct Model {
    file: String,
    /// Из чего состоит каждая ступень: "prop" или "pic:картинка", в порядке частей GLB.
    parts: Vec<Vec<String>>,
}

/// Одинаковая работа над списком на всех ядрах, порядок ответов сохраняется.
pub fn parallel<T: Sync, R: Send>(list: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(list.len().max(1));
    let mut done: Vec<(usize, R)> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(q) = list.get(i) else { return mine };
                        mine.push((i, work(q)));
                    }
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    done.sort_by_key(|q| q.0);
    done.into_iter().map(|q| q.1).collect()
}

fn open(path: &Path) -> Glb {
    Glb::open(path).unwrap_or_else(|e| panic!("не открылась модель {e}"))
}

pub const POS: (&str, MeshVertexAttribute) = ("POSITION", Mesh::ATTRIBUTE_POSITION);
pub const PROP: [(&str, MeshVertexAttribute); 4] = [POS, ("COLOR_0", COLOR8), ("_AX", AX), ("TEXCOORD_0", AU)];

#[allow(clippy::too_many_arguments)]
fn land(
    mut commands: Commands,
    (world, site): (Res<Baked>, Res<Land>),
    looks: Res<Looks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut ground: ResMut<Assets<GroundLook>>,
    mut roads: ResMut<Assets<RoadLook>>,
    mut waters: ResMut<Assets<WaterLook>>,
    mut decals: ResMut<Assets<DecalLook>>,
) {
    let dir = world.assets.join("textures/road");
    let names = ["gravel", "dirt", "asphalt", "asphalt_old", "crack0", "crack1", "crack2", "patch0", "patch1", "patch2", "pothole0"];
    let list: Vec<(String, bool)> = names.iter().flat_map(|n| [(format!("{n}_color"), true), (format!("{n}_normal"), false)]).collect();
    let loaded = parallel(&list, |(n, srgb)| {
        // плитки дорог повторяются, накладки нет
        let tile = !n.starts_with("crack") && !n.starts_with("patch") && !n.starts_with("pothole");
        load(&dir.join(format!("{n}.png")), *srgb, tile, 16)
    });
    let pic: HashMap<String, Handle<Image>> = list.into_iter().zip(loaded).map(|((n, _), i)| (n, images.add(i))).collect();
    let p = |n: &str| pic[n].clone();
    let w = || looks.world.clone();
    let turf = ground.add(GroundLook { world: w(), gravel: p("gravel_color"), dirt: p("dirt_color") });
    let paved = roads.add(RoadLook { world: w(), gravel: p("gravel_color"), gravel_n: p("gravel_normal"), top: p("asphalt_color"), top_n: p("asphalt_normal"), old: p("asphalt_old_color"), old_n: p("asphalt_old_normal"), paved: true });
    let side = roads.add(RoadLook { world: w(), gravel: p("gravel_color"), gravel_n: p("gravel_normal"), top: p("dirt_color"), top_n: p("dirt_normal"), old: p("dirt_color"), old_n: p("dirt_normal"), paved: false });
    let [river, lake, falls] = [Water::River, Water::Lake, Water::Falls].map(|kind| waters.add(WaterLook { world: w(), kind }));
    let mut pits: HashMap<String, Handle<DecalLook>> = HashMap::new();

    // земля, дороги и вода теней не бросают, как в игре: иначе вся карта рисуется ещё дважды
    let files = parallel(&["terrain", "roads", "water", "bridges", "far", "decals"], |f| open(&world.assets.join(format!("world/{f}.glb"))));
    for file in &files {
        for (i, m) in file.meshes().iter().enumerate() {
            let Some(q) = m.primitives.first() else { continue };
            let mut points = file.floats::<3>(q, "POSITION").unwrap_or_default();
            let name = m.name.trim_end_matches(|c: char| c.is_ascii_digit());
            // из дали здесь только неподвижное: башни, ЛЭП, вторая деревня; остальным занят far.rs
            if name == "far" && !["far0", "far1", "far3"].contains(&m.name.as_str()) {
                continue;
            }
            let want: &[(&str, MeshVertexAttribute)] = match name {
                "tile" => &[POS, ("COLOR_0", COLOR8), ("_AX", AX), ("_AN", AN)],
                "asphalt" => &[POS, ("_AR", AR), ("_AS", AS)],
                "side" => &[POS, ("_AR", AR)],
                "river" | "lake" => &[POS, ("_AE", AE)],
                "falls" => &[POS, ("_AF", AF)],
                "bridges" | "far" => &PROP,
                "decal" => &[POS, ("_AU", Mesh::ATTRIBUTE_UV_0), ("_ATX", ATX), ("_ATY", ATY)],
                other => {
                    warn!("неизвестная сетка мира {other}");
                    continue;
                }
            };
            let Some(mut mesh) = file.mesh(q, want) else {
                error!("у сетки {} нет нужных данных", m.name);
                continue;
            };
            if name == "tile" && !world.relief.is_empty() && level(&mut mesh, &world.relief, &site.map) == Some(true) {
                points = places(&mesh).unwrap_or_default().to_vec();
            }
            if matches!(name, "bridges" | "far") {
                for (at, mut part, aabb) in split(&mesh, 256.0) {
                    squeeze(&mut part);
                    let mut e = commands.spawn((Mesh3d(meshes.add(part)), MeshMaterial3d(looks.props[Form::Solid as usize].clone()), tag(1.0), Transform::from_translation(at), aabb, NoAutoAabb, NoCpuCulling));
                    if name == "far" {
                        e.insert(NotShadowCaster);
                    }
                }
                continue;
            }
            let mut e = commands.spawn((Mesh3d(meshes.add(mesh)), Transform::default(), glb::bounds(&points, 0.2), NoAutoAabb, NoCpuCulling, NotShadowCaster));
            match name {
                "tile" => e.insert(MeshMaterial3d(turf.clone())),
                "asphalt" => e.insert(MeshMaterial3d(paved.clone())),
                "side" => e.insert(MeshMaterial3d(side.clone())),
                "river" => e.insert(MeshMaterial3d(river.clone())),
                "lake" => e.insert(MeshMaterial3d(lake.clone())),
                "falls" => e.insert(MeshMaterial3d(falls.clone())),
                _ => {
                    let get = |k: &str| file.node(i).and_then(|n| n.extras.get(k)).cloned().unwrap_or_default();
                    let texture = get("texture").as_str().unwrap_or("crack0").to_string();
                    let depth = Vec4::new(get("parallax").as_f64().unwrap_or(0.0) as f32, 0.0, 0.0, 0.0);
                    let look = pits.entry(texture.clone()).or_insert_with(|| decals.add(DecalLook { world: w(), picture: p(&format!("{texture}_color")), relief: p(&format!("{texture}_normal")), depth })).clone();
                    // дальность до середины сетки: сами сетки мира лежат в нуле карты
                    e.insert((MeshMaterial3d(look), VisibilityRange { use_aabb: true, ..VisibilityRange::abrupt(0.0, 179.0) }))
                }
            };
        }
    }
}

fn places(m: &Mesh) -> Option<&[[f32; 3]]> {
    m.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()
}
/// Плитка рельефа с новой ровной землёй: клетки под площадками строятся заново, остальное как выгружено. Ложь: плитки это не касается.
fn level(m: &mut Mesh, relief: &Relief, map: &Map) -> Option<bool> {
    let (Some(V::Unorm8x4(color)), Some(V::Unorm8x4(ax)), Some(V::Snorm8x4(an))) = (m.attribute(COLOR8), m.attribute(AX), m.attribute(AN)) else { return None };
    let mut t = Tile { pos: places(m)?.to_vec(), color: color.clone(), ax: ax.clone(), an: an.clone(), index: m.indices()?.iter().map(|i| i as u32).collect() };
    if !relief.patch(map, &mut t) {
        return Some(false);
    }
    m.insert_indices(glb::short(t.index, t.pos.len()));
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, t.pos);
    m.insert_attribute(COLOR8, V::Unorm8x4(t.color));
    m.insert_attribute(AX, V::Unorm8x4(t.ax));
    m.insert_attribute(AN, V::Snorm8x4(t.an));
    Some(true)
}

/// Яркость копии в метке: 0.5..1.5 в шестнадцати битах.
pub fn tag(tint: f32) -> MeshTag {
    MeshTag::new(((tint - 0.5) * 65535.0).round().clamp(0.0, 65535.0) as u32)
}

/// Ступени модели дерева до 150 м и дальше.
fn steps(t: Trees) -> [usize; 2] {
    match t {
        Trees::Full => [0, 1],
        // вблизи вдвое легче полной формы, за 150 м вчетверо
        Trees::Light => [1, 2],
        Trees::Extra => [2, 2],
    }
}

/// Дерево на экране: номер породы и форма, ближняя или дальняя.
#[derive(Component, Clone, Copy)]
struct Tree {
    kind: u16,
    far: bool,
}

/// Порода: файл модели, сколько в нём ступеней и сетки тех, что сейчас нужны.
struct Breed {
    file: String,
    lods: usize,
    mesh: [Option<(Handle<Mesh>, Aabb)>; 3],
}
impl Breed {
    fn new(file: &str, lods: Vec<Vec<Part<Handle<Mesh>>>>) -> Self {
        let count = lods.len();
        let mut l = lods.into_iter().map(|l| l.into_iter().next().map(|(_, m, b)| (m, b)));
        Breed { file: file.into(), lods: count, mesh: std::array::from_fn(|_| l.next().flatten()) }
    }
    /// Ступени ближней и дальней формы. У сухих сосен и лиственниц с лентами ступень одна на всё.
    fn need(&self, now: Trees) -> [usize; 2] {
        steps(now).map(|l| l.min(self.lods.max(1) - 1))
    }
}

/// Породы и ступени, которые сейчас нужны.
#[derive(Resource)]
struct Grove {
    now: Trees,
    kinds: Vec<Breed>,
}
impl Grove {
    fn mesh(&self, t: Tree) -> Option<&(Handle<Mesh>, Aabb)> {
        let k = &self.kinds[t.kind as usize];
        k.mesh[k.need(self.now)[t.far as usize]].as_ref()
    }
}

/// Сетка предмета в сжатом виде и её коробка.
fn piece(file: &Glb, q: &glb::Primitive) -> Option<(Mesh, Aabb)> {
    let bounds = glb::bounds(&file.floats::<3>(q, "POSITION")?, 0.5);
    let mut mesh = file.mesh(q, &PROP)?;
    squeeze(&mut mesh);
    Some((mesh, bounds))
}

/// Вид деревьев сменили: недостающие ступени читаются, деревья остаются на местах. Тех, что появятся позже, это тоже касается: сетку они берут отсюда же.
fn regrow(settings: Res<Settings>, world: Res<Baked>, grove: Option<ResMut<Grove>>, mut meshes: ResMut<Assets<Mesh>>, mut trees: Query<(&Tree, &mut Mesh3d, &mut Aabb)>) {
    let Some(mut g) = grove.filter(|g| g.now != settings.trees) else { return };
    g.now = settings.trees;
    let mut miss: Vec<(usize, usize)> = g.kinds.iter().enumerate().flat_map(|(k, b)| b.need(g.now).map(|l| (k, l))).filter(|(k, l)| g.kinds[*k].mesh[*l].is_none()).collect();
    miss.dedup();
    let made = parallel(&miss, |(k, l)| {
        let file = open(&world.assets.join("models").join(&g.kinds[*k].file));
        let m = file.meshes().get(*l)?;
        piece(&file, m.primitives.first()?)
    });
    for ((k, l), m) in miss.into_iter().zip(made) {
        g.kinds[k].mesh[l] = m.map(|(m, b)| (meshes.add(m), b));
    }
    for (t, mut mesh, mut bounds) in &mut trees {
        if let Some((m, b)) = g.mesh(*t) {
            mesh.0 = m.clone();
            *bounds = *b;
        }
    }
    let now = g.now;
    for b in &mut g.kinds {
        let need = b.need(now);
        (0..3).filter(|i| !need.contains(i)).for_each(|i| b.mesh[i] = None);
    }
}

/// Что рисуется на каком расстоянии: (ступень, материал, от, до, тень). У деревьев ступень 0 ближняя форма, 1 дальняя.
fn ranges(cls: &str, lod: [f32; 3], lods: usize) -> Vec<(usize, Form, f32, f32, bool)> {
    let [a, b, c] = lod;
    let last = lods.saturating_sub(1);
    let (one, two) = (1.min(last), 2.min(last));
    match cls {
        // между ступенями растворение, края полос из шейдера; дальше портреты
        "tree" => vec![
            (0, Form::Solid, 0.0, MID - 6.0, true),
            (0, Form::Near, MID - 6.0, MID + 5.0, true),
            (1, Form::Far, MID - 6.0, MID + 5.0, true),
            (1, Form::FarSolid, MID + 5.0, CARD - 16.0, true),
            (1, Form::Far, CARD - 16.0, CARD - 2.0, true),
        ],
        "big" => vec![(0, Form::Solid, 0.0, a, true), (one, Form::Solid, a, b, true), (two, Form::Solid, b, 5000.0, true)],
        "small" => vec![(0, Form::Solid, 0.0, a, true), (one, Form::Solid, a, b, false), (two, Form::Solid, b, c, false)],
        _ => vec![(0, Form::Solid, 0.0, a, true), (one, Form::Solid, a, b, true), (two, Form::Solid, b, c, false)],
    }
}

pub fn transform(p: &Place) -> Transform {
    Transform { translation: p.pos.into(), rotation: Quat::from_rotation_y(p.yaw) * Quat::from_rotation_z(p.pitch), scale: p.scale.into() }
}

/// Часть готовой модели: картинка на вывеске, если есть, сетка и её коробка.
type Part<M> = (Option<String>, M, Aabb);

/// Номер предмета в расстановке. Стоит на том, что поставила карта, а не редактор.
#[derive(Component, Clone, Copy)]
pub struct Spot(u32);

/// Все ступени модели. forms: какие ступени дерева сейчас нужны.
fn read(world: &Baked, file: &str, steps_of: &[Vec<String>], forms: Option<[usize; 2]>) -> Vec<Vec<Part<Mesh>>> {
    let file = open(&world.assets.join("models").join(file));
    let lods = file.meshes().iter().zip(steps_of).enumerate().map(|(i, (m, parts))| {
        // лишняя ступень дерева не читается; у сухих сосен и лиственниц с лентами ступень одна
        if steps_of.len() > 1 && forms.is_some_and(|f| !f.contains(&i)) {
            return Vec::new();
        }
        let parts = m.primitives.iter().zip(parts).filter_map(|(q, part)| {
            let face = part.strip_prefix("pic:").map(String::from);
            if face.is_some() {
                let bounds = glb::bounds(&file.floats::<3>(q, "POSITION")?, 0.5);
                return Some((face, file.mesh(q, &[POS, ("TEXCOORD_0", Mesh::ATTRIBUTE_UV_0)])?, bounds));
            }
            piece(&file, q).map(|(m, b)| (None, m, b))
        });
        parts.collect()
    });
    lods.collect()
}

fn store(meshes: &mut Assets<Mesh>, lods: Vec<Vec<Part<Mesh>>>) -> Vec<Vec<Part<Handle<Mesh>>>> {
    lods.into_iter().map(|l| l.into_iter().map(|(f, m, b)| (f, meshes.add(m), b)).collect()).collect()
}

/// Картинка вывески или знака: своя у каждого файла модели.
fn title(file: &str, face: &str) -> String {
    format!("{}-{face}", file.trim_end_matches(".glb"))
}
fn plate(world: &Baked, name: &str) -> Image {
    load(&world.assets.join(format!("textures/signs/{name}.png")), true, false, 8)
}
fn sign(looks: &Looks, picture: Handle<Image>) -> SignLook {
    SignLook { world: looks.world.clone(), picture, tint: Vec4::new(0.8, 0.86, 0.95, 0.0) }
}

/// Готовые сетки и вывески по файлам моделей. Деревья лежат в `Grove`.
#[derive(Resource, Default)]
struct Stock {
    parts: HashMap<String, Vec<Vec<String>>>,
    ready: HashMap<String, Vec<Vec<Part<Handle<Mesh>>>>>,
    faces: HashMap<String, Handle<SignLook>>,
}

/// Одна сущность предмета: полоса дальности, материал и сетка.
struct Slot {
    from: f32,
    to: f32,
    form: Form,
    shade: bool,
    skin: Skin,
}
enum Skin {
    /// Какая сетка у дерева, знает `Grove`: она зависит от настройки.
    Tree(Tree),
    Body(Handle<Mesh>, Aabb),
    /// Картинка вывески или знака.
    Face(Handle<Mesh>, Aabb, Handle<SignLook>),
}

/// Всё, из чего состоит на экране предмет этого вида. breed: номер породы, если это дерево.
fn slots(cls: &str, lod: [f32; 3], breed: Option<u16>, lods: &[Vec<Part<Handle<Mesh>>>], mut face: impl FnMut(&str) -> Handle<SignLook>) -> Vec<Slot> {
    let mut out = Vec::new();
    for (lod, form, from, to, shade) in ranges(cls, lod, lods.len()) {
        if let Some(kind) = breed {
            out.push(Slot { from, to, form, shade, skin: Skin::Tree(Tree { kind, far: lod == 1 }) });
            continue;
        }
        // картинка видна до границы ступени 1
        for (pic, mesh, aabb) in lods.get(lod).into_iter().flatten().filter(|p| p.0.is_none() || lod < 2) {
            let skin = match pic {
                Some(f) => Skin::Face(mesh.clone(), *aabb, face(f)),
                None => Skin::Body(mesh.clone(), *aabb),
            };
            out.push(Slot { from, to, form, shade, skin });
        }
    }
    out
}

/// Ставит одну сущность. with: чем она отличается от прочих таких же.
fn put(commands: &mut Commands, looks: &Looks, grove: &Grove, s: &Slot, p: &Place, with: impl Bundle) -> Option<Entity> {
    let (mesh, aabb) = match &s.skin {
        Skin::Tree(t) => grove.mesh(*t).map(|(m, b)| (m, b))?,
        Skin::Body(m, b) | Skin::Face(m, b, _) => (m, b),
    };
    let base = (Mesh3d(mesh.clone()), transform(p), tag(p.tint), VisibilityRange::abrupt(s.from, s.to), *aabb, NoAutoAabb, NoCpuCulling, with);
    let look = MeshMaterial3d(looks.props[s.form as usize].clone());
    let e = match &s.skin {
        Skin::Tree(t) => commands.spawn((base, look, *t)),
        // картинка тени не бросает
        Skin::Face(_, _, face) => commands.spawn((base, MeshMaterial3d(face.clone()), NotShadowCaster)),
        Skin::Body(..) if s.shade => commands.spawn((base, look)),
        Skin::Body(..) => commands.spawn((base, look, NotShadowCaster)),
    };
    Some(e.id())
}

/// Ставит предметы на ходу: ими занят редактор карты.
#[derive(SystemParam)]
pub struct Planter<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub world: Res<'w, Baked>,
    pub looks: Res<'w, Looks>,
    stock: ResMut<'w, Stock>,
    grove: ResMut<'w, Grove>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    signs: ResMut<'w, Assets<SignLook>>,
}

impl Planter<'_, '_> {
    /// Одна модель со всеми ступенями дальности.
    pub fn plant(&mut self, file: &str, cls: &str, p: &Place) -> Vec<Entity> {
        let stock = &mut *self.stock;
        let Some(parts) = stock.parts.get(file) else { return Vec::new() };
        let list = if cls == "tree" {
            let kind = self.grove.kinds.iter().position(|k| k.file == file).unwrap_or_else(|| {
                let forms = steps(self.grove.now);
                let lods = store(&mut self.meshes, read(&self.world, file, parts, Some(forms)));
                self.grove.kinds.push(Breed::new(file, lods));
                self.grove.kinds.len() - 1
            });
            slots(cls, lods_of(cls), Some(kind as u16), &[], |_| unreachable!("у деревьев вывесок нет"))
        } else {
            if !stock.ready.contains_key(file) {
                let lods = store(&mut self.meshes, read(&self.world, file, parts, None));
                stock.ready.insert(file.into(), lods);
            }
            slots(cls, lods_of(cls), None, &stock.ready[file], |f| {
                let name = title(file, f);
                stock.faces.entry(name.clone()).or_insert_with(|| self.signs.add(sign(&self.looks, self.images.add(plate(&self.world, &name))))).clone()
            })
        };
        list.iter().filter_map(|s| put(&mut self.commands, &self.looks, &self.grove, s, p, ())).collect()
    }
}

/// Места карты, которые сейчас пусты: лес стёрт кистью или предмет взял редактор и поставил вместо него свой.
#[derive(Resource, Default)]
pub struct Veil {
    pub wiped: HashSet<u32>,
    pub own: HashSet<u32>,
}
impl Veil {
    fn look(&self, place: u32) -> Visibility {
        if self.wiped.contains(&place) || self.own.contains(&place) { Visibility::Hidden } else { Visibility::Inherited }
    }
}

/// Сторона участка, м.
const CELL: f32 = 48.0;
/// Участок появляется на столько метров раньше, чем его станет видно, и уходит на EDGE метров позже.
const LEAD: f32 = 28.0;
const EDGE: f32 = 16.0;
/// Участки пересматриваются, когда камера прошла столько метров.
const STRIDE: f32 = 4.0;
/// Прыжок дальше этого: новое место ставится сразу целиком.
const JUMP: f32 = 100.0;
/// Сущностей за кадр, иначе въезд в лес виден по времени кадра.
const BATCH: usize = 400;

/// Участок карты и одна полоса дальности. Всей карте нужно 284 тысячи сущностей, и движок тратит время на каждую, даже невидимую. Поэтому они есть только там, где камера рядом с полосой.
struct Plot {
    from: f32,
    to: f32,
    /// Коробка вокруг предметов.
    low: Vec3,
    high: Vec3,
    /// Место в расстановке и номер в `Field::slots`.
    items: Vec<(u32, u32)>,
    live: Vec<Entity>,
}
impl Plot {
    /// Попадёт ли в полосу хоть один предмет, если камера сдвинется на slack метров.
    fn near(&self, eye: Vec3, slack: f32) -> bool {
        self.gap(eye) <= self.to + slack && (eye - self.low).abs().max((eye - self.high).abs()).length() >= self.from - slack
    }
    fn gap(&self, eye: Vec3) -> f32 {
        eye.distance(eye.clamp(self.low, self.high))
    }
}

#[derive(Resource, Default)]
struct Field {
    slots: Vec<Slot>,
    plots: Vec<Plot>,
    /// Где стояла камера, когда участки пересматривали.
    seen: Option<Vec3>,
    /// Участки, которые пора поставить, ближние в конце.
    queue: Vec<usize>,
}
impl Field {
    /// Раскладывает по участкам предметы одного вида. known: номера уже начатых участков.
    fn lay(&mut self, known: &mut HashMap<[i64; 4], usize>, s: Slot, near: &[(u32, Vec3)]) {
        let number = self.slots.len() as u32;
        for (i, p) in near {
            let key = [(p.x / CELL).floor() as i64, (p.z / CELL).floor() as i64, s.from.to_bits().into(), s.to.to_bits().into()];
            let n = *known.entry(key).or_insert(self.plots.len());
            if n == self.plots.len() {
                self.plots.push(Plot { from: s.from, to: s.to, low: *p, high: *p, items: Vec::new(), live: Vec::new() });
            }
            let plot = &mut self.plots[n];
            (plot.low, plot.high) = (plot.low.min(*p), plot.high.max(*p));
            plot.items.push((*i, number));
        }
        self.slots.push(s);
    }
    /// Камера теперь здесь: далёкое отдаётся в gone, близкое встаёт в очередь. Ответ: сколько сущностей можно поставить в этом кадре.
    fn turn(&mut self, at: Vec3, mut gone: impl FnMut(Entity)) -> usize {
        let way = self.seen.map_or(f32::INFINITY, |p| p.distance(at));
        if way >= STRIDE {
            self.seen = Some(at);
            self.queue.clear();
            for (i, p) in self.plots.iter_mut().enumerate() {
                if p.live.is_empty() {
                    if p.near(at, LEAD) {
                        self.queue.push(i);
                    }
                } else if !p.near(at, LEAD + EDGE) {
                    p.live.drain(..).for_each(&mut gone);
                }
            }
            let plots = &self.plots;
            self.queue.sort_by(|a, b| plots[*b].gap(at).total_cmp(&plots[*a].gap(at)));
        }
        if way > JUMP { usize::MAX } else { BATCH }
    }
}

/// Предметы идут за камерой: впереди появляются, позади исчезают.
fn stream(
    mut commands: Commands,
    (world, looks, grove, veil): (Res<Baked>, Res<Looks>, Res<Grove>, Res<Veil>),
    mut field: ResMut<Field>,
    eye: Single<&Transform, With<Eye>>,
    mut here: Query<(&Spot, &mut Visibility)>,
) {
    if veil.is_changed() {
        for (s, mut v) in &mut here {
            v.set_if_neq(veil.look(s.0));
        }
    }
    let f = &mut *field;
    let mut left = f.turn(eye.translation, |e| commands.entity(e).despawn());
    let whole = left > BATCH;
    while left > 0
        && let Some(i) = f.queue.pop()
    {
        let (slots, p) = (&f.slots, &mut f.plots[i]);
        p.live.extend(p.items.iter().filter_map(|(place, s)| put(&mut commands, &looks, &grove, &slots[*s as usize], &world.layout.place(*place as usize), (Spot(*place), veil.look(*place)))));
        left = left.saturating_sub(p.items.len());
    }
    if whole {
        info!("вокруг камеры сущностей: {}", f.plots.iter().map(|p| p.live.len()).sum::<usize>());
    }
}

fn props(mut commands: Commands, world: Res<Baked>, looks: Res<Looks>, settings: Res<Settings>, mut meshes: ResMut<Assets<Mesh>>, mut images: ResMut<Assets<Image>>, mut signs: ResMut<Assets<SignLook>>) {
    let start = std::time::Instant::now();
    let centre = Vec3::from_array(world.start.pos.map(|v| v as f32));
    let index: Vec<Model> = serde_json::from_slice(&std::fs::read(world.assets.join("models/index.json")).expect("нет models/index.json")).expect("models/index.json испорчен");
    let models: HashMap<&str, &Model> = index.iter().map(|m| (m.file.as_str(), m)).collect();
    let jobs: Vec<_> = world
        .layout
        .kinds
        .iter()
        .filter_map(|k| {
            let near: Vec<(u32, Vec3)> = (k.start as u32..).zip(world.layout.places(k)).map(|(i, p)| (i, Vec3::from_array(p.pos))).filter(|(_, p)| p.distance(centre) < world.radius).collect();
            (!near.is_empty()).then(|| (k, near, models[k.file.as_str()]))
        })
        .collect();
    let forms = steps(settings.trees);
    let ready: Vec<Vec<Vec<Part<Mesh>>>> = parallel(&jobs, |(k, _, model)| read(&world, &k.file, &model.parts, (k.cls == "tree").then_some(forms)));
    // лица знаков и вывесок: своя картинка у каждого
    let mut wanted: Vec<String> = jobs.iter().flat_map(|(k, _, m)| m.parts.iter().flatten().filter_map(|p| p.strip_prefix("pic:")).map(|f| title(&k.file, f))).collect();
    wanted.sort();
    wanted.dedup();
    let loaded = parallel(&wanted, |n| plate(&world, n));
    let faces: HashMap<String, Handle<SignLook>> = wanted.into_iter().zip(loaded).map(|(n, i)| (n, signs.add(sign(&looks, images.add(i))))).collect();
    let mut stock = Stock::default();

    // здесь только список участков, сами предметы ставит stream
    let (mut placed, mut entities) = (0, 0);
    let mut grove = Grove { now: settings.trees, kinds: Vec::new() };
    let mut field = Field::default();
    let mut known = HashMap::new();
    for ((kind, near, _), model) in jobs.iter().zip(ready) {
        placed += near.len();
        let lods = store(&mut meshes, model);
        let breed = (kind.cls == "tree").then_some(grove.kinds.len() as u16);
        let list = slots(&kind.cls, kind.lod, breed, &lods, |f| faces[&title(&kind.file, f)].clone());
        match breed {
            Some(_) => grove.kinds.push(Breed::new(&kind.file, lods)),
            None => _ = stock.ready.insert(kind.file.clone(), lods),
        }
        entities += near.len() * list.len();
        for s in list {
            field.lay(&mut known, s, near);
        }
    }
    info!("предметов в радиусе {} м: {placed}, сущностей на всю карту {entities}, участков {}, моделей {}, за {:.1} с", world.radius, field.plots.len(), jobs.len(), start.elapsed().as_secs_f32());
    commands.insert_resource(grove);
    commands.insert_resource(field);
    stock.faces = faces;
    stock.parts = index.iter().map(|m| (m.file.clone(), m.parts.clone())).collect();
    commands.insert_resource(stock);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plot(from: f32, to: f32) -> Plot {
        Plot { from, to, low: Vec3::new(0.0, 0.0, 0.0), high: Vec3::new(48.0, 10.0, 48.0), items: vec![], live: vec![] }
    }

    /// Предмет, который пора рисовать, всегда уже стоит: сколько бы камера ни прошла до следующего пересмотра.
    #[test]
    fn plot_is_there_before_it_is_seen() {
        for (from, to) in [(0.0, 48.0), (48.0, 135.0), (144.0, 155.0), (720.0, 5000.0)] {
            let p = plot(from, to);
            for x in -1200..1300 {
                let eye = Vec3::new(x as f32, 3.0, 20.0);
                for item in [p.low, p.high, Vec3::new(20.0, 5.0, 31.0)] {
                    let d = eye.distance(item);
                    if d >= from && d < to {
                        for step in [Vec3::X, Vec3::NEG_X, Vec3::Z] {
                            assert!(p.near(eye + step * STRIDE, LEAD), "камера {eye}, предмет {item}, полоса {from}..{to}");
                        }
                    }
                }
            }
        }
    }
    /// Участок не мигает: поставленный не снимается сразу.
    #[test]
    fn plot_leaves_later_than_it_comes() {
        let p = plot(144.0, 155.0);
        for x in -400..400 {
            let eye = Vec3::new(x as f32, 0.0, 0.0);
            assert!(!p.near(eye, LEAD) || p.near(eye + Vec3::X * (EDGE - 1.0), LEAD + EDGE));
        }
    }
    /// Настоящая карта, камера летит через неё: всё, что пора рисовать, стоит, а позади ничего не копится.
    #[test]
    fn nothing_is_late_on_the_real_map() {
        let layout = sputnik_core::data::Layout::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets")).unwrap();
        let (mut f, mut known, mut whole) = (Field::default(), HashMap::new(), 0);
        let mut all = Vec::new();
        for (n, k) in layout.kinds.iter().enumerate() {
            let near: Vec<(u32, Vec3)> = (k.start as u32..).zip(layout.places(k)).map(|(i, p)| (i, Vec3::from_array(p.pos))).collect();
            for (_, form, from, to, shade) in ranges(&k.cls, k.lod, 3) {
                whole += near.len();
                f.lay(&mut known, Slot { from, to, form, shade, skin: Skin::Tree(Tree { kind: n as u16, far: false }) }, &near);
            }
        }
        for (n, p) in f.plots.iter().enumerate() {
            all.extend(p.items.iter().map(|(i, _)| (n, Vec3::from_array(layout.place(*i as usize).pos))));
        }
        assert_eq!(all.len(), whole, "каждый предмет лежит ровно в одном участке на полосу");
        // метров за кадр: езда при 30 к/с, быстрый полёт и самый быстрый при 60 к/с, прыжок на другой край карты
        for (step, frames) in [(1.0, 900), (4.0, 400), (26.0, 100), (700.0, 5)] {
            let (mut worst, mut most, mut spent) = (0, 0, 0.0f64);
            for n in 0..frames {
                let way = (n as f32 - frames as f32 / 2.0) * step;
                let at = Vec3::new(way, 60.0, 300.0 + way * 0.6);
                let clock = std::time::Instant::now();
                let mut left = f.turn(at, |_| ());
                spent = spent.max(clock.elapsed().as_secs_f64() * 1000.0);
                let mut put = 0;
                while left > 0
                    && let Some(i) = f.queue.pop()
                {
                    let p = &mut f.plots[i];
                    assert!(p.live.is_empty(), "участок поставлен дважды");
                    p.live = vec![Entity::PLACEHOLDER; p.items.len()];
                    put += p.items.len();
                    left = left.saturating_sub(p.items.len());
                }
                if n > 0 {
                    worst = worst.max(put);
                }
                most = most.max(f.plots.iter().map(|p| p.live.len()).sum());
                if n % 20 == 0 || step > 20.0 {
                    for (i, q) in &all {
                        let (p, d) = (&f.plots[*i], at.distance(*q));
                        assert!(d < p.from || d >= p.to || !p.live.is_empty(), "шаг {step}, кадр {n}: предмет {q} в {d:.0} м, полоса {}..{}", p.from, p.to);
                    }
                }
            }
            println!("шаг {step} м: больше всего поставлено за кадр {worst}, стоит сразу до {most} из {whole}, пересмотр до {spent:.2} мс");
            assert!(most < 25_000);
        }
    }
    /// Полосы дальности идут встык, и у деревьев с одной ступенью сетка находится при любой настройке.
    #[test]
    fn every_distance_has_a_mesh() {
        for cls in ["big", "prop", "small", "bush", "rock"] {
            let r = ranges(cls, [10.0, 20.0, 30.0], 3);
            assert_eq!(r[0].2, 0.0);
            assert!(r.windows(2).all(|w| w[0].3 == w[1].2), "{cls}");
        }
        let box_of = Aabb::from_min_max(Vec3::ZERO, Vec3::ONE);
        for lods in [1, 3] {
            for now in [Trees::Full, Trees::Light, Trees::Extra] {
                let all = (0..lods).map(|i| if lods == 1 || steps(now).contains(&i) { vec![(None, Handle::default(), box_of)] } else { vec![] }).collect();
                let g = Grove { now, kinds: vec![Breed::new("a.glb", all)] };
                assert!([false, true].iter().all(|far| g.mesh(Tree { kind: 0, far: *far }).is_some()), "ступеней {lods}");
            }
        }
    }
}
