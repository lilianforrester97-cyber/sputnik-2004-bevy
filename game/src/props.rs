//! Рельеф, дороги, вода, даль и 60 тысяч предметов. Сетки читаются на всех ядрах, дальше всё отбирает и рисует видеокарта.
use crate::{
    Baked,
    drive::Land,
    glb::{self, AE, AF, AN, AR, AS, ATX, ATY, AU, AX, COLOR8, Glb, split, squeeze},
    light::{CARD, MID},
    look::{DecalLook, Form, GroundLook, Looks, PropLook, RoadLook, SignLook, Water, WaterLook, load},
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
use std::{collections::HashMap, path::Path};

pub struct PropsPlugin;
impl Plugin for PropsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (land, props)).add_systems(Update, regrow.run_if(resource_changed::<Settings>));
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

/// Породы и ступени, которые сейчас нужны.
#[derive(Resource)]
struct Grove {
    now: Trees,
    kinds: Vec<(String, [Option<(Handle<Mesh>, Aabb)>; 3])>,
}

/// Сетка предмета в сжатом виде и её коробка.
fn piece(file: &Glb, q: &glb::Primitive) -> Option<(Mesh, Aabb)> {
    let bounds = glb::bounds(&file.floats::<3>(q, "POSITION")?, 0.5);
    let mut mesh = file.mesh(q, &PROP)?;
    squeeze(&mut mesh);
    Some((mesh, bounds))
}

/// Вид деревьев сменили: недостающие ступени читаются, деревья остаются на местах.
fn regrow(settings: Res<Settings>, world: Res<Baked>, grove: Option<ResMut<Grove>>, mut meshes: ResMut<Assets<Mesh>>, mut trees: Query<(&Tree, &mut Mesh3d, &mut Aabb)>) {
    let Some(mut g) = grove.filter(|g| g.now != settings.trees) else { return };
    g.now = settings.trees;
    let need = steps(g.now);
    let miss: Vec<(usize, usize)> = (0..g.kinds.len()).flat_map(|k| need.map(|l| (k, l))).filter(|(k, l)| g.kinds[*k].1[*l].is_none()).collect();
    let made = parallel(&miss, |(k, l)| {
        let file = open(&world.assets.join("models").join(&g.kinds[*k].0));
        let m = file.meshes().get(*l)?;
        piece(&file, m.primitives.first()?)
    });
    for ((k, l), m) in miss.into_iter().zip(made) {
        g.kinds[k].1[l] = m.map(|(m, b)| (meshes.add(m), b));
    }
    for (t, mut mesh, mut bounds) in &mut trees {
        if let Some((m, b)) = &g.kinds[t.kind as usize].1[need[t.far as usize]] {
            mesh.0 = m.clone();
            *bounds = *b;
        }
    }
    for (_, l) in &mut g.kinds {
        (0..3).filter(|i| !need.contains(i)).for_each(|i| l[i] = None);
    }
}

