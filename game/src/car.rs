//! BMW стоит на старте. Собрана из GLB и паспорта так же, как в CarView из car.js, но ещё не ездит.
use crate::{
    Baked,
    props::{Wanted, matte},
};
use bevy::{
    gltf::{Gltf, GltfMaterial, GltfMesh},
    prelude::*,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub struct CarPlugin;
impl Plugin for CarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, order).add_systems(Update, assemble.run_if(resource_exists::<Order>));
    }
}

#[derive(Deserialize)]
struct Passports {
    vehicles: HashMap<String, Passport>,
}

#[derive(Deserialize, Clone)]
struct Passport {
    /// Середина опоры колёс вдоль и поперёк машины: вокруг неё считается физика.
    ox: f32,
    oz: f32,
    paint: Option<u32>,
    #[serde(default)]
    extra: Vec<String>,
    model: Model,
}

#[derive(Deserialize, Clone)]
struct Model {
    /// Имя -> [x вперёд, y влево, сторона, радиус, узел колеса]; два последних бывают не у всех.
    wheels: HashMap<String, Vec<Value>>,
    rt: f32,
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
    passport: Passport,
}

const ID: &str = "bmw-e34-touring";

fn order(mut commands: Commands, server: Res<AssetServer>, world: Res<Baked>, mut wanted: ResMut<Wanted>) {
    let all: Passports = serde_json::from_slice(&std::fs::read(world.assets.join("vehicles/passports.json")).expect("нет passports.json")).expect("passports.json испорчен");
    let model: Handle<Gltf> = server.load(format!("vehicles/{ID}.glb"));
    wanted.0.push(model.clone().untyped());
    commands.insert_resource(Order { model, passport: all.vehicles[ID].clone() });
}

fn wheel_of(w: &[Value]) -> &str {
    w.get(4).and_then(Value::as_str).unwrap_or("wheel")
}

fn assemble(
    order: Res<Order>,
    world: Res<Baked>,
    files: Res<Assets<Gltf>>,
    parts: Res<Assets<GltfMesh>>,
    looks: Res<Assets<GltfMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(file) = files.get(&order.model) else { return };
    let (p, m) = (&order.passport, &order.passport.model);
    let paint = p.paint.map(|c| Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)).unwrap_or(Color::WHITE);
    let mut made = HashMap::new();
    for (name, h) in &file.named_materials {
        let Some(g) = looks.get(h) else { continue };
        let glass = matches!(&**name, "Glass" | "LampGlass");
        let color = if &**name == "Paint" { paint } else { g.base_color };
        made.insert(h.id(), materials.add(StandardMaterial { perceptual_roughness: 0.6, alpha_mode: if glass { AlphaMode::Blend } else { AlphaMode::Opaque }, ..matte(color) }));
    }
    let draw = |root: &mut ChildSpawnerCommands, name: &str, t: Transform| {
        for q in file.named_meshes.get(name).and_then(|h| parts.get(h)).map(|g| g.primitives.as_slice()).unwrap_or_default() {
            if let Some(look) = q.material.as_ref().and_then(|h| made.get(&h.id())) {
                root.spawn((Mesh3d(q.mesh.clone()), MeshMaterial3d(look.clone()), t));
            }
        }
    };
    let wheels: HashSet<&str> = m.wheels.values().map(|w| wheel_of(w)).collect();
    let optional: HashSet<&str> = m.options.iter().flat_map(|o| &o.list).flat_map(|l| &l.1).map(String::as_str).chain(["rack"]).collect();
    let chosen: HashSet<&str> = m.options.iter().flat_map(|o| &o.list[o.def].1).chain(&p.extra).map(String::as_str).collect();
    let (at, [tx, tz]) = (world.start.pos.map(|v| v as f32), world.start.dir);
    let stand = Transform::from_translation(at.into()).with_rotation(Quat::from_rotation_y((-tz).atan2(tx) as f32));
    commands.spawn((Name::new(ID), stand, Visibility::default())).with_children(|root| {
        let base = Vec3::new(-p.ox, 0.0, -p.oz);
        for name in file.named_meshes.keys().map(|n| &**n) {
            if wheels.contains(name) || (optional.contains(name) && !chosen.contains(name)) {
                continue;
            }
            // дворники поворачиваются вокруг своей оси, их сетка лежит относительно неё
            let pivot = m.wipe.get(name).map(|w| Vec3::new(w.pivot[0], w.pivot[2], -w.pivot[1])).unwrap_or(Vec3::ZERO);
            draw(root, name, Transform::from_translation(base + pivot));
        }
        for w in m.wheels.values() {
            let num = |i: usize| w.get(i).and_then(Value::as_f64).map(|v| v as f32);
            let (Some(x), Some(y), Some(side)) = (num(0), num(1), num(2)) else { continue };
            draw(root, wheel_of(w), Transform::from_translation(base + Vec3::new(x, num(3).unwrap_or(m.rt), -y)).with_scale(Vec3::new(1.0, 1.0, side)));
        }
    });
    commands.remove_resource::<Order>();
}
