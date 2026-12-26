//! Правки на экране: сущности моделей, портреты дальнего леса, препятствия, лампы, дым, имена, машины и стада идут за столом редактора.
use super::Editor;
use crate::{
    Mode,
    camera::Eye,
    cards::Portraits,
    drive::Land,
    fauna::Wild,
    fleet::Convoy,
    fx::Refill,
    light::Lamps,
    look::{Layer, Looks, MarkLook},
    props::{Planter, Spot, transform},
    ui::{Big, Sights},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{NoAutoAabb, NoFrustumCulling},
    light::NotShadowCaster,
    mesh::PrimitiveTopology,
    prelude::*,
};
use sputnik_core::{
    data::Place,
    editor::{Desk, Site, What},
    edits::Tag,
    fauna::Herd,
};
use sputnik_draw::world::Place as Name;
use std::collections::{BTreeSet, HashMap};

/// Сущности одной записи редактора.
#[derive(Default)]
struct Body {
    /// Файл модели, которая стоит на карте, и её сущности: их прячут, но не удаляют.
    first: String,
    base: Vec<Entity>,
    /// Файл и сущности, поставленные на ходу.
    file: String,
    own: Vec<Entity>,
}

#[derive(Resource, Default)]
pub struct Stage {
    /// Номер предмета и его сущность, по порядку. Собирается один раз, при первом входе в редактор.
    spots: Vec<(u32, Entity)>,
    bodies: HashMap<usize, Body>,
    /// Вещь и её номер среди препятствий.
    blocks: HashMap<usize, u32>,
    /// Имена мест: какая вещь двигает какое имя.
    names: Vec<(usize, Name)>,
    /// Деревья, чей портрет обновится, когда их отпустят.
    late: BTreeSet<usize>,
    lines: Option<(Entity, Handle<Mesh>)>,
    /// Что сейчас обведено.
    drawn: Vec<[f32; 3]>,
}
impl Stage {
    fn of(&self, place: u32) -> impl Iterator<Item = Entity> + '_ {
        let a = self.spots.partition_point(|s| s.0 < place);
        self.spots[a..].iter().take_while(move |s| s.0 == place).map(|s| s.1)
    }
}

pub fn prepare(mut commands: Commands, ed: Res<Editor>, sights: Res<Sights>, looks: Res<Looks>, mut stage: ResMut<Stage>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<MarkLook>>) {
    let goods = &ed.desk.goods;
    // Colliders читает круги и отрезки в этом же порядке, номера идут подряд
    stage.blocks = goods.solids().zip(0..).collect();
    // дома у дороги без имени в список мест не попадают
    let named = (0..goods.all.len()).filter(|i| goods.all[*i].tag == Tag::Place && !goods.all[*i].off && !goods.all[*i].hard);
    stage.names = named.zip(sights.places.iter().cloned()).collect();
    let mesh = meshes.add(Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default()).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 2]));
    let look = MeshMaterial3d(mats.add(MarkLook { world: looks.world.clone() }));
    let e = commands.spawn((Mesh3d(mesh.clone()), look, Transform::default(), Visibility::Hidden, NoAutoAabb, NoFrustumCulling, NotShadowCaster)).id();
    stage.lines = Some((e, mesh));
}

#[allow(clippy::too_many_arguments)]
pub fn mirror(
    mode: Res<Mode>,
    mut ed: ResMut<Editor>,
    mut stage: ResMut<Stage>,
    mut planter: Planter,
    all: Query<(Entity, &Spot)>,
    mut bodies: Query<(&mut Transform, &mut Visibility), Without<Eye>>,
    (mut portraits, mut land, mut convoy, mut wild): (ResMut<Portraits>, ResMut<Land>, ResMut<Convoy>, ResMut<Wild>),
    (mut lamps, mut refill, mut sights, mut big, wires): (ResMut<Lamps>, ResMut<Refill>, ResMut<Sights>, ResMut<Big>, Res<crate::far::Wires>),
) {
    let stage = &mut *stage;
    if stage.spots.is_empty() && *mode == Mode::Edit {
        stage.spots = all.iter().map(|(e, s)| (s.0, e)).collect();
        stage.spots.sort_unstable();
    }
    let still = !ed.desk.moving();
    if ed.desk.fresh.is_empty() && ed.desk.wiped.is_empty() && ed.desk.goods.fresh.is_empty() && (stage.late.is_empty() || !still) {
        return;
    }
    let ed = &mut *ed;
    ed.quiet = ed.quiet.min(0.0);
    let desk = &mut ed.desk;

    for (place, off) in std::mem::take(&mut desk.wiped) {
        let want = if off { Visibility::Hidden } else { Visibility::Inherited };
        for e in stage.of(place) {
            if let Ok((_, mut v)) = bodies.get_mut(e) {
                v.set_if_neq(want);
            }
        }
        portraits.hide(&planter.world.layout, place, off);
    }

    for i in std::mem::take(&mut desk.fresh) {
        let r = &desk.recs[i];
        match r.what {
            What::Model => {
                model(desk, i, stage, &mut planter, &mut bodies);
                if desk.recs[i].cls == "tree" {
                    stage.late.insert(i);
                }
            }
            What::Car => {
                let to = r.live().then_some([r.now.x, r.now.z, r.now.ry]);
                let key = convoy.arrange(&mut land, r.tie, (&r.id, r.paint, r.opt), to);
                let y = key.and_then(|k| convoy.fleet.parked.iter().find(|o| o.key == k)).map(|o| o.at.p.y);
                let r = &mut desk.recs[i];
                (r.tie, r.y) = (key, y.unwrap_or(r.y));
            }
            What::Herd => {
                let h = r.live().then(|| Herd { id: r.id.clone(), n: r.now.n, x: r.now.x, z: r.now.z, r: r.r, pen: r.pen });
                let n = wild.arrange(&mut planter.commands, &planter.looks, &land, r.tie, h);
                desk.recs[i].tie = n;
            }
        }
    }
    // буфер портретов большой: пока дерево тащат, он не трогается
    if still {
        for i in std::mem::take(&mut stage.late) {
            let r = &desk.recs[i];
            if let Some(p) = r.tie {
                portraits.hide(&planter.world.layout, p, true);
            }
            let file = planter.world.models.closest(&r.id, &r.now.look, &r.cls).filter(|_| r.live()).map(|m| m.file.clone());
            portraits.show(i, file.as_deref().map(|f| (f, place(desk, i))));
        }
    }

    let mut redo = BTreeSet::new();
    for i in std::mem::take(&mut desk.goods.fresh) {
        redo.insert(desk.goods.all[i].tag);
        let solid = desk.goods.block(i);
        match (stage.blocks.get(&i), solid) {
            (Some(id), s) => land.col.set(*id, s),
            (None, Some(s)) => _ = stage.blocks.insert(i, land.col.add(s)),
            _ => {}
        }
    }
    let lights = |t: Tag| desk.goods.lights(t).collect::<Vec<_>>();
    if redo.contains(&Tag::Lamp) {
        lamps.all = lights(Tag::Lamp);
        refill.0.push((Layer::Halo, lamps.all.clone()));
    }
    if redo.contains(&Tag::Smoke) {
        refill.0.push((Layer::Smoke, lights(Tag::Smoke).into_iter().map(|[x, y, z, _]| [x, y, z, 1.0]).collect()));
    }
    if redo.contains(&Tag::Pole) {
        _ = planter.meshes.insert(&wires.0, crate::far::lines(desk.goods.wires()));
    }
    if redo.contains(&Tag::Fire) {
        refill.0.push((Layer::Fire, lights(Tag::Fire)));
    }
    if redo.contains(&Tag::Place) {
        let rest = sights.places.iter().filter(|p| p.kind == "village").cloned().collect::<Vec<_>>();
        let moved = stage.names.iter().filter(|(i, _)| !desk.goods.all[*i].off).map(|(i, n)| Name { x: desk.goods.all[*i].p[0], z: desk.goods.all[*i].p[1], ..n.clone() });
        sights.places = moved.chain(rest).collect::<Vec<_>>().into();
        big.forget();
    }
}

