//! Звери и орлы на экране. Скелета нет: движение это смена готовых сеток, общих для всех голов одного облика.
use crate::{
    Baked, Mode,
    camera::{Eye, Shoot},
    drive::{Land, Player},
    glb::{self, Glb, squeeze},
    light::Written,
    look::{Form, Looks},
    props::{PROP, parallel},
};
use bevy::{
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    mesh::MeshTag,
    prelude::*,
};
use sputnik_core::{
    fauna::{Animal, Fauna, Herd, Herds, KINDS, NEAR, Spot},
    map::Map,
    vec::V3,
};
use std::path::Path;

pub struct FaunaPlugin;
impl Plugin for FaunaPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, gather).add_systems(Update, live.after(Shoot).before(Written));
    }
}

#[derive(Resource)]
pub struct Wild {
    pub fauna: Fauna,
    /// Сетки по виду и облику.
    sets: Vec<Vec<Option<Beast>>>,
    eagle: Option<Beast>,
    animals: Vec<Entity>,
    birds: Vec<Entity>,
}
impl Wild {
    /// Редактор карты: стадо встаёт, переезжает, меняет число голов или исчезает (`h` пусто). Возвращает его номер.
    pub fn arrange(&mut self, commands: &mut Commands, looks: &Looks, land: &Land, i: Option<u32>, h: Option<Herd>) -> Option<u32> {
        let n = i.map_or(self.fauna.herds.len(), |i| i as usize);
        match (h, i) {
            (Some(h), None) => self.fauna.herds.push(h),
            (Some(h), Some(_)) if self.fauna.herds[n].n == h.n => {
                self.fauna.carry(n, h.x, h.z);
                return i;
            }
            (Some(h), Some(_)) => self.fauna.herds[n] = h,
            (None, Some(_)) => self.fauna.herds[n].n = 0,
            (None, None) => return None,
        }
        self.fauna.heads(n, self.fauna.herds[n].n, &land.map, &land.col);
        for e in self.animals.drain(..) {
            commands.entity(e).despawn();
        }
        self.animals = self.fauna.all.iter().map(|o| spawn(commands, looks, self.sets[o.kind].get(o.look).and_then(Option::as_ref), KINDS[o.kind].id)).collect();
        Some(n as u32)
    }
    /// Середина и радиус зверя: по ним его выбирают мышью.
    pub fn ball(&self, o: &Animal, map: &Map) -> ([f64; 3], f64) {
        let s = o.spot(map);
        let b = self.sets[o.kind].get(o.look).and_then(Option::as_ref).map_or(Aabb::default(), |b| b.aabb);
        ([s.p.x, s.p.y + b.center.y as f64 * s.scale, s.p.z], b.half_extents.length() as f64 * s.scale)
    }
    pub fn new(herds: Herds, land: &Land) -> Wild {
        Wild { fauna: Fauna::new(herds, &land.map, &land.col), sets: Vec::new(), eagle: None, animals: Vec::new(), birds: Vec::new() }
    }
}

/// Сетки одного облика: поза, ступень, кадры цикла по порядку.
struct Beast<M = Handle<Mesh>> {
    poses: Vec<[Vec<M>; 3]>,
    /// Одна коробка на все позы: сетка меняется каждый миг, отсечение от этого зависеть не должно.
    aabb: Aabb,
}
impl Beast {
    /// ph: место в цикле 0..1. Нет такой ступени: берётся следующая, потом предыдущая.
    fn mesh(&self, pose: usize, lod: usize, ph: f64) -> Option<&Handle<Mesh>> {
        let p = self.poses.get(pose).or(self.poses.first())?;
        let l = (lod..3).chain((0..lod).rev()).map(|i| &p[i]).find(|l| !l.is_empty())?;
        l.get((ph * l.len() as f64) as usize % l.len())
    }
}

/// Файл со всеми позами (tools/export/animals.mjs). Имена сеток: поза/ступень/кадр.
fn posed(path: &Path) -> Option<Beast<Mesh>> {
    let file = Glb::open(path).ok()?;
    let mut poses: Vec<[Vec<Mesh>; 3]> = Vec::new();
    let mut points = Vec::new();
    for m in file.meshes() {
        let mut n = m.name.split('/').map(|v| v.parse::<usize>().ok());
        let (pose, lod) = (n.next()??, n.next()??);
        while poses.len() <= pose {
            poses.push(Default::default());
        }
        poses[pose].get_mut(lod)?.push(body(&file, m.primitives.first()?, &mut points)?);
    }
    (!poses.is_empty()).then(|| Beast { poses, aabb: glb::bounds(&points, 0.05) })
}
/// Обычная модель из общего набора: одна поза на все случаи.
fn frozen(path: &Path) -> Option<Beast<Mesh>> {
    let file = Glb::open(path).ok()?;
    let mut points = Vec::new();
    let mut lods: [Vec<Mesh>; 3] = Default::default();
    for (m, l) in file.meshes().iter().zip(&mut lods) {
        l.push(body(&file, m.primitives.first()?, &mut points)?);
    }
    Some(Beast { poses: vec![lods], aabb: glb::bounds(&points, 0.05) })
}
/// Те же атрибуты и то же сжатие, что у предметов: материал один.
fn body(file: &Glb, q: &glb::Primitive, points: &mut Vec<[f32; 3]>) -> Option<Mesh> {
    let mut m = file.mesh(q, &PROP)?;
    points.extend(file.floats::<3>(q, "POSITION")?);
    squeeze(&mut m);
    Some(m)
}

