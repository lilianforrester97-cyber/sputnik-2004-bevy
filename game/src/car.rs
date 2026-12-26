//! Как выглядит машина: кузов, стёкла, колёса на подвеске, крен, лампы, дворники. Собирается из GLB и паспорта, как CarView из car.js.
use crate::{
    Baked, Mode,
    camera::Shoot,
    drive::{Blend, Controls, Land, Player},
    glb::Glb,
    light::{Lamps, Skies, Written, car_lights},
    look::{CarLook, Looks},
};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, MeshTag, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat},
    prelude::*,
    render::storage::ShaderBuffer,
};
use serde::Deserialize;
use serde_json::Value;
use sputnik_core::{
    kit::clamp,
    vec::{V3, v3},
    vehicle::Passport,
};
use std::collections::{HashMap, HashSet};

/// Нормаль и блеск.
pub const NORMAL: MeshVertexAttribute = MeshVertexAttribute::new("SputnikCarNormal", 770_204_020, VertexFormat::Snorm8x4);
/// Половина линейного цвета (тон бывает больше единицы); вид / 16, у стекла прозрачность.
pub const PAINT: MeshVertexAttribute = MeshVertexAttribute::new("SputnikCarPaint", 770_204_021, VertexFormat::Unorm16x4);

pub struct CarPlugin;
impl Plugin for CarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Panel>()
            .add_systems(Startup, build)
            .add_systems(Update, signals.before(Blend))
            .add_systems(Update, follow.after(Blend).before(Shoot))
            .add_systems(Update, shine.after(follow).before(Written));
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
    options: Vec<Choice>,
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

/// Краска, лампы и грязь машин для шейдера: по десять vec4 на машину.
#[derive(Resource)]
pub struct Fleet {
    cars: Handle<ShaderBuffer>,
    paint: [f32; 4],
}
const SEVEN: usize = 7;

/// Рычаги и лампы своей машины.
#[derive(Resource)]
pub struct Panel {
    /// 0 выключены, 1 ближний, 2 дальний
    pub lights: u8,
    auto_lights: bool,
    left: bool,
    right: bool,
    hazard: bool,
    clock: f32,
    wipers: u8,
    auto_wipers: bool,
    wa: f32,
    /// ход дворников 0..1
    wt: f32,
}
impl Default for Panel {
    fn default() -> Self {
        Panel { lights: 0, auto_lights: true, left: false, right: false, hazard: false, clock: 0.0, wipers: 0, auto_wipers: true, wa: 0.0, wt: 0.0 }
    }
}

/// Машина игрока на экране.
#[derive(Component)]
struct Body {
    tilt: Entity,
    wheels: Vec<WheelView>,
    wipers: Vec<(Entity, Vec3, f32)>,
    /// фара и стоп-сигнал правой стороны в осях модели
    head: V3,
    tail: V3,
}
struct WheelView {
    name: String,
    /// Подвеска и поворот руля.
    strut: Entity,
    /// Качение.
    spin: Entity,
    y: f32,
    front: bool,
}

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
    fn part(&mut self, file: &Glb, q: &crate::glb::Primitive, s: &Skin, flip: bool) {
        let (Some(p), Some(n)) = (file.floats::<3>(q, "POSITION"), file.floats::<3>(q, "NORMAL")) else { return };
        let tone = file.floats::<4>(q, "COLOR_0");
        let index = file.indices(q).unwrap_or_else(|| (0..p.len() as u32).collect());
        for t in index.chunks_exact(3) {
            // колёса левой стороны отражены: обход граней тоже
            for i in if flip { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] } {
                let i = i as usize;
                let z = if flip { -1.0 } else { 1.0 };
                let pos = [p[i][0], p[i][1], p[i][2] * z];
                let sn = |v: f32| (v * 127.0).round() as i8;
                let nor = [sn(n[i][0]), sn(n[i][1]), sn(n[i][2] * z), sn(s.gloss)];
                let k = tone.as_ref().map_or(1.0, |t| t[i][0]);
                let un = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
                let col = [un(s.color[0] * k * 0.5), un(s.color[1] * k * 0.5), un(s.color[2] * k * 0.5), un(if s.glass { s.color[3] } else { s.kind as f32 / 16.0 })];
                let next = self.pos.len() as u32;
                let id = *self.seen.entry((pos.map(f32::to_bits), nor, col)).or_insert(next);
                if id == next {
                    self.pos.push(pos);
                    self.nor.push(nor);
                    self.col.push(col);
                }
                self.idx.push(id);
            }
        }
    }
    fn mesh(self) -> Option<Mesh> {
        if self.idx.is_empty() {
            return None;
        }
        let n = self.pos.len();
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        m.insert_attribute(NORMAL, VertexAttributeValues::Snorm8x4(self.nor));
        m.insert_attribute(PAINT, VertexAttributeValues::Unorm16x4(self.col));
        m.insert_indices(if n < 65536 { Indices::U16(self.idx.into_iter().map(|i| i as u16).collect()) } else { Indices::U32(self.idx) });
        Some(m)
    }
}