fn place(desk: &Desk, i: usize) -> Place {
    let r = &desk.recs[i];
    Place { pos: [r.now.x as f32, r.y as f32, r.now.z as f32], yaw: r.now.ry as f32, scale: r.now.s.map(|v| v as f32), pitch: r.now.pitch as f32, tint: r.tint }
}

/// Сущности модели: свои с карты двигаются, для другого варианта ставятся новые.
fn model(desk: &Desk, i: usize, stage: &mut Stage, planter: &mut Planter, all: &mut Query<(&mut Transform, &mut Visibility), Without<Eye>>) {
    let r = &desk.recs[i];
    if !stage.bodies.contains_key(&i) {
        let base = r.tie.map_or(Vec::new(), |p| stage.of(p).collect());
        let first = r.tie.filter(|_| !base.is_empty()).map_or(String::new(), |p| planter.world.layout.kind(p as usize).file.clone());
        stage.bodies.insert(i, Body { first, base, ..default() });
    }
    let b = stage.bodies.get_mut(&i).expect("только что положили");
    let world = &planter.world;
    let want = world.models.closest(&r.id, &r.now.look, &r.cls).filter(|_| r.live()).map(|m| (m.file.clone(), m.cls.clone()));
    let p = place(desk, i);
    let t = transform(&p);
    let mut show = |list: &[Entity], on: bool| {
        for e in list {
            if let Ok((mut now, mut v)) = all.get_mut(*e) {
                if on {
                    now.set_if_neq(t);
                }
                v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    };
    let first = want.as_ref().is_some_and(|w| w.0 == b.first);
    show(&b.base, first);
    match want {
        Some((file, cls)) if !first => {
            if b.file == file && !b.own.is_empty() {
                show(&b.own, true);
                return;
            }
            for e in b.own.drain(..) {
                planter.commands.entity(e).despawn();
            }
            b.own = planter.plant(&file, &cls, &p);
            b.file = file;
        }
        _ if r.dead => {
            for e in b.own.drain(..) {
                planter.commands.entity(e).despawn();
            }
        }
        _ => show(&b.own, false),
    }
}

/// Обводка выбранного и круг кисти.
pub fn outline(mode: Res<Mode>, world: Res<crate::Baked>, land: Res<Land>, ed: Res<Editor>, mut stage: ResMut<Stage>, mut meshes: ResMut<Assets<Mesh>>, mut seen: Query<&mut Visibility>) {
    let Some((e, mesh)) = stage.lines.clone() else { return };
    let busy = *mode == Mode::Edit && (!ed.desk.sel.is_empty() || ed.brush.is_some());
    if !busy && stage.drawn.is_empty() {
        return;
    }
    let site = Site { map: &land.map, layout: &world.layout, models: &world.models };
    let list = if busy { ed.desk.lines(site, ed.brush) } else { Vec::new() };
    let points: Vec<[f32; 3]> = list.into_iter().flatten().map(|p| p.map(|v| v as f32)).collect();
    if points == stage.drawn {
        return;
    }
    stage.drawn = points.clone();
    if let Ok(mut v) = seen.get_mut(e) {
        v.set_if_neq(if points.is_empty() { Visibility::Hidden } else { Visibility::Inherited });
    }
    if !points.is_empty() {
        let _ = meshes.insert(&mesh, Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default()).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points));
    }
}
