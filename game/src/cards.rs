//! Лес дальше 200 м и трава: карточки. Одна сетка-заготовка на квадрат карты, места и размеры видеокарта берёт из буфера.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    drive::Land,
    light::{CARD, Detail},
    look::{CardLook, Looks, Sheet, load},
    props::parallel,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, NoCpuCulling, VisibilityRange},
    },
    light::NotShadowCaster,
    mesh::{Indices, MeshTag, PrimitiveTopology},
    prelude::*,
    render::storage::ShaderBuffer,
    tasks::{AsyncComputeTaskPool, Task, futures_lite::future},
};
use serde::Deserialize;
use sputnik_core::{
    data::{Layout, Place},
    lawn::{Lawn, S},
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

pub struct CardsPlugin;
impl Plugin for CardsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (portraits, meadow)).add_systems(Update, (grow, retouch).after(Shoot));
    }
}

#[derive(Deserialize)]
struct Portrait {
    tile: f32,
    w: f32,
    h: f32,
}
impl Portrait {
    fn card(&self, t: &Place, mirror: bool) -> [f32; 8] {
        [t.pos[0], t.pos[1], t.pos[2], self.tile, t.tint, self.w * t.scale[0], self.h * t.scale[1], if mirror { 1.0 } else { -1.0 }]
    }
}
#[derive(Deserialize)]
struct Tuft {
    w: f32,
    h: f32,
}
#[derive(Deserialize)]
struct Pictures {
    trees: HashMap<String, Portrait>,
    grass: Vec<Tuft>,
}

fn pictures(world: &Baked) -> Pictures {
    serde_json::from_slice(&std::fs::read(world.assets.join("world/cards.json")).expect("нет world/cards.json")).expect("world/cards.json испорчен")
}

fn sheet(world: &Baked, images: &mut Assets<Image>, name: &str, anisotropy: u16) -> [Handle<Image>; 2] {
    // степень 2.2 снимает сам шейдер, поэтому картинка не sRGB
    let dir = world.assets.join("textures/cards");
    parallel(&["color", "normal"], |k| load(&dir.join(format!("{name}_{k}.png")), false, false, anisotropy)).into_iter().map(|i| images.add(i)).collect::<Vec<_>>().try_into().unwrap()
}

/// Сетка из `n` одинаковых прямоугольников; в z вершины лежит номер.
pub fn blanks(n: u32, x: [f32; 2]) -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, (0..n).flat_map(|i| [[x[0], 0.0, i as f32], [x[1], 0.0, i as f32], [x[1], 1.0, i as f32], [x[0], 1.0, i as f32]]).collect::<Vec<_>>());
    m.insert_indices(Indices::U16((0..n).flat_map(|i| [0, 1, 2, 0, 2, 3].map(|k| (i * 4 + k) as u16)).collect()));
    m
}

const SQUARE: f32 = 96.0;

