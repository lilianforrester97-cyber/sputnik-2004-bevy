//! Как выглядит машина: кузов, колёса на подвеске, крен. Собирается из GLB и паспорта, как CarView из car.js.
use crate::{
    Baked,
    drive::{Blend, Land, Player},
    props::{Wanted, matte},
};
use bevy::{
    gltf::{Gltf, GltfMaterial, GltfMesh},
    prelude::*,
};
use serde::Deserialize;
use serde_json::Value;
use sputnik_core::{kit::clamp, vec::V3, vehicle::Passport};
use std::collections::{HashMap, HashSet};

pub struct CarPlugin;
impl Plugin for CarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, order).add_systems(Update, (assemble.run_if(resource_exists::<Order>), follow).chain().after(Blend));
    }
}

/// То, что нужно только для вида: физике эти поля не важны.
#[derive(Deserialize)]
struct Looks {
    vehicles: HashMap<String, Look>,
}
#[derive(Deserialize, Clone)]
struct Look {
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
}
#[derive(Deserialize, Clone)]
struct Choice {
    def: usize,
    list: Vec<(String, Vec<String>)>,
}

#[derive(Resource)]
struct Order {
    model: Handle<Gltf>,
    look: Look,
}

/// Машина игрока на экране.
#[derive(Component)]
struct Body {
    tilt: Entity,
    wheels: Vec<WheelView>,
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

fn order(mut commands: Commands, server: Res<AssetServer>, world: Res<Baked>, player: Res<Player>, mut wanted: ResMut<Wanted>) {
    let all: Looks = serde_json::from_slice(&std::fs::read(world.assets.join("vehicles/passports.json")).expect("нет passports.json")).expect("passports.json испорчен");
    let model: Handle<Gltf> = server.load(format!("vehicles/{}.glb", player.id));
    wanted.0.push(model.clone().untyped());
    commands.insert_resource(Order { model, look: all.vehicles[&player.id].clone() });
}

fn wheel_of(w: &[Value]) -> &str {
    w.get(4).and_then(Value::as_str).unwrap_or("wheel")
}

fn assemble(
    order: Res<Order>,
    player: Res<Player>,
    files: Res<Assets<Gltf>>,
    parts: Res<Assets<GltfMesh>>,
    looks: Res<Assets<GltfMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(file) = files.get(&order.model) else { return };
    let (p, look): (&Passport, &Look) = (&player.car.pass, &order.look);
    let paint = look.paint.map(|c| Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)).unwrap_or(Color::WHITE);
    let mut made = HashMap::new();
    for (name, h) in &file.named_materials {
        let Some(g) = looks.get(h) else { continue };
        let glass = matches!(&**name, "Glass" | "LampGlass");
        let color = if &**name == "Paint" { paint } else { g.base_color };
        made.insert(h.id(), materials.add(StandardMaterial { perceptual_roughness: 0.6, alpha_mode: if glass { AlphaMode::Blend } else { AlphaMode::Opaque }, ..matte(color) }));
    }
    let mut draw = |commands: &mut Commands, to: Entity, name: &str, t: Transform| {
        for q in file.named_meshes.get(name).and_then(|h| parts.get(h)).map(|g| g.primitives.as_slice()).unwrap_or_default() {
            if let Some(look) = q.material.as_ref().and_then(|h| made.get(&h.id())) {
                commands.spawn((Mesh3d(q.mesh.clone()), MeshMaterial3d(look.clone()), t, ChildOf(to)));
            }
        }
    };
    let wheels: HashSet<&str> = p.model.wheels.values().map(|w| wheel_of(w)).collect();
    let optional: HashSet<&str> = look.model.options.iter().flat_map(|o| &o.list).flat_map(|l| &l.1).map(String::as_str).chain(["rack"]).collect();
    let chosen: HashSet<&str> = look.model.options.iter().flat_map(|o| &o.list[o.def].1).chain(&look.extra).map(String::as_str).collect();
    let root = commands.spawn((Name::new(p.id.clone()), Transform::default(), Visibility::default())).id();
    let tilt = commands.spawn((Transform::from_xyz(-p.ox as f32, 0.0, -p.oz as f32), Visibility::default(), ChildOf(root))).id();
    for name in file.named_meshes.keys().map(|n| &**n) {
        if wheels.contains(name) || (optional.contains(name) && !chosen.contains(name)) {
            continue;
        }
        // дворники поворачиваются вокруг своей оси, их сетка лежит относительно неё
        let pivot = look.model.wipe.get(name).map(|w| Vec3::new(w.pivot[0], w.pivot[2], -w.pivot[1])).unwrap_or(Vec3::ZERO);
        draw(&mut commands, tilt, name, Transform::from_translation(pivot));
    }
    let mut views = Vec::new();
    for (name, w) in &p.model.wheels {
        let num = |i: usize| w.get(i).and_then(Value::as_f64).map(|v| v as f32);
        let (Some(x), Some(y), Some(side)) = (num(0), num(1), num(2)) else { continue };
        let r = num(3).unwrap_or(p.model.rt as f32);
        let strut = commands.spawn((Transform::from_xyz(x, r, -y), Visibility::default(), ChildOf(tilt))).id();
        let spin = commands.spawn((Transform::default(), Visibility::default(), ChildOf(strut))).id();
        draw(&mut commands, spin, wheel_of(w), Transform::from_scale(Vec3::new(1.0, 1.0, side)));
        views.push(WheelView { name: name.clone(), strut, spin, y: r, front: name.starts_with('F') });
    }
    commands.entity(root).insert(Body { tilt, wheels: views });
    commands.remove_resource::<Order>();
}

/// Плавное положение физики переносится на экран.
fn follow(player: Res<Player>, land: Res<Land>, bodies: Query<(Entity, &Body)>, mut places: Query<&mut Transform>) {
    let (pose, pass) = (&player.pose, &land.cars[&player.id]);
    for (root, body) in &bodies {
        if let Ok(mut t) = places.get_mut(root) {
            t.translation = (pose.p - pose.q.rot(V3::Y) * pass.h).f32().into();
            t.rotation = Quat::from_array(pose.q.f32());
        }
        if let Ok(mut t) = places.get_mut(body.tilt) {
            t.rotation = Quat::from_rotation_x(pose.lean as f32);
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
