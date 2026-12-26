//! Лес дальше 200 м и трава: карточки. Одна сетка-заготовка на квадрат карты, места и размеры видеокарта берёт из буфера.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    drive::Land,
    light::{CARD, GRASS},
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
use sputnik_core::lawn::{Lawn, S};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

pub struct CardsPlugin;
impl Plugin for CardsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (portraits, meadow)).add_systems(Update, grow.after(Shoot));
    }
}

#[derive(Deserialize)]
struct Portrait {
    tile: f32,
    w: f32,
    h: f32,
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
    let mut squares: BTreeMap<(i32, i32), Vec<[f32; 8]>> = BTreeMap::new();
    let mut put = |c: [f32; 8]| squares.entry(((c[0] / SQUARE).floor() as i32, (c[2] / SQUARE).floor() as i32)).or_default().push(c);
    for kind in world.layout.kinds.iter().filter(|k| k.cls == "tree") {
        let Some(p) = info.trees.get(&kind.file) else { continue };
        for (i, t) in world.layout.places(kind).enumerate() {
            put([t.pos[0], t.pos[1], t.pos[2], p.tile, t.tint, p.w * t.scale[0], p.h * t.scale[1], if i % 2 == 1 { 1.0 } else { -1.0 }]);
        }
    }
    let hills = std::fs::read(world.assets.join("world/hills.bin")).unwrap_or_default();
    for c in hills.chunks_exact(32) {
        put(std::array::from_fn(|i| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap())));
    }
    let mut data: Vec<[f32; 8]> = Vec::new();
    let mut blank: HashMap<u32, Handle<Mesh>> = HashMap::new();
    let mut spots = Vec::new();
    for l in squares.values() {
        for l in l.chunks(1024) {
            let n = (l.len() as u32).next_power_of_two().max(16);
            let first = data.len() as u32;
            let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for c in l {
                let (p, w, h) = (Vec3::new(c[0], c[1], c[2]), c[5] * 0.5, c[6]);
                lo = lo.min(p - Vec3::new(w, h * 0.05, w));
                hi = hi.max(p + Vec3::new(w, h, w));
            }
            data.extend_from_slice(l);
            // пустые места заготовки: высота 0, шейдер их выбросит
            data.resize(first as usize + n as usize, [0.0; 8]);
            spots.push((first, n, (lo + hi) * 0.5, (hi - lo) * 0.5));
        }
    }
    let count = data.len();
    let [picture, turns] = sheet(&world, &mut images, "trees", 1);
    let look = mats.add(CardLook { world: looks.world.clone(), cards: buffers.add(ShaderBuffer::from(data)), picture, turns, sizes: [Vec4::ZERO; 4], sheet: Sheet::Portrait });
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
}

/// Кустов в квадрате: из 216 посаженных в обычном режиме рисуются чётные.
const PLANTS: usize = 108;

/// Трава вокруг камеры: сажается в стороне от кадра, у каждого квадрата своё место в буфере.
#[derive(Resource)]
struct Meadow {
    lawn: Arc<Lawn>,
    mesh: Handle<Mesh>,
    look: Handle<CardLook>,
    cards: Handle<ShaderBuffer>,
    data: Vec<[f32; 8]>,
    cells: HashMap<(i64, i64), Cell>,
    free: Vec<u32>,
    at: Option<(i64, i64)>,
    tall: f32,
}
struct Cell {
    slot: u32,
    entity: Option<Entity>,
    work: Option<Task<Vec<[f32; 8]>>>,
}

fn reach() -> i64 {
    (GRASS as f64 / S).ceil() as i64
}
fn inside(i: i64, j: i64, x: f64, z: f64) -> bool {
    ((i as f64 + 0.5) * S - x).hypot((j as f64 + 0.5) * S - z) <= GRASS as f64 + S * 0.7
}