fn wheel_of(w: &[Value]) -> &str {
    w.get(4).and_then(Value::as_str).unwrap_or("wheel")
}

fn linear(c: u32) -> [f32; 4] {
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8).to_linear().to_f32_array()
}

fn build(mut commands: Commands, world: Res<Baked>, player: Res<Player>, looks: Res<Looks>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<CarLook>>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let all: Views = serde_json::from_slice(&std::fs::read(world.assets.join("vehicles/passports.json")).expect("нет passports.json")).expect("passports.json испорчен");
    let look = all.vehicles[&player.id].clone();
    let file = match Glb::open(&world.assets.join(format!("vehicles/{}.glb", player.id))) {
        Ok(f) => f,
        Err(e) => return error!("нет модели машины: {e}"),
    };
    let cars = buffers.add(ShaderBuffer::from(vec![[0.0f32; 4]; 10]));
    let [solid, glass] = [false, true].map(|glass| mats.add(CarLook { world: looks.world.clone(), cars: cars.clone(), glass }));
    commands.insert_resource(Fleet { cars, paint: linear(look.paint.unwrap_or(0xffffff)) });

    let p: &Passport = &player.car.pass;
    let skins: Vec<Skin> = file.materials().iter().map(Skin::of).collect();
    let find = |name: &str| file.meshes().iter().position(|m| m.name == name);
    // детали складываются в две сетки: непрозрачную и стекло
    let pack = |names: &[&str], flip: bool| -> [Option<Mesh>; 2] {
        let mut out = [Pack::default(), Pack::default()];
        for m in names.iter().filter_map(|n| find(n)) {
            for q in &file.meshes()[m].primitives {
                if let Some(s) = q.material.and_then(|i| skins.get(i)) {
                    out[usize::from(s.glass)].part(&file, q, s, flip);
                }
            }
        }
        out.map(Pack::mesh)
    };
    let mut draw = |commands: &mut Commands, to: Entity, parts: [Option<Mesh>; 2]| {
        for (m, look) in parts.into_iter().zip([&solid, &glass]) {
            if let Some(m) = m {
                commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(look.clone()), MeshTag::new(0), Transform::default(), ChildOf(to)));
            }
        }
    };

    let wheels: HashSet<&str> = p.model.wheels.values().map(|w| wheel_of(w)).collect();
    let optional: HashSet<&str> = look.model.options.iter().flat_map(|o| &o.list).flat_map(|l| &l.1).map(String::as_str).chain(["rack"]).collect();
    let chosen: HashSet<&str> = look.model.options.iter().flat_map(|o| &o.list[o.def].1).chain(&look.extra).map(String::as_str).collect();
    let root = commands.spawn((Name::new(p.id.clone()), Transform::default(), Visibility::default())).id();
    let tilt = commands.spawn((Transform::from_xyz(-p.ox as f32, 0.0, -p.oz as f32), Visibility::default(), ChildOf(root))).id();
    let still: Vec<&str> = file.meshes().iter().map(|m| m.name.as_str()).filter(|n| !wheels.contains(n) && !look.model.wipe.contains_key(*n) && (!optional.contains(n) || chosen.contains(n))).collect();
    draw(&mut commands, tilt, pack(&still, false));
    // дворники поворачиваются вокруг своей оси, их сетка лежит относительно неё
    let mut wipers = Vec::new();
    for (name, w) in &look.model.wipe {
        let e = commands.spawn((Transform::from_xyz(w.pivot[0], w.pivot[2], -w.pivot[1]), Visibility::default(), ChildOf(tilt))).id();
        draw(&mut commands, e, pack(&[name], false));
        wipers.push((e, Vec3::new(w.axis[0], w.axis[2], -w.axis[1]).normalize_or(Vec3::Y), w.sweep.to_radians()));
    }
    let mut views = Vec::new();
    for (name, w) in &p.model.wheels {
        let num = |i: usize| w.get(i).and_then(Value::as_f64).map(|v| v as f32);
        let (Some(x), Some(y), Some(side)) = (num(0), num(1), num(2)) else { continue };
        let r = num(3).unwrap_or(p.model.rt as f32);
        let strut = commands.spawn((Transform::from_xyz(x, r, -y), Visibility::default(), ChildOf(tilt))).id();
        let spin = commands.spawn((Transform::default(), Visibility::default(), ChildOf(strut))).id();
        draw(&mut commands, spin, pack(&[wheel_of(w)], side < 0.0));
        views.push(WheelView { name: name.clone(), strut, spin, y: r, front: name.starts_with('F') });
    }
    // откуда светят лампы: середина правой половины фары и красного стекла
    let middle = |kind: usize, or: V3| {
        let mut l: Vec<[f32; 3]> = Vec::new();
        for (m, node) in file.meshes().iter().enumerate().filter(|(_, m)| still.contains(&m.name.as_str())) {
            for q in node.primitives.iter().filter(|q| q.material.is_some_and(|i| skins[i].kind == kind)) {
                let o = file.node(m).map_or([0.0; 3], |n| n.translation);
                l.extend(file.floats::<3>(q, "POSITION").unwrap_or_default().into_iter().map(|v| [v[0] + o[0], v[1] + o[1], v[2] + o[2]]).filter(|v| v[2] >= -0.02));
            }
        }
        if l.is_empty() {
            return or;
        }
        let k = 1.0 / l.len() as f64;
        l.iter().fold(V3::ZERO, |a, v| a + v3(v[0] as f64, v[1] as f64, v[2] as f64) * k)
    };
    let head = middle(2, v3(p.mid + p.length / 2.0, 0.7, p.width * 0.3));
    let tail = middle(5, v3(p.mid - p.length / 2.0, 0.7, p.width * 0.33));
    commands.entity(root).insert(Body { tilt, wheels: views, wipers, head, tail });
}