/// Что рисуется на каком расстоянии: (ступень, материал, от, до, тень).
fn ranges(cls: &str, lod: [f32; 3], lods: usize, trees: [usize; 2], portraits: bool) -> Vec<(usize, Form, f32, f32, bool)> {
    let [a, b, c] = lod;
    let last = lods.saturating_sub(1);
    let (one, two) = (1.min(last), 2.min(last));
    match cls {
        // между ступенями растворение, края полос из шейдера
        "tree" => {
            let [one, two] = trees.map(|l| l.min(last));
            let end = if portraits { CARD - 16.0 } else { 1200.0 };
            let mut l = vec![(one, Form::Solid, 0.0, MID - 6.0, true), (one, Form::Near, MID - 6.0, MID + 5.0, true), (two, Form::Far, MID - 6.0, MID + 5.0, true), (two, Form::FarSolid, MID + 5.0, end, true)];
            if portraits {
                l.push((two, Form::Far, CARD - 16.0, CARD - 2.0, true));
            }
            l
        }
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

/// Номер предмета в расстановке: по нему редактор находит сущности.
#[derive(Component, Clone, Copy)]
pub struct Spot(pub u32);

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

/// Ставит предметы на ходу: ими занят редактор карты.
#[derive(SystemParam)]
pub struct Planter<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub world: Res<'w, Baked>,
    pub looks: Res<'w, Looks>,
    settings: Res<'w, Settings>,
    stock: ResMut<'w, Stock>,
    grove: ResMut<'w, Grove>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    signs: ResMut<'w, Assets<SignLook>>,
}

impl Planter<'_, '_> {
    /// Одна модель со всеми ступенями дальности.
    pub fn plant(&mut self, file: &str, cls: &str, p: &Place) -> Vec<Entity> {
        let tree = cls == "tree";
        let forms = steps(self.settings.trees);
        let Some(parts) = self.stock.parts.get(file) else { return Vec::new() };
        let mut kind = 0;
        let lods: Vec<Vec<Part<Handle<Mesh>>>> = if tree {
            kind = self.grove.kinds.iter().position(|k| k.0 == file).unwrap_or(self.grove.kinds.len());
            if kind == self.grove.kinds.len() {
                self.grove.kinds.push((file.into(), [None, None, None]));
            }
            if self.grove.kinds[kind].1.iter().all(Option::is_none) {
                let mut l = read(&self.world, file, parts, Some(forms)).into_iter().map(|l| l.into_iter().next().map(|(_, m, b)| (self.meshes.add(m), b)));
                self.grove.kinds[kind].1 = std::array::from_fn(|_| l.next().flatten());
            }
            self.grove.kinds[kind].1.iter().map(|l| l.iter().map(|(m, b)| (None, m.clone(), *b)).collect()).collect()
        } else {
            if !self.stock.ready.contains_key(file) {
                let all = read(&self.world, file, parts, None);
                let all = all.into_iter().map(|l| l.into_iter().map(|(f, m, b)| (f, self.meshes.add(m), b)).collect()).collect();
                self.stock.ready.insert(file.into(), all);
            }
            self.stock.ready[file].clone()
        };
        let count = lods.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
        let mut out = Vec::new();
        for (lod, form, from, to, shade) in ranges(cls, lods_of(cls), if tree { count } else { lods.len() }, forms, true) {
            // картинка видна до границы ступени 1 и тени не бросает
            for (face, mesh, aabb) in lods.get(lod).into_iter().flatten().filter(|p| p.0.is_none() || lod < 2) {
                let mut e = self.commands.spawn((Mesh3d(mesh.clone()), transform(p), tag(p.tint), VisibilityRange::abrupt(from, to), *aabb, NoAutoAabb, NoCpuCulling));
                match face {
                    Some(f) => {
                        let name = title(file, f);
                        let look = self.stock.faces.entry(name.clone()).or_insert_with(|| self.signs.add(sign(&self.looks, self.images.add(plate(&self.world, &name)))));
                        e.insert((MeshMaterial3d(look.clone()), NotShadowCaster));
                    }
                    None => {
                        e.insert(MeshMaterial3d(self.looks.props[form as usize].clone()));
                        if tree {
                            e.insert(Tree { kind: kind as u16, far: matches!(form, Form::Far | Form::FarSolid) });
                        } else if !shade {
                            e.insert(NotShadowCaster);
                        }
                    }
                }
                out.push(e.id());
            }
        }
        out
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
            let near: Vec<(u32, Place)> = (k.start as u32..).zip(world.layout.places(k)).filter(|(_, p)| Vec3::from_array(p.pos).distance(centre) < world.radius).collect();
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

    let (mut placed, mut entities) = (0, 0);
    let mut grove = Grove { now: settings.trees, kinds: Vec::new() };
    for ((kind, near, _), model) in jobs.iter().zip(ready) {
        placed += near.len();
        let handles: Vec<Vec<Part<Handle<Mesh>>>> = model.into_iter().map(|l| l.into_iter().map(|(f, m, b)| (f, meshes.add(m), b)).collect()).collect();
        let tree = kind.cls == "tree";
        if tree {
            let one = |l: usize| handles.get(l).and_then(|p| p.first()).map(|(_, m, b)| (m.clone(), *b));
            grove.kinds.push((kind.file.clone(), [one(0), one(1), one(2)]));
        }
        for (lod, form, from, to, shade) in ranges(&kind.cls, kind.lod, handles.len(), forms, true) {
            for (face, mesh, aabb) in handles.get(lod).into_iter().flatten() {
                let base = |(i, p): &(u32, Place)| (Mesh3d(mesh.clone()), transform(p), tag(p.tint), VisibilityRange::abrupt(from, to), *aabb, NoAutoAabb, NoCpuCulling, Spot(*i));
                if let Some(f) = face {
                    // картинка видна до границы ступени 1 и тени не бросает
                    if lod < 2 {
                        let look = &faces[&title(&kind.file, f)];
                        entities += near.len();
                        commands.spawn_batch(near.iter().map(|p| (base(p), MeshMaterial3d(look.clone()), NotShadowCaster)).collect::<Vec<_>>());
                    }
                    continue;
                }
                let look: &Handle<PropLook> = &looks.props[form as usize];
                entities += near.len();
                if tree {
                    let t = Tree { kind: grove.kinds.len() as u16 - 1, far: matches!(form, Form::Far | Form::FarSolid) };
                    commands.spawn_batch(near.iter().map(|p| (base(p), MeshMaterial3d(look.clone()), t)).collect::<Vec<_>>());
                } else if shade {
                    commands.spawn_batch(near.iter().map(|p| (base(p), MeshMaterial3d(look.clone()))).collect::<Vec<_>>());
                } else {
                    commands.spawn_batch(near.iter().map(|p| (base(p), MeshMaterial3d(look.clone()), NotShadowCaster)).collect::<Vec<_>>());
                }
            }
        }
    }
    commands.insert_resource(grove);
    stock.faces = faces;
    stock.parts = index.iter().map(|m| (m.file.clone(), m.parts.clone())).collect();
    commands.insert_resource(stock);
    info!("предметов в радиусе {} м: {placed}, сущностей {entities}, моделей {}, за {:.1} с", world.radius, jobs.len(), start.elapsed().as_secs_f32());
}