fn gather(mut commands: Commands, world: Res<Baked>, looks: Res<Looks>, mut wild: ResMut<Wild>, mut meshes: ResMut<Assets<Mesh>>) {
    let start = std::time::Instant::now();
    let dir = world.assets.join("models");
    let jobs: Vec<(Option<usize>, usize)> = KINDS.iter().enumerate().flat_map(|(k, d)| (0..d.looks).map(move |l| (Some(k), l))).chain([(None, 0)]).collect();
    let ready = parallel(&jobs, |(kind, look)| {
        let id = kind.map_or("eagle", |k| KINDS[k].id);
        posed(&dir.join(format!("animals/{id}-{look}.glb"))).map(|b| (b, true)).or_else(|| Some((frozen(&dir.join(format!("{id}-{}.glb", 1 + look % 3)))?, false)))
    });
    let (mut moving, mut count) = (0, 0);
    let mut add = |b: Option<(Beast<Mesh>, bool)>| {
        let (b, alive) = b?;
        moving += usize::from(alive);
        Some(Beast { aabb: b.aabb, poses: b.poses.into_iter().map(|p| p.map(|l| l.into_iter().map(|m| { count += 1; meshes.add(m) }).collect())).collect() })
    };
    let wild = &mut *wild;
    wild.sets = KINDS.iter().map(|_| Vec::new()).collect();
    for ((kind, _), b) in jobs.iter().zip(ready) {
        let b = add(b);
        match kind {
            Some(k) => wild.sets[*k].push(b),
            None => wild.eagle = b,
        }
    }
    if moving < jobs.len() {
        warn!("поз зверей нет, {} обликов из {} стоят в одной позе: запустите tools/export/animals.mjs", jobs.len() - moving, jobs.len());
    }
    wild.animals = wild.fauna.all.iter().map(|o| spawn(&mut commands, &looks, wild.sets[o.kind].get(o.look).and_then(Option::as_ref), KINDS[o.kind].id)).collect();
    wild.birds = wild.fauna.birds.iter().map(|_| spawn(&mut commands, &looks, wild.eagle.as_ref(), "eagle")).collect();
    info!("зверей {}, сеток {count}, за {:.2} с", wild.animals.len(), start.elapsed().as_secs_f32());
}

/// Один зверь: пока его не видно, спрятан.
fn spawn(commands: &mut Commands, looks: &Looks, b: Option<&Beast>, name: &'static str) -> Entity {
    let mut e = commands.spawn((Name::new(name), Transform::default(), Visibility::Hidden));
    if let Some((b, m)) = b.and_then(|b| Some((b, b.mesh(0, 1, 0.0)?))) {
        // метка: обычная яркость
        e.insert((Mesh3d(m.clone()), MeshMaterial3d(looks.props[Form::Solid as usize].clone()), MeshTag::new(32768), b.aabb, NoAutoAabb));
    }
    e.id()
}

fn place(t: &mut Transform, s: &Spot) {
    *t = Transform { translation: s.p.f32().into(), rotation: Quat::from_array(s.turn().f32()), scale: Vec3::splat(s.scale as f32) };
}

/// Звери думают раз в кадр, как в игре: скорость у них мала, шаг физики им не нужен.
fn live(time: Res<Time>, mode: Res<Mode>, land: Res<Land>, player: Res<Player>, mut wild: ResMut<Wild>, eye: Single<&Transform, With<Eye>>, mut bodies: Query<(&mut Transform, &mut Visibility, Option<&mut Mesh3d>), Without<Eye>>) {
    let wild = &mut *wild;
    let dt = if matches!(*mode, Mode::Menu | Mode::Drive | Mode::Fly) { time.delta_secs_f64().min(0.05) } else { 0.0 };
    let camera = V3 { x: eye.translation.x as f64, y: eye.translation.y as f64, z: eye.translation.z as f64 };
    wild.fauna.update(dt, (player.pose.p, player.pose.v), camera, &land.map, &land.col);
    let swap = |now: Option<Mut<Mesh3d>>, want: Option<&Handle<Mesh>>| {
        if let (Some(mut now), Some(want)) = (now, want) {
            now.set_if_neq(Mesh3d(want.clone()));
        }
    };
    for (o, e) in wild.fauna.all.iter().zip(&wild.animals) {
        let Ok((mut t, mut v, m)) = bodies.get_mut(*e) else { continue };
        v.set_if_neq(if o.seen() { Visibility::Inherited } else { Visibility::Hidden });
        if o.seen() {
            let f = o.frame();
            place(&mut t, &o.spot(&land.map));
            swap(m, wild.sets[o.kind].get(o.look).and_then(Option::as_ref).and_then(|b| b.mesh(f.pose as usize, f.lod as usize, o.ph)));
        }
    }
    for (b, e) in wild.fauna.birds.iter().zip(&wild.birds) {
        let Ok((mut t, mut v, m)) = bodies.get_mut(*e) else { continue };
        let s = b.spot();
        // дальше 1,4 км орёл меньше точки
        v.set_if_neq(if s.p.dist(camera) < 2.0 * NEAR[2] { Visibility::Inherited } else { Visibility::Hidden });
        place(&mut t, &s);
        swap(m, wild.eagle.as_ref().and_then(|w| w.mesh(0, 1, b.ph)));
    }
}