/// L фары, Q и E поворотники, X аварийка, F дворники. Пока их не трогали, фары и дворники включаются сами.
fn signals(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mode: Res<Mode>, skies: Res<Skies>, controls: Res<Controls>, mut p: ResMut<Panel>) {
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
    let dt = time.delta_secs();
    p.clock += dt;
    p.wa = if p.wipers > 0 || p.wt > 0.02 { p.wa + dt * if p.wipers == 2 { 7.39 } else { 4.65 } } else { 0.0 };
    p.wt = 0.5 - 0.5 * p.wa.cos();
    if p.wipers == 0 && p.wt < 0.05 {
        p.wa = 0.0;
    }
}

/// Плавное положение физики переносится на экран.
fn follow(player: Res<Player>, land: Res<Land>, panel: Res<Panel>, bodies: Query<(Entity, &Body)>, mut places: Query<&mut Transform>) {
    let (pose, pass) = (&player.pose, &land.cars[&player.id]);
    for (root, body) in &bodies {
        if let Ok(mut t) = places.get_mut(root) {
            t.translation = (pose.p - pose.q.rot(V3::Y) * pass.h).f32().into();
            t.rotation = Quat::from_array(pose.q.f32());
        }
        if let Ok(mut t) = places.get_mut(body.tilt) {
            t.rotation = Quat::from_rotation_x(pose.lean as f32);
        }
        for (e, axis, sweep) in &body.wipers {
            if let Ok(mut t) = places.get_mut(*e) {
                t.rotation = Quat::from_axis_angle(*axis, sweep * panel.wt);
            }
        }
        for w in &body.wheels {
            // у мотоцикла на колесо по две точки опоры: ход средний, качение от первой
            let own = pass.contacts.iter().zip(&pose.wheels).filter(|(c, _)| c.3.as_deref() == Some(&w.name)).map(|(_, v)| *v);
            let (mut dy, mut n, mut roll) = (0.0, 0.0, None);
            for (d, s) in own {
                dy += clamp(d, -0.09, 0.12);
                n += 1.0;
                roll = roll.or(Some(s));
            }
            let Some(roll) = roll else { continue };
            if let Ok(mut t) = places.get_mut(w.strut) {
                t.translation.y = w.y + (dy / n) as f32;
                t.rotation = if w.front { Quat::from_rotation_y(-pose.steer as f32) } else { Quat::IDENTITY };
            }
            if let Ok(mut t) = places.get_mut(w.spin) {
                t.rotation = Quat::from_rotation_z(-(roll % std::f64::consts::TAU) as f32);
            }
        }
    }
}