fn meadow(mut commands: Commands, world: Res<Baked>, looks: Res<Looks>, mut meshes: ResMut<Assets<Mesh>>, mut images: ResMut<Assets<Image>>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut mats: ResMut<Assets<CardLook>>) {
    let info = pictures(&world);
    let lawn = Arc::new(Lawn::load(&world.assets).expect("нет world/cards.json"));
    // с запасом: пока новые квадраты сажаются, старые ещё стоят
    let side = 2 * reach() + 3;
    let slots = (side * side) as u32;
    let data = vec![[0.0f32; 8]; slots as usize * PLANTS];
    let cards = buffers.add(ShaderBuffer::from(data.clone()));
    let [picture, turns] = sheet(&world, &mut images, "grass", 8);
    let sizes = std::array::from_fn(|i| Vec4::new(info.grass[i].w, info.grass[i].h, 0.0, 0.0));
    let look = mats.add(CardLook { world: looks.world.clone(), cards: cards.clone(), picture, turns, sizes, sheet: Sheet::Grass });
    let tall = info.grass.iter().map(|g| g.h).fold(0.0, f32::max) * 1.7;
    commands.insert_resource(Meadow { lawn, mesh: meshes.add(blanks(PLANTS as u32 * 2, [-1.0, 1.0])), look, cards, data, cells: HashMap::new(), free: (0..slots).rev().collect(), at: None, tall });
}

fn grow(mut commands: Commands, land: Res<Land>, eye: Single<&Transform, With<Eye>>, mut m: ResMut<Meadow>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let m = &mut *m;
    let (x, z) = (eye.translation.x as f64, eye.translation.z as f64);
    let here = ((x / S).floor() as i64, (z / S).floor() as i64);
    if m.at != Some(here) {
        m.at = Some(here);
        let gone: Vec<_> = m.cells.keys().filter(|(i, j)| !inside(*i, *j, x, z)).copied().collect();
        for k in gone {
            let c = m.cells.remove(&k).unwrap();
            if let Some(e) = c.entity {
                commands.entity(e).despawn();
            }
            m.free.push(c.slot);
        }
        let r = reach();
        for i in here.0 - r..=here.0 + r {
            for j in here.1 - r..=here.1 + r {
                if !inside(i, j, x, z) || m.cells.contains_key(&(i, j)) {
                    continue;
                }
                let Some(slot) = m.free.pop() else { break };
                let (map, lawn) = (land.map.clone(), m.lawn.clone());
                let work = AsyncComputeTaskPool::get().spawn(async move {
                    let plants = lawn.cell(&map, i, j, false);
                    plants.iter().step_by(2).map(|p| [p.pos[0] as f32, p.pos[1] as f32, p.pos[2] as f32, p.card as f32, p.turn[0] as f32, p.turn[1] as f32, p.size as f32, p.tint as f32]).collect()
                });
                m.cells.insert((i, j), Cell { slot, entity: None, work: Some(work) });
            }
        }
    }
    let mut fresh = false;
    for ((i, j), c) in &mut m.cells {
        let Some(plants) = c.work.as_mut().and_then(|w| future::block_on(future::poll_once(w))) else { continue };
        c.work = None;
        let first = c.slot as usize * PLANTS;
        m.data[first..first + PLANTS].fill([0.0; 8]);
        if plants.is_empty() {
            continue;
        }
        m.data[first..first + plants.len()].copy_from_slice(&plants);
        fresh = true;
        let (lo, hi) = plants.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let hi = hi + m.tall;
        let at = Vec3::new((*i as f32 + 0.5) * S as f32, (lo + hi) * 0.5, (*j as f32 + 0.5) * S as f32);
        let half = Vec3::new(S as f32 * 0.5 + 1.2, (hi - lo) * 0.5, S as f32 * 0.5 + 1.2);
        c.entity = Some(commands.spawn((Mesh3d(m.mesh.clone()), MeshMaterial3d(m.look.clone()), MeshTag::new(first as u32), Transform::from_translation(at), Aabb { center: Vec3::ZERO.into(), half_extents: half.into() }, NoAutoAabb, NoCpuCulling, NotShadowCaster)).id());
    }
    if fresh && let Some(mut b) = buffers.get_mut(&m.cards) {
        b.clear();
        b.extend_from_slice(&m.data);
    }
}