/// Все деревья карты и лес на холмах вокруг неё.
fn portraits(mut commands: Commands, world: Res<Baked>, looks: Res<Looks>, mut meshes: ResMut<Assets<Mesh>>, mut images: ResMut<Assets<Image>>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut mats: ResMut<Assets<CardLook>>) {
    let info = pictures(&world);
    // номер предмета рядом с карточкой: у холмов его нет
    let mut squares: BTreeMap<(i32, i32), Vec<([f32; 8], usize)>> = BTreeMap::new();
    let mut put = |c: [f32; 8], place| squares.entry(((c[0] / SQUARE).floor() as i32, (c[2] / SQUARE).floor() as i32)).or_default().push((c, place));
    for kind in world.layout.kinds.iter().filter(|k| k.cls == "tree") {
        let Some(p) = info.trees.get(&kind.file) else { continue };
        for (i, t) in world.layout.places(kind).enumerate() {
            put(p.card(&t, i % 2 == 1), kind.start + i);
        }
    }
    let hills = std::fs::read(world.assets.join("world/hills.bin")).unwrap_or_default();
    for c in hills.chunks_exact(32) {
        put(std::array::from_fn(|i| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap())), usize::MAX);
    }
    let mut data: Vec<[f32; 8]> = Vec::new();
    let mut blank: HashMap<u32, Handle<Mesh>> = HashMap::new();
    let mut spots = Vec::new();
    let mut slots = HashMap::new();
    for l in squares.values() {
        for l in l.chunks(1024) {
            let n = (l.len() as u32).next_power_of_two().max(16);
            let first = data.len() as u32;
            let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for (i, (c, place)) in l.iter().enumerate() {
                slots.insert(*place as u32, first + i as u32);
                let (p, w, h) = (Vec3::new(c[0], c[1], c[2]), c[5] * 0.5, c[6]);
                lo = lo.min(p - Vec3::new(w, h * 0.05, w));
                hi = hi.max(p + Vec3::new(w, h, w));
            }
            data.extend(l.iter().map(|c| c.0));
            // пустые места заготовки: высота 0, шейдер их выбросит
            data.resize(first as usize + n as usize, [0.0; 8]);
            spots.push((first, n, (lo + hi) * 0.5, (hi - lo) * 0.5));
        }
    }
    let count = data.len();
    // запас в конце: портреты деревьев, которые поставил или передвинул редактор
    data.resize(count + SPARE as usize, [0.0; 8]);
    let [picture, turns] = sheet(&world, &mut images, "trees", 1);
    let cards = buffers.add(ShaderBuffer::from(data.clone()));
    let look = mats.add(CardLook { world: looks.world.clone(), cards: cards.clone(), picture, turns, sizes: [Vec4::ZERO; 4], sheet: Sheet::Portrait });
    for (first, n, at, half) in &spots {
        let mesh = blank.entry(*n).or_insert_with(|| meshes.add(blanks(*n, [-0.5, 0.5]))).clone();
        let reach = half.length();
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(look.clone()),
            MeshTag::new(*first),
            Transform::from_translation(*at),
            Aabb { center: Vec3::ZERO.into(), half_extents: (*half).into() },
            NoAutoAabb,
            NoCpuCulling,
            NotShadowCaster,
            VisibilityRange::abrupt((CARD - 16.0 - reach).max(0.0), 1e5),
        ));
    }
    info!("портретов {count}, квадратов {}", spots.len());
    commands.insert_resource(Portraits { data, cards, look, slots, sizes: info.trees, first: count as u32, used: HashMap::new(), blank: None, stale: false });
}

/// Сколько портретов может добавить редактор: одна сетка с 16-битными номерами вершин.
const SPARE: u32 = 4096;

/// Дальние портреты деревьев: редактор убирает их и ставит новые.
#[derive(Resource)]
pub struct Portraits {
    data: Vec<[f32; 8]>,
    cards: Handle<ShaderBuffer>,
    look: Handle<CardLook>,
    /// Предмет в расстановке и его карточка.
    slots: HashMap<u32, u32>,
    sizes: HashMap<String, Portrait>,
    first: u32,
    /// Запись редактора и её карточка в запасе.
    used: HashMap<usize, u32>,
    /// Сетка запаса появляется вместе с первым новым деревом.
    blank: Option<Entity>,
    stale: bool,
}

impl Portraits {
    /// Предмет карты спрятан или снова виден. Высоту карточки 0 шейдер выбрасывает.
    pub fn hide(&mut self, layout: &Layout, place: u32, on: bool) {
        let Some(slot) = self.slots.get(&place) else { return };
        let (k, t) = (layout.kind(place as usize), layout.place(place as usize));
        let Some(p) = self.sizes.get(&k.file) else { return };
        self.data[*slot as usize] = if on { [0.0; 8] } else { p.card(&t, (place as usize - k.start) % 2 == 1) };
        self.stale = true;
    }
    /// Портрет записи редактора: новый, на новом месте или никакого.
    pub fn show(&mut self, rec: usize, tree: Option<(&str, Place)>) {
        let card = tree.and_then(|(file, t)| Some(self.sizes.get(file)?.card(&t, rec % 2 == 1)));
        if card.is_none() && !self.used.contains_key(&rec) {
            return;
        }
        let next = self.used.len() as u32;
        let slot = *self.used.entry(rec).or_insert(next);
        // запас кончился: дерево видно только вблизи
        if slot < SPARE {
            self.data[(self.first + slot) as usize] = card.unwrap_or_default();
            self.stale = true;
        }
    }
}

/// Карточки изменились: буфер едет на видеокарту целиком, это два мегабайта.
fn retouch(mut commands: Commands, mut p: ResMut<Portraits>, mut meshes: ResMut<Assets<Mesh>>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    if !p.stale {
        return;
    }
    p.stale = false;
    if let Some(mut b) = buffers.get_mut(&p.cards) {
        b.clear();
        b.extend_from_slice(&p.data);
    }
    if p.blank.is_none() && !p.used.is_empty() {
        let all = Aabb { center: Vec3::ZERO.into(), half_extents: Vec3::new(3000.0, 1500.0, 2400.0).into() };
        let mesh = Mesh3d(meshes.add(blanks(SPARE, [-0.5, 0.5])));
        p.blank = Some(commands.spawn((mesh, MeshMaterial3d(p.look.clone()), MeshTag::new(p.first), Transform::default(), all, NoAutoAabb, NoCpuCulling, NotShadowCaster)).id());
    }
}