/// Лампы машины и свет от них на дороге.
#[allow(clippy::too_many_arguments)]
fn shine(eye: Single<&Transform, With<crate::camera::Eye>>, player: Res<Player>, controls: Res<Controls>, panel: Res<Panel>, skies: Res<Skies>, fleet: Option<Res<Fleet>>, bodies: Query<&Body>, mut lamps: ResMut<Lamps>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let (Some(fleet), Some(body)) = (fleet, bodies.iter().next()) else { return };
    let (pose, pass) = (&player.pose, &player.car.pass);
    let night = skies.sky.env.night;
    let up = pose.q.rot(V3::Y);
    let ground = pose.p - up * pass.h;
    let shift = v3(pass.ox, 0.0, 0.0);
    car_lights(&mut lamps.heads[0], ground, pose.q, v3(body.head.x - 0.1, body.head.y, 0.0) - shift, panel.lights, night);
    let brake = controls.input.brake > 0.05 && player.car.gear != 0;
    let at = pose.q.rot(v3(body.tail.x - 0.25, 0.7, 0.0) - shift) + ground;
    let k = if brake { 0.9 } else if panel.lights > 0 { 0.16 } else { 0.0 } * (0.25 + 0.75 * night);
    lamps.brake = [at.x as f32, at.y as f32, at.z as f32, k as f32];
    // блики ламп видны, если смотреть навстречу
    let to = eye.translation - Vec3::from_array(ground.f32());
    let (far, facing) = (to.length(), to.normalize_or_zero().dot(Vec3::from_array(pose.q.rot(V3::X).f32())));
    let big = 1.0 + (far * 0.018).min(4.0);
    let front = facing.max(0.0).powi(3) * (0.35 + 0.65 * night + 0.3 * skies.sky.env.rain) as f32 * if panel.lights == 2 { 1.3 } else { 0.9 };
    let back = (-facing).max(0.0).powf(1.5) * if brake { 0.7 } else { 0.20 * (0.3 + night as f32) };
    let lit = panel.lights > 0;
    let spot = |x: f64, y: f64, z: f64| (pose.q.rot(v3(x, y, z) - shift) + ground).f32();
    for (i, z) in [-1.0, 1.0].into_iter().enumerate() {
        let a = spot(body.head.x + 0.12, body.head.y, body.head.z * z);
        let b = spot(body.tail.x - 0.08, body.tail.y, body.tail.z * z);
        lamps.glow[i * 2] = [a[0], a[1], a[2], 1.5 * big];
        lamps.glow[i * 2 + 1] = [1.0, 0.760, 0.456, if lit { front } else { 0.0 }];
        lamps.glow[i * 2 + 4] = [b[0], b[1], b[2], 0.9 * (1.0 + (big - 1.0) * 0.5)];
        lamps.glow[i * 2 + 5] = [1.0, 0.0144, 0.0052, if brake || lit { back } else { 0.0 }];
    }
    // след на траве: пока одна точка, впереди середины машины
    let f = pose.p + pose.q.rot(V3::X) * 1.2;
    lamps.press = vec![[f.x as f32, f.z as f32, 1.0, 0.0]];

    let on = panel.lights > 0;
    let blink = (panel.left || panel.right || panel.hazard) && panel.clock % 0.72 < 0.38;
    let c = |r: f32, g: f32, b: f32, k: f32| [r * k, g * k, b * k, 0.0];
    let yes = |b: bool, k: f32| if b { k } else { 0.0 };
    let set: [[f32; 4]; SEVEN] = [
        c(1.0, 0.86, 0.62, yes(on, 1.5 + panel.lights as f32 * 0.6)),
        c(1.0, 0.9, 0.7, yes(on, 3.0)),
        c(1.0, 0.86, 0.6, yes(panel.lights == 2, 1.6)),
        c(1.0, 0.05, 0.03, if brake { 2.4 } else { yes(on, 0.62) }),
        c(1.0, 0.42, 0.04, yes(blink && (panel.left || panel.hazard), 2.2)),
        c(1.0, 0.42, 0.04, yes(blink && (panel.right || panel.hazard), 2.2)),
        c(1.0, 0.95, 0.85, yes(player.car.gear == 0, 1.3)),
    ];
    if let Some(mut b) = buffers.get_mut(&fleet.cars) {
        b.clear();
        b.extend([fleet.paint].into_iter().chain(set).chain([[0.0, 0.0, skies.sky.env.rain as f32, 1.0], [up.x as f32, up.y as f32, up.z as f32, up.dot(ground) as f32]]));
    }
}
