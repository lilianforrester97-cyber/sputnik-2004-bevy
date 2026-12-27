//! Трава отдельными травинками: режим «Травинками». Каждый куст это готовая модель, видеокарта сама отбирает видимые и нужную ступень.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    drive::Land,
    glb::{self, Glb, squeeze},
    light::Detail,
    look::{Form, Looks},
    props::{PROP, tag},
};
use bevy::{
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, NoCpuCulling, VisibilityRange},
    },
    light::NotShadowCaster,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures_lite::future},
};
use sputnik_core::lawn::{Lawn, Plant, S};
use std::{collections::HashMap, sync::Arc};

pub struct BladesPlugin;
impl Plugin for BladesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Blades>().add_systems(Update, grow.after(Shoot));
    }
}

#[derive(Default)]
struct Patch {
    entities: Vec<Entity>,
    work: Option<Task<Vec<Plant>>>,
}

#[derive(Resource, Default)]
struct Blades {
    /// Кусты вблизи и вдали. Читаются, когда режим включили впервые.
    kinds: Vec<[(Handle<Mesh>, Aabb); 2]>,
    lawn: Option<Arc<Lawn>>,
    radius: f32,
    at: Option<(i64, i64)>,
    patches: HashMap<(i64, i64), Patch>,
}

fn kinds(world: &Baked, meshes: &mut Assets<Mesh>) -> Option<Vec<[(Handle<Mesh>, Aabb); 2]>> {
    let file = Glb::open(&world.assets.join("world/blades.glb")).map_err(|e| error!("нет травинок: {e}")).ok()?;
    let one = |m: &glb::MeshHead, meshes: &mut Assets<Mesh>| {
        let q = m.primitives.first()?;
        let bounds = glb::bounds(&file.floats::<3>(q, "POSITION")?, 0.4);
        let mut mesh = file.mesh(q, &PROP)?;
        squeeze(&mut mesh);
        Some((meshes.add(mesh), bounds))
    };
    file.meshes().as_chunks::<2>().0.iter().map(|[a, b]| Some([one(a, meshes)?, one(b, meshes)?])).collect()
}

/// До скольких метров виден куст: вблизи все, дальше только первые по номеру. share: место в списке квадрата, 0..1.
fn reach(share: f64, r: f32) -> f32 {
    let steps = if r > 144.0 { [(0.36, r), (0.5, 180.0f32.min(r)), (0.72, 120.0), (1.0, 60.0)] } else { [(0.45, r), (0.7, r * 0.7), (1.0, r * 0.4), (1.0, 0.0)] };
    steps.into_iter().find(|s| share < s.0).map_or(0.0, |s| s.1)
}

#[allow(clippy::too_many_arguments)]
fn grow(mut commands: Commands, world: Res<Baked>, land: Res<Land>, looks: Res<Looks>, detail: Res<Detail>, eye: Single<&Transform, With<Eye>>, mut meshes: ResMut<Assets<Mesh>>, mut b: ResMut<Blades>) {
    let radius = if detail.blades { detail.grass } else { 0.0 };
    if b.radius != radius {
        b.radius = radius;
        b.at = None;
        for e in b.patches.drain().flat_map(|(_, p)| p.entities) {
            commands.entity(e).despawn();
        }
    }
    if radius < 1.0 {
        return;
    }
    let b = &mut *b;
    if b.kinds.is_empty() {
        let Some(k) = kinds(&world, &mut meshes).filter(|k| !k.is_empty()) else { return };
        b.kinds = k;
    }
    let lawn = b.lawn.get_or_insert_with(|| Arc::new(Lawn::new(world.bans.clone())));
    let (x, z, r) = (eye.translation.x as f64, eye.translation.z as f64, radius as f64);
    let here = ((x / S).floor() as i64, (z / S).floor() as i64);
    if b.at != Some(here) {
        b.at = Some(here);
        let inside = |(i, j): (i64, i64)| ((i as f64 + 0.5) * S - x).hypot((j as f64 + 0.5) * S - z) <= r + S * 0.7;
        b.patches.retain(|at, p| {
            let stays = inside(*at);
            if !stays {
                p.entities.iter().for_each(|e| commands.entity(*e).despawn());
            }
            stays
        });
        let n = (r / S).ceil() as i64 + 1;
        for at in (here.0 - n..=here.0 + n).flat_map(|i| (here.1 - n..=here.1 + n).map(move |j| (i, j))) {
            if inside(at) && !b.patches.contains_key(&at) {
                let (map, lawn) = (land.map.clone(), lawn.clone());
                let work = AsyncComputeTaskPool::get().spawn(async move { lawn.cell(&map, at.0, at.1, false) });
                b.patches.insert(at, Patch { entities: Vec::new(), work: Some(work) });
            }
        }
    }
    // на ходу по три квадрата в кадр, чтобы не было рывков; при включении режима быстрее
    let wait = b.patches.values().filter(|p| p.work.is_some()).count();
    let mut left = if wait > 60 { 40 } else { 3 };
    let look = MeshMaterial3d(looks.props[Form::Grass as usize].clone());
    for p in b.patches.values_mut() {
        if left == 0 {
            break;
        }
        let Some(plants) = p.work.as_mut().and_then(|w| future::block_on(future::poll_once(w))) else { continue };
        p.work = None;
        left -= 1;
        for (i, q) in plants.iter().enumerate() {
            let (to, half) = (reach(i as f64 / plants.len() as f64, radius), radius * 0.55);
            let [c, s] = q.turn;
            let k = c.hypot(s) as f32;
            let at = Transform { translation: q.pos.map(|v| v as f32).into(), rotation: Quat::from_rotation_y(s.atan2(c) as f32), scale: Vec3::new(k, q.size as f32, k) };
            for ((mesh, bounds), from, to) in [(&b.kinds[q.kind as usize][0], 0.0, to.min(half)), (&b.kinds[q.kind as usize][1], half, to)] {
                if to > from {
                    p.entities.push(commands.spawn((Mesh3d(mesh.clone()), look.clone(), tag(q.tint as f32), at, *bounds, VisibilityRange::abrupt(from, to), NoAutoAabb, NoCpuCulling, NotShadowCaster)).id());
                }
            }
        }
    }
}