/// Квадратов в одном куске буфера: на видеокарту уходит только изменившийся кусок.
const SLAB: usize = 32;

struct Slab {
    data: Vec<[f32; 8]>,
    cards: Handle<ShaderBuffer>,
    cross: Handle<CardLook>,
    flat: Handle<CardLook>,
    fresh: bool,
}

/// Один ковёр: редкий до края радиуса или густой вблизи.
struct Carpet {
    thick: bool,
    /// кустов на квадрат в буфере
    plants: usize,
    /// через сколько кустов брать: в обычном режиме редкий ковёр рисуется через один
    step: usize,
    radius: f64,
    /// (от, до, сетка, крест ли)
    looks: Vec<(f32, f32, Handle<Mesh>, bool)>,
    slabs: Vec<Slab>,
    free: Vec<u32>,
    cells: HashMap<(i64, i64), Cell>,
    at: Option<(i64, i64)>,
}
struct Cell {
    slot: u32,
    entities: Vec<Entity>,
    work: Option<Task<Vec<[f32; 8]>>>,
}

/// Трава вокруг камеры: сажается в стороне от кадра, у каждого квадрата своё место в буфере.
#[derive(Resource)]
struct Meadow {
    lawn: Arc<Lawn>,
    picture: Handle<Image>,
    turns: Handle<Image>,
    sizes: [Vec4; 4],
    tall: f32,
    now: Option<Detail>,
    carpets: Vec<Carpet>,
}

fn meadow(mut commands: Commands, world: Res<Baked>, mut images: ResMut<Assets<Image>>) {
    let info = pictures(&world);
    let lawn = Arc::new(Lawn::new(world.bans.clone()));
    let [picture, turns] = sheet(&world, &mut images, "grass", 8);
    let sizes = std::array::from_fn(|i| Vec4::new(info.grass[i].w, info.grass[i].h, 0.0, 0.0));
    let tall = info.grass.iter().map(|g| g.h).fold(0.0, f32::max) * 1.7;
    commands.insert_resource(Meadow { lawn, picture, turns, sizes, tall, now: None, carpets: Vec::new() });
}

/// Половина диагонали квадрата: на столько ступень начинается раньше и кончается позже.
const HALF: f32 = 8.6;

fn carpets(d: &Detail, meshes: &mut Assets<Mesh>) -> Vec<Carpet> {
    let mut cross = |n: usize| meshes.add(blanks(n as u32 * 2, [-1.0, 1.0]));
    let new = |thick, plants, step, radius: f32, looks| Carpet { thick, plants, step, radius: radius as f64, looks, slabs: Vec::new(), free: Vec::new(), cells: HashMap::new(), at: None };
    let mut l = Vec::new();
    if d.grass < 1.0 || d.blades {
        return l;
    }
    let (plants, step) = if d.thick { (216, 1) } else { (108, 2) };
    let from = if d.thick { 76.0 - HALF } else { 0.0 };
    let mut looks = vec![(from, 156.0 + HALF, cross(plants), true)];
    if d.thick {
        // дальше травы меньше, а лишние кусты стоят в конце списка: заготовка короче
        let all = 1512;
        let of = |k: f64| (all as f64 * k * 1.08).ceil() as usize;
        let near = vec![(0.0, 34.0 + HALF, cross(all), true), (34.0 + HALF, 59.0 + HALF, cross(of(0.62)), true), (59.0 + HALF, 90.0 + HALF, cross(of(0.36)), true)];
        l.push(new(true, all, 1, 90.0f32.min(d.grass), near));
    }
    if d.grass > 144.0 {
        looks.push((144.0 - HALF, d.grass + HALF * 2.0, meshes.add(blanks(plants as u32, [-1.0, 1.0])), false));
    }
    l.push(new(false, plants, step, d.grass, looks));
    l
}

#[allow(clippy::too_many_arguments)]
fn grow(
    mut commands: Commands,
    land: Res<Land>,
    detail: Res<Detail>,
    world: Res<Looks>,
    eye: Single<&Transform, With<Eye>>,
    mut m: ResMut<Meadow>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<Assets<CardLook>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let m = &mut *m;
    let same = |a: &Detail| a.grass == detail.grass && a.thick == detail.thick && a.blades == detail.blades;
    if !m.now.as_ref().is_some_and(same) {
        // режим сменили: вся трава сажается заново
        for e in m.carpets.iter().flat_map(|c| c.cells.values()).flat_map(|c| &c.entities) {
            commands.entity(*e).despawn();
        }
        m.carpets = carpets(&detail, &mut meshes);
        m.now = Some(*detail);
    }
    let (x, z) = (eye.translation.x as f64, eye.translation.z as f64);
    let here = ((x / S).floor() as i64, (z / S).floor() as i64);
    for c in &mut m.carpets {
        let inside = |i: i64, j: i64| ((i as f64 + 0.5) * S - x).hypot((j as f64 + 0.5) * S - z) <= c.radius + S * 0.7;
        if c.at != Some(here) {
            c.at = Some(here);
            let gone: Vec<_> = c.cells.keys().filter(|(i, j)| !inside(*i, *j)).copied().collect();
            for k in gone {
                let q = c.cells.remove(&k).unwrap();
                for e in q.entities {
                    commands.entity(e).despawn();
                }
                c.free.push(q.slot);
            }
            let r = (c.radius / S).ceil() as i64 + 1;
            for (i, j) in (here.0 - r..=here.0 + r).flat_map(|i| (here.1 - r..=here.1 + r).map(move |j| (i, j))) {
                if !inside(i, j) || c.cells.contains_key(&(i, j)) {
                    continue;
                }
                let slot = c.free.pop().unwrap_or_else(|| {
                    // место кончилось: ещё один кусок буфера со своим материалом
                    let data = vec![[0.0f32; 8]; SLAB * c.plants];
                    let cards = buffers.add(ShaderBuffer::from(data.clone()));
                    let mut look = |sheet| looks.add(CardLook { world: world.world.clone(), cards: cards.clone(), picture: m.picture.clone(), turns: m.turns.clone(), sizes: m.sizes, sheet });
                    let (cross, flat) = (look(Sheet::Grass), look(Sheet::Flat));
                    let first = (c.slabs.len() * SLAB) as u32;
                    c.slabs.push(Slab { data, cards, cross, flat, fresh: false });
                    c.free.extend((first + 1..first + SLAB as u32).rev());
                    first
                });
                let (map, lawn, thick, step) = (land.map.clone(), m.lawn.clone(), c.thick, c.step);
                let work = AsyncComputeTaskPool::get().spawn(async move {
                    let plants = lawn.cell(&map, i, j, thick);
                    let n = plants.len().max(1) as f64;
                    let code = |q: usize, card: u8| card as f32 + 4.0 * (q as f64 / n * 63.99).floor() as f32 + if thick { 0.0 } else { 256.0 };
                    plants.iter().enumerate().step_by(step).map(|(q, p)| [p.pos[0] as f32, p.pos[1] as f32, p.pos[2] as f32, code(q, p.card), p.turn[0] as f32, p.turn[1] as f32, p.size as f32, p.tint as f32]).collect()
                });
                c.cells.insert((i, j), Cell { slot, entities: Vec::new(), work: Some(work) });
            }
        }
        for ((i, j), q) in &mut c.cells {
            let Some(plants) = q.work.as_mut().and_then(|w| future::block_on(future::poll_once(w))) else { continue };
            q.work = None;
            if plants.is_empty() {
                continue;
            }
            let slab = &mut c.slabs[q.slot as usize / SLAB];
            let first = q.slot as usize % SLAB * c.plants;
            let place = &mut slab.data[first..first + c.plants];
            place.fill([0.0; 8]);
            let n = plants.len().min(c.plants);
            place[..n].copy_from_slice(&plants[..n]);
            slab.fresh = true;
            let (lo, hi) = plants.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
            let hi = hi + m.tall;
            let side = S as f32;
            let at = Vec3::new((*i as f32 + 0.5) * side, (lo + hi) * 0.5, (*j as f32 + 0.5) * side);
            let half = Vec3::new(side * 0.5 + 1.2, (hi - lo) * 0.5, side * 0.5 + 1.2);
            for (from, to, mesh, cross) in &c.looks {
                let look = if *cross { &slab.cross } else { &slab.flat };
                q.entities.push(commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(look.clone()), MeshTag::new(first as u32), Transform::from_translation(at), Aabb { center: Vec3::ZERO.into(), half_extents: half.into() }, NoAutoAabb, NoCpuCulling, NotShadowCaster, VisibilityRange::abrupt(from.max(0.0), *to))).id());
            }
        }
        for s in c.slabs.iter_mut().filter(|s| s.fresh) {
            s.fresh = false;
            if let Some(mut b) = buffers.get_mut(&s.cards) {
                b.clear();
                b.extend_from_slice(&s.data);
            }
        }
    }
}
